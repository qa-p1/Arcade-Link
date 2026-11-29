//! The browser methods against real Link servers standing in for apps: `answer` asks a running app's `live` action
//! within the budget, `devices` lists Arcade Clipboard's devices, and `ping` is remembered for Arcade Tools.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arcade_helper::bridge::Bridge;
use arcade_helper::native::Caller;
use arcade_link::content::Content;
use arcade_link::manifest::{write_manifest, Action, Manifest};
use arcade_link::server::{Handler, InvokeContext, Reply, Server, ServerConfig};
use arcade_link::wire::{InvokeRequest, InvokeResult, PeerInfo};
use arcade_link::{ErrorCode, LinkError, Locations};

/// "Arcade Calc": a quick unit answer, and a slow one that misses any budget.
struct Calc;

impl Handler for Calc {
    fn describe(&self) -> Vec<Action> {
        calc_actions()
    }
    fn invoke(&self, request: InvokeRequest, _ctx: &InvokeContext) -> Result<Reply, LinkError> {
        let text = request.inputs.first().and_then(|c| c.text.clone()).unwrap_or_default();
        match (request.action.as_str(), text.as_str()) {
            ("calc.units", "5 mi") => Ok(Reply::Done(InvokeResult::message("5 mi = 8.05 km"))),
            ("calc.slow", _) => {
                std::thread::sleep(Duration::from_millis(600));
                Ok(Reply::Done(InvokeResult::message("too late")))
            }
            _ => Err(LinkError::new(ErrorCode::UnsupportedInput, "not a quantity")),
        }
    }
}

fn calc_actions() -> Vec<Action> {
    vec![
        serde_json::from_value(json!({"id": "calc.units", "title": "Units", "accepts": ["text/plain"], "live": true, "rank": {"text/plain": 80}})).unwrap(),
        serde_json::from_value(json!({"id": "calc.slow", "title": "Slow", "accepts": ["text/plain"], "live": true, "rank": {"text/plain": 90}})).unwrap(),
        // Not live: never asked while a menu opens.
        serde_json::from_value(json!({"id": "calc.save", "title": "Save", "accepts": ["text/plain"]})).unwrap(),
    ]
}

/// "Arcade Clipboard" with two other devices.
struct Clipboard;

impl Handler for Clipboard {
    fn describe(&self) -> Vec<Action> {
        vec![serde_json::from_value(json!({"id": "clipboard.devices", "title": "My devices", "produces": ["structured/devices"], "surfaces": ["internal"]}))
            .unwrap()]
    }
    fn invoke(&self, _request: InvokeRequest, _ctx: &InvokeContext) -> Result<Reply, LinkError> {
        let devices = json!([{"name": "Pixel 9", "platform": "android", "online": true}, {"name": "Work laptop", "platform": "windows", "online": false}]);
        Ok(Reply::Done(InvokeResult { outputs: vec![Content::structured("devices", devices)], message: None, data: None }))
    }
}

fn world(name: &str) -> (PathBuf, Locations) {
    let root = std::env::temp_dir().join(format!("arcade-helper-browser-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let locations = Locations::under(&root);
    for d in [&locations.registry, &locations.runtime, &locations.handoff] {
        std::fs::create_dir_all(d).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    (root, locations)
}

fn card(locations: &Locations, id: &str, actions: Vec<Action>) {
    let exe = std::env::current_exe().unwrap();
    let mut m = Manifest::new(id, "1.0.0", &exe.to_string_lossy());
    m.actions = actions;
    write_manifest(locations, &m).unwrap();
}

fn serve(locations: &Locations, id: &str, handler: Arc<dyn Handler>) -> Server {
    Server::start(ServerConfig { app: PeerInfo { id: id.into(), version: "1.0.0".into() }, locations: locations.clone() }, handler).unwrap()
}

fn bridge(locations: &Locations, caller: Caller) -> Bridge {
    Bridge { locations: locations.clone(), exe: "/nonexistent".into(), caller }
}

fn chrome() -> Caller {
    Caller::Chromium { extension_id: arcade_helper::ids::CHROME_EXTENSION_ID.into() }
}

#[test]
fn answer_comes_from_a_running_apps_live_action_within_the_budget() {
    let (root, l) = world("answer");
    card(&l, "arcade.calc", calc_actions());
    let b = bridge(&l, chrome());
    // Not running: no answer, and nothing is started.
    assert_eq!(b.handle("answer", &json!({"text": "5 mi"})).unwrap(), json!({}));
    let _server = serve(&l, "arcade.calc", Arc::new(Calc));
    // The slow action ranks first but misses a 300 ms budget; the quick one still answers, without waiting for it.
    let started = Instant::now();
    let answer = b.handle("answer", &json!({"text": " 5 mi ", "budgetMs": 300})).unwrap();
    assert_eq!(answer, json!({"answer": "5 mi = 8.05 km", "app": "arcade.calc", "ref": "arcade.calc/calc.units"}));
    assert!(started.elapsed() < Duration::from_millis(400), "took {:?}", started.elapsed());
    // On its own, the quick one answers well within the extension's 150 ms.
    card(&l, "arcade.calc", calc_actions().into_iter().filter(|a| a.id != "calc.slow").collect());
    let started = Instant::now();
    let answer = b.handle("answer", &json!({"text": "5 mi"})).unwrap();
    assert_eq!(answer["answer"], "5 mi = 8.05 km");
    assert!(started.elapsed() < Duration::from_millis(150), "took {:?}", started.elapsed());
    // Text that isn't for it, empty text and long or multi-line text get nothing.
    for text in ["hello", "", "5 mi\nand more", &"x".repeat(500)] {
        assert_eq!(b.handle("answer", &json!({ "text": text })).unwrap(), json!({}), "{text:?}");
    }
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn devices_come_from_arcade_clipboard() {
    let (root, l) = world("devices");
    let b = bridge(&l, chrome());
    assert_eq!(b.handle("devices", &json!({})).unwrap(), json!({"installed": false, "running": false, "devices": []}));
    card(&l, "arcade.clipboard", Clipboard.describe());
    assert_eq!(b.handle("devices", &json!({})).unwrap(), json!({"installed": true, "running": false, "devices": []}));
    let _server = serve(&l, "arcade.clipboard", Arc::new(Clipboard));
    let listed = b.handle("devices", &json!({})).unwrap();
    assert_eq!(listed["running"], true);
    assert_eq!(
        listed["devices"],
        json!([{"name": "Pixel 9", "platform": "android", "online": true}, {"name": "Work laptop", "platform": "windows", "online": false}])
    );
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_ping_is_remembered_per_browser() {
    let (root, l) = world("ping");
    let zen = Caller::Firefox { addon_id: arcade_helper::ids::FIREFOX_ADDON_ID.into() };
    let answer = bridge(&l, zen).handle("ping", &json!({"browser": "Zen", "version": "1.0.0"})).unwrap();
    assert_eq!(answer["helper"], env!("CARGO_PKG_VERSION"));
    bridge(&l, chrome()).handle("ping", &json!({"browser": "Google Chrome", "version": "1.0.0<b>"})).unwrap();
    let list = arcade_helper::connections::load(&l);
    let seen: Vec<(&str, &str, &str)> = list.iter().map(|c| (c.browser.as_str(), c.family.as_str(), c.extension.as_str())).collect();
    assert_eq!(seen, [("Chrome", "chromium", "1.0.0b"), ("Zen", "firefox", "1.0.0")]);
    assert!(list.iter().all(|c| c.at > 0));
    let _: Value = serde_json::to_value(&list).unwrap();
    std::fs::remove_dir_all(root).ok();
}
