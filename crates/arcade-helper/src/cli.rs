//! The `arcade-helper` command line. Arcade Tools builds the same program from its own two-line `main` (so its
//! lockfile, licence notices and audits cover the helper), starts `arcade-helper --background` at login and runs
//! `arcade-helper integrate --remove` before uninstalling it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::bridge::{self, Bridge};
use crate::client::HelperClient;
use crate::integrations::{self, Home};
use crate::native::Caller;
use crate::resident::{self, Resident, ResidentHandler, RunSpec};
use crate::{ids, ui};
use arcade_link::catalog::Catalog;
use arcade_link::offers::{self, Item, Prefs};
use arcade_link::registry::Registry;
use arcade_link::server::{Server, ServerConfig};
use arcade_link::wire::PeerInfo;
use arcade_link::Locations;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "arcade-helper: Arcade's actions in your file manager and browser.

  arcade-helper --background            run the helper (Arcade Tools starts it at login)
  arcade-helper menu <files…>           choose an action for these files
  arcade-helper run <app/action> <files…>
  arcade-helper offers [--surface S] <files…>
  arcade-helper jobs [--wait-ms N]      the jobs, as JSON (waits up to N ms for a change)
  arcade-helper status                  version, running, and the file managers and browsers reached (JSON)
  arcade-helper quit [--force]          stop the running helper (refused while a job is unfinished)
  arcade-helper integrate [--remove]    write (or remove) the menu entries
  arcade-helper --version";

fn exe() -> PathBuf {
    // A helper inside an AppImage runs from a temporary mount: menus must call the AppImage itself. Only then:
    // Arcade Tools' AppImage starts the installed copy with its own APPIMAGE and APPDIR in the environment.
    let current = std::env::current_exe().ok();
    let in_appimage = match (std::env::var_os("APPDIR"), &current) {
        (Some(dir), Some(exe)) => !dir.is_empty() && exe.starts_with(&dir),
        _ => false,
    };
    in_appimage
        .then(|| std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()))
        .flatten()
        .or(current)
        .unwrap_or_else(|| PathBuf::from("arcade-helper"))
}

fn fail(message: &str) -> ! {
    eprintln!("arcade-helper: {message}");
    std::process::exit(1);
}

fn parse_file_arg(a: &str) -> PathBuf {
    // Some file managers hand over file:// URIs.
    if let Some(rest) = a.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        let decoded = percent_decode(rest);
        let bytes = decoded.as_bytes();
        // Windows file:///C:/... URIs have a leading slash before the drive letter.
        if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
            return PathBuf::from(&decoded[1..]);
        }
        return PathBuf::from(decoded);
    }
    PathBuf::from(a)
}

#[cfg(any(windows, test))]
fn strip_windows_verbatim_str(s: &str) -> String {
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return rest.to_string();
    }
    s.to_string()
}

fn paths(args: &[String]) -> Vec<String> {
    args.iter()
        .map(|a| {
            let p = parse_file_arg(a);
            let resolved = std::fs::canonicalize(&p).unwrap_or(p);
            let s = resolved.to_string_lossy();
            #[cfg(windows)]
            {
                strip_windows_verbatim_str(&s)
            }
            #[cfg(not(windows))]
            {
                s.into_owned()
            }
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn background(locations: Locations) -> ! {
    let resident = Resident::new(locations.clone(), Home::discover(), exe(), VERSION);
    let config = ServerConfig { app: PeerInfo { id: ids::HELPER_ID.into(), version: VERSION.into() }, locations: locations.clone() };
    let server = match Server::start(config, Arc::new(ResidentHandler(resident.clone()))) {
        Ok(s) => s,
        // Another helper already runs for this user.
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => std::process::exit(0),
        Err(e) => fail(&format!("couldn't start: {e}")),
    };
    arcade_link::manifest::write_manifest(&locations, &resident.manifest()).ok();
    if let Err(e) = resident.refresh_integrations() {
        eprintln!("arcade-helper: menu entries: {e}");
    }
    resident::watch(resident.clone());
    let worker = resident.clone();
    std::thread::spawn(move || worker.work_forever());
    let _keep = server;
    loop {
        std::thread::park();
    }
}

/// Stops the running helper: 0 stopped (or none was running), 3 busy (a job is unfinished and `force` is off).
fn quit(locations: &Locations, force: bool) -> i32 {
    let me = PeerInfo { id: format!("{}.cli", ids::HELPER_ID), version: VERSION.into() };
    let Ok(mut client) = arcade_link::Client::connect(locations, ids::HELPER_ID, &me) else {
        println!("not running");
        return 0;
    };
    let busy = client.status().ok().is_some_and(|s| {
        s.get("busy").and_then(serde_json::Value::as_bool) == Some(true) || s.pointer("/status/busy").and_then(serde_json::Value::as_bool) == Some(true)
    });
    if busy && !force {
        println!("busy");
        return 3;
    }
    if let Err(e) = client.call(arcade_link::wire::method::APP_QUIT, serde_json::json!({"force": force})) {
        fail(&e.message);
    }
    drop(client);
    let start = std::time::Instant::now();
    while arcade_link::endpoint::read(locations, ids::HELPER_ID).is_ok() {
        if start.elapsed() > Duration::from_secs(10) {
            fail("the helper didn't stop");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("stopped");
    0
}

/// Runs the command line with the process's arguments (never returns early on error: it exits).
pub fn main() {
    integrations::windows::set_process_aumid();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let locations = Locations::discover();
    if let Some(caller) = Caller::from_args(&args) {
        let bridge = Bridge { locations, exe: exe(), caller };
        let code = match bridge::serve(bridge, &mut std::io::stdin().lock(), std::io::stdout()) {
            Ok(()) => 0,
            Err(_) => 1,
        };
        std::process::exit(code);
    }
    match args.first().map(String::as_str) {
        Some("--background") => background(locations),
        Some("--version" | "-V") => println!("arcade-helper {VERSION}"),
        Some("--help" | "-h") => println!("{HELP}"),
        Some("run") => {
            let reference = args.get(1).cloned().unwrap_or_else(|| fail("run needs an action"));
            let files = paths(&args[2..]);
            if files.is_empty() {
                fail("run needs files");
            }
            integrations::windows::allow_foreground();
            let mut c = HelperClient::connect(&locations, &exe(), "menu").unwrap_or_else(|e| fail(&e.message));
            c.run(&RunSpec { reference, paths: files, ..RunSpec::default() }).unwrap_or_else(|e| fail(&e.message));
        }
        Some("menu") => {
            let files = paths(&args[1..]);
            if files.is_empty() {
                fail("menu needs files");
            }
            std::process::exit(ui::picker(locations, exe(), files));
        }
        Some("progress") => std::process::exit(ui::progress(locations, exe())),
        Some("jobs") => {
            let wait = match (args.get(1).map(String::as_str), args.get(2)) {
                (Some("--wait-ms"), Some(n)) => n.parse().unwrap_or_else(|_| fail("--wait-ms needs a number")),
                (None, _) => 0,
                _ => fail("usage: jobs [--wait-ms N]"),
            };
            let mut c = HelperClient::connect(&locations, &exe(), "cli").unwrap_or_else(|e| fail(&e.message));
            // The first call reads the current revision; with a wait, the second waits for the next change.
            let (revision, jobs) = c.jobs(0, Duration::ZERO, false).unwrap_or_else(|e| fail(&e.message));
            let (revision, jobs) =
                if wait > 0 { c.jobs(revision, Duration::from_millis(wait), false).unwrap_or_else(|e| fail(&e.message)) } else { (revision, jobs) };
            println!("{}", serde_json::json!({"revision": revision, "jobs": jobs}));
        }
        Some("status") => {
            let me = PeerInfo { id: format!("{}.cli", ids::HELPER_ID), version: VERSION.into() };
            let running = arcade_link::client::probe(&locations, ids::HELPER_ID, &me).map(|p| p.version);
            let state = integrations::State::load(&resident::state_path(&locations));
            let reach = state.reach();
            let browsers = browser_rows(&state, &crate::connections::load(&locations));
            let names: Vec<&str> = browsers.iter().filter(|b| b["reached"] == true).filter_map(|b| b["name"].as_str()).collect();
            println!(
                "{}",
                serde_json::json!({"version": VERSION, "running": running, "fileManagers": reach.file_managers, "browsers": names, "browserList": browsers})
            );
        }
        Some("quit") => std::process::exit(quit(&locations, args.get(1).map(String::as_str) == Some("--force"))),
        Some("offers") => {
            let (surface, rest) = match (args.get(1).map(String::as_str), args.get(2)) {
                (Some("--surface"), Some(s)) => (s.clone(), &args[3..]),
                _ => (String::new(), &args[1..]),
            };
            let items: Vec<Item> = paths(rest)
                .iter()
                .map(|p| Item { size: std::fs::metadata(p).ok().map(|m| m.len()), ..Item::new(&crate::jobs::file_content(Path::new(p)).kind) })
                .collect();
            let catalog = Catalog::load(&locations);
            let list = offers::offers(&items, &surface, Registry::load(&locations).apps(), &catalog.rules, &Prefs::load(&locations));
            println!("{}", serde_json::to_string_pretty(&list).unwrap_or_default());
        }
        Some("integrate") => {
            let state = resident::state_path(&locations);
            let done = if args.get(1).map(String::as_str) == Some("--remove") {
                // Uninstall: the entries, then the helper's card.
                let done = integrations::remove_all(&state);
                integrations::windows::remove_aumid_registration().ok();
                std::fs::remove_file(resident::helper_icon_path(&locations)).ok();
                std::fs::remove_file(locations.manifest(ids::HELPER_ID)).ok();
                done
            } else {
                let r = Resident::new(locations, Home::discover(), exe(), VERSION);
                r.refresh_integrations()
            };
            match done {
                Ok(d) => println!("{} written, {} removed", d.written, d.removed),
                Err(e) => fail(&e.to_string()),
            }
        }
        _ => {
            println!("{HELP}");
            if !args.is_empty() {
                std::process::exit(2);
            }
        }
    }
    // Give a detached child (a started resident) a moment before the menu's process ends.
    std::thread::sleep(Duration::from_millis(10));
}

/// One row per browser installed for this user (Arcade Tools' Everywhere page): its name, family, whether the
/// helper's host file reaches it, and the extension's last ping from it (`connected`), if any.
pub fn browser_rows(state: &integrations::State, connections: &[crate::connections::Connection]) -> Vec<serde_json::Value> {
    let os = arcade_link::paths::current_platform();
    let file = format!("{}.json", ids::HOST_NAME);
    integrations::browsers::found(os, &Home::discover())
        .iter()
        .map(|b| {
            let reached = if os == "windows" {
                integrations::browsers::windows_registry_key(b.name).is_some_and(|k| state.registry_roots.contains(&k))
            } else {
                state.files.contains(&b.hosts.join(&file))
            };
            let connected =
                connections.iter().find(|c| c.browser.eq_ignore_ascii_case(b.name)).map(|c| serde_json::json!({"at": c.at, "extension": c.extension}));
            serde_json::json!({"name": b.name, "family": if b.chromium { "chromium" } else { "firefox" }, "reached": reached, "connected": connected})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_file_arg_handles_windows_and_unix_file_uris() {
        assert_eq!(parse_file_arg("file:///C:/Users/a/hello%20world.txt"), PathBuf::from("C:/Users/a/hello world.txt"));
        assert_eq!(parse_file_arg("file://localhost/D:/data/table.csv"), PathBuf::from("D:/data/table.csv"));
        assert_eq!(parse_file_arg("file:///home/u/hello%20world.txt"), PathBuf::from("/home/u/hello world.txt"));
        assert_eq!(parse_file_arg(r"C:\Users\a\plain.txt"), PathBuf::from(r"C:\Users\a\plain.txt"));
    }

    #[test]
    fn strip_windows_verbatim_removes_device_and_unc_prefixes() {
        assert_eq!(strip_windows_verbatim_str(r"\\?\C:\Users\a\hello world.txt"), r"C:\Users\a\hello world.txt");
        assert_eq!(strip_windows_verbatim_str(r"\\?\UNC\server\share\file.txt"), r"\\server\share\file.txt");
        assert_eq!(strip_windows_verbatim_str(r"C:\Users\a\file.txt"), r"C:\Users\a\file.txt");
    }
}
