//! Native messaging host files, so the Arcade extension can reach the helper (PLAN §4.4). Written only for browsers
//! whose settings folder exists, so a computer without Brave never gets a Brave folder.

use serde_json::json;
use std::path::{Path, PathBuf};

use super::{File, Home, Plan, RegKey};
use crate::ids;

fn manifest(exe: &Path, chromium: bool) -> String {
    let mut m = json!({
        "name": ids::HOST_NAME,
        "description": "Arcade: run your Arcade apps' actions from the browser",
        "path": exe.to_string_lossy(),
        "type": "stdio",
    });
    if chromium {
        m["allowed_origins"] = json!([ids::chrome_origin()]);
    } else {
        m["allowed_extensions"] = json!([ids::FIREFOX_ADDON_ID]);
    }
    serde_json::to_string_pretty(&m).unwrap_or_default() + "\n"
}

/// A browser the helper writes a host file for: its name as people know it, whether it is in the Chromium family,
/// the settings folders of which one must exist for it to count as installed, and the host folder it reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Browser {
    pub name: &'static str,
    pub chromium: bool,
    pub settings: Vec<PathBuf>,
    pub hosts: PathBuf,
}

impl Browser {
    pub fn installed(&self) -> bool {
        self.settings.iter().any(|p| p.is_dir())
    }
}

/// Every browser the helper knows on `os` ("linux", "macos"); Windows finds hosts through the registry.
pub fn known(os: &str, home: &Home) -> Vec<Browser> {
    let c = |name, root: PathBuf| Browser { name, chromium: true, settings: vec![root.clone()], hosts: root.join("NativeMessagingHosts") };
    let gecko = |name, settings: Vec<PathBuf>, hosts: PathBuf| Browser { name, chromium: false, settings, hosts };
    if os == "macos" {
        let a = &home.app_data;
        let mozilla = a.join("Mozilla/NativeMessagingHosts");
        return vec![
            c("Chrome", a.join("Google/Chrome")),
            c("Chrome Beta", a.join("Google/Chrome Beta")),
            c("Chromium", a.join("Chromium")),
            c("Brave", a.join("BraveSoftware/Brave-Browser")),
            c("Edge", a.join("Microsoft Edge")),
            c("Vivaldi", a.join("Vivaldi")),
            gecko("Firefox", vec![a.join("Firefox")], mozilla.clone()),
            gecko("Zen", vec![a.join("zen")], mozilla),
            gecko("LibreWolf", vec![a.join("LibreWolf")], a.join("LibreWolf/NativeMessagingHosts")),
        ];
    }
    let cfg = &home.config;
    // Firefox and Zen (Gecko) read the per-user host file only from ~/.mozilla/native-messaging-hosts, also when
    // their profiles live in the newer ~/.config/mozilla or ~/.config/zen (tested on Zen 1.23.4b, 2026-11-29, with
    // probe hosts in ~/.zen, ~/.config/zen and ~/.config/mozilla: only ~/.mozilla was read).
    let mozilla = home.home.join(".mozilla/native-messaging-hosts");
    vec![
        c("Chrome", cfg.join("google-chrome")),
        c("Chrome Beta", cfg.join("google-chrome-beta")),
        c("Chrome Dev", cfg.join("google-chrome-unstable")),
        c("Chromium", cfg.join("chromium")),
        c("Brave", cfg.join("BraveSoftware/Brave-Browser")),
        c("Edge", cfg.join("microsoft-edge")),
        c("Vivaldi", cfg.join("vivaldi")),
        gecko("Firefox", vec![home.home.join(".mozilla/firefox"), cfg.join("mozilla/firefox")], mozilla.clone()),
        gecko("Zen", vec![home.home.join(".zen"), cfg.join("zen")], mozilla),
        gecko("LibreWolf", vec![home.home.join(".librewolf")], home.home.join(".librewolf/native-messaging-hosts")),
    ]
}

/// The browsers installed for this user, on `os`. Windows: the browsers' own data folders.
pub fn found(os: &str, home: &Home) -> Vec<Browser> {
    if os == "windows" {
        let local = &home.app_data;
        let roaming = home.home.join("AppData/Roaming");
        let w = |name, chromium, settings: PathBuf| Browser { name, chromium, settings: vec![settings], hosts: PathBuf::new() };
        return [
            w("Chrome", true, local.join("Google/Chrome/User Data")),
            w("Chromium", true, local.join("Chromium/User Data")),
            w("Brave", true, local.join("BraveSoftware/Brave-Browser/User Data")),
            w("Edge", true, local.join("Microsoft/Edge/User Data")),
            w("Vivaldi", true, local.join("Vivaldi/User Data")),
            w("Firefox", false, roaming.join("Mozilla/Firefox")),
            w("Zen", false, roaming.join("zen")),
        ]
        .into_iter()
        .filter(Browser::installed)
        .collect();
    }
    known(os, home).into_iter().filter(Browser::installed).collect()
}

/// Registry vendor prefix for a known Windows browser name (`found("windows", ...)`).
fn windows_vendor(name: &str) -> Option<&'static str> {
    match name {
        "Chrome" => Some(r"Software\Google\Chrome"),
        "Chromium" => Some(r"Software\Chromium"),
        "Brave" => Some(r"Software\BraveSoftware\Brave-Browser"),
        "Edge" => Some(r"Software\Microsoft\Edge"),
        "Vivaldi" => Some(r"Software\Vivaldi"),
        "Firefox" | "Zen" => Some(r"Software\Mozilla"),
        _ => None,
    }
}

/// Full `HKCU`-relative NativeMessagingHosts registry key for a Windows browser name.
pub fn windows_registry_key(name: &str) -> Option<String> {
    windows_vendor(name).map(|vendor| format!(r"{vendor}\NativeMessagingHosts\{}", ids::HOST_NAME))
}

/// The plan for `os` ("linux", "macos", "windows").
pub fn plan_for(os: &str, exe: &Path, home: &Home) -> Plan {
    let mut plan = Plan::default();
    let file = format!("{}.json", ids::HOST_NAME);
    if os == "windows" {
        // Windows finds the host through the registry; the manifests live next to the helper's data.
        // Only write keys and manifests for browsers whose user data folder actually exists.
        // Zen reads Mozilla's key (its vendor is Mozilla).
        let installed = found("windows", home);
        if installed.is_empty() {
            return plan;
        }
        let dir = home.app_data.join("Arcade").join("helper");
        let has_chromium = installed.iter().any(|b| b.chromium);
        let has_firefox = installed.iter().any(|b| !b.chromium);
        if has_chromium {
            plan.files.push(File { path: dir.join("chromium.json"), contents: manifest(exe, true), executable: false });
        }
        if has_firefox {
            plan.files.push(File { path: dir.join("firefox.json"), contents: manifest(exe, false), executable: false });
        }
        let mut seen_keys: Vec<String> = Vec::new();
        for b in installed {
            let Some(key) = windows_registry_key(b.name) else {
                continue;
            };
            if seen_keys.contains(&key) {
                continue;
            }
            seen_keys.push(key.clone());
            let path = dir.join(if b.chromium { "chromium.json" } else { "firefox.json" });
            plan.registry_roots.push(key.clone());
            plan.registry.push(RegKey { path: key, values: vec![(String::new(), path.to_string_lossy().into_owned())] });
        }
        return plan;
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    for b in found(os, home) {
        if !seen.contains(&b.hosts) {
            plan.files.push(File { path: b.hosts.join(&file), contents: manifest(exe, b.chromium), executable: false });
            seen.push(b.hosts);
        }
    }
    plan
}

pub fn plan(exe: &Path, home: &Home) -> Plan {
    plan_for(arcade_link::paths::current_platform(), exe, home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_files_only_for_installed_browsers() {
        let root = std::env::temp_dir().join(format!("arcade-helper-browsers-{}", std::process::id()));
        let home = Home::under(&root);
        std::fs::create_dir_all(home.config.join("google-chrome")).unwrap();
        std::fs::create_dir_all(root.join(".mozilla/firefox")).unwrap();
        let plan = plan_for("linux", Path::new("/opt/arcade/arcade-helper"), &home);
        let paths: Vec<_> = plan.files.iter().map(|f| f.path.strip_prefix(&root).unwrap().to_path_buf()).collect();
        assert_eq!(
            paths,
            [
                PathBuf::from(".config/google-chrome/NativeMessagingHosts/dev.arcade.helper.json"),
                PathBuf::from(".mozilla/native-messaging-hosts/dev.arcade.helper.json")
            ]
        );
        let chrome: serde_json::Value = serde_json::from_str(&plan.files[0].contents).unwrap();
        assert_eq!(chrome["allowed_origins"][0], ids::chrome_origin());
        assert_eq!(chrome["path"], "/opt/arcade/arcade-helper");
        let firefox: serde_json::Value = serde_json::from_str(&plan.files[1].contents).unwrap();
        assert_eq!(firefox["allowed_extensions"][0], ids::FIREFOX_ADDON_ID);
        assert!(firefox.get("allowed_origins").is_none());
        std::fs::remove_dir_all(root).ok();
    }

    fn linux_plan(name: &str, folders: &[&str]) -> (Vec<PathBuf>, Vec<&'static str>) {
        let root = std::env::temp_dir().join(format!("arcade-helper-gecko-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let home = Home::under(&root);
        for f in folders {
            std::fs::create_dir_all(root.join(f)).unwrap();
        }
        let plan = plan_for("linux", Path::new("/opt/arcade/arcade-helper"), &home);
        let paths = plan.files.iter().map(|f| f.path.strip_prefix(&root).unwrap().to_path_buf()).collect();
        let names = found("linux", &home).iter().map(|b| b.name).collect();
        std::fs::remove_dir_all(root).ok();
        (paths, names)
    }

    #[test]
    fn zen_and_firefox_read_the_mozilla_folder_wherever_their_profiles_are() {
        let mozilla = PathBuf::from(".mozilla/native-messaging-hosts/dev.arcade.helper.json");
        // Zen with its profiles in ~/.config/zen and no ~/.mozilla (the owner's computer without Firefox).
        assert_eq!(linux_plan("zen-xdg", &[".config/zen"]), (vec![mozilla.clone()], vec!["Zen"]));
        assert_eq!(linux_plan("zen-old", &[".zen"]), (vec![mozilla.clone()], vec!["Zen"]));
        // Firefox with the newer ~/.config/mozilla profiles.
        assert_eq!(linux_plan("firefox-xdg", &[".config/mozilla/firefox"]), (vec![mozilla.clone()], vec!["Firefox"]));
        // Both share one file; nothing is written into ~/.zen any more.
        assert_eq!(linux_plan("both", &[".mozilla/firefox", ".config/zen"]), (vec![mozilla], vec!["Firefox", "Zen"]));
        // A ~/.mozilla holding only another app's host files is no Firefox.
        assert_eq!(linux_plan("none", &[".mozilla/native-messaging-hosts"]), (vec![], vec![]));
    }

    #[test]
    fn windows_uses_the_registry_only_for_installed_browsers() {
        let root = std::env::temp_dir().join(format!("arcade-helper-win-browsers-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let home = Home::under(&root);

        // No installed browsers -> no manifests and no registry keys.
        let empty = plan_for("windows", Path::new(r"C:\Arcade\arcade-helper.exe"), &home);
        assert!(empty.files.is_empty());
        assert!(empty.registry.is_empty());
        assert!(empty.registry_roots.is_empty());

        // Only Edge + Brave -> chromium.json only, no Chrome/Firefox/Vivaldi keys.
        std::fs::create_dir_all(home.app_data.join("Microsoft/Edge/User Data")).unwrap();
        std::fs::create_dir_all(home.app_data.join("BraveSoftware/Brave-Browser/User Data")).unwrap();
        let chromium_only = plan_for("windows", Path::new(r"C:\Arcade\arcade-helper.exe"), &home);
        assert_eq!(chromium_only.files.len(), 1);
        assert!(chromium_only.files[0].path.ends_with("chromium.json"));
        assert_eq!(
            chromium_only.registry_roots,
            vec![
                r"Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\dev.arcade.helper",
                r"Software\Microsoft\Edge\NativeMessagingHosts\dev.arcade.helper",
            ]
        );

        // Adding both Firefox and Zen emits firefox.json and a single deduplicated Mozilla key.
        std::fs::create_dir_all(root.join("AppData/Roaming/Mozilla/Firefox")).unwrap();
        std::fs::create_dir_all(root.join("AppData/Roaming/zen")).unwrap();
        let both = plan_for("windows", Path::new(r"C:\Arcade\arcade-helper.exe"), &home);
        assert_eq!(both.files.len(), 2);
        assert!(both.registry.iter().any(|k| k.path == r"Software\Mozilla\NativeMessagingHosts\dev.arcade.helper" && k.values[0].1.ends_with("firefox.json")));
        assert_eq!(both.registry_roots.len(), 3);
        assert!(!both.registry_roots.iter().any(|k| k.contains("Google\\Chrome")));
        std::fs::remove_dir_all(root).ok();
    }
}
