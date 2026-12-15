//! The sound event table (`spec/sound-events.json`) covers SOUND-SPEC §4 exactly,
//! and every clip it names is rendered under `assets/sounds/glass/`.

use serde_json::Value;
use std::path::Path;

const IDS: [&str; 52] = [
    "wheel.open",
    "wheel.hover",
    "wheel.select",
    "wheel.cancel",
    "wheel.sub",
    "wheel.disabled",
    "find.open",
    "find.nav",
    "find.none",
    "find.launch",
    "find.copy",
    "find.reveal",
    "find.close",
    "look.open",
    "look.close",
    "look.next",
    "look.fail",
    "lens.arm",
    "lens.snap",
    "lens.capture",
    "lens.detect",
    "lens.done",
    "lens.fail",
    "box.start",
    "box.step",
    "box.done",
    "box.quick",
    "box.undo",
    "box.fail",
    "clipboard.copy",
    "clipboard.synced",
    "clipboard.received",
    "clipboard.paste",
    "clipboard.pin",
    "clipboard.delete",
    "clipboard.paired",
    "clipboard.pairfail",
    "shelf.show",
    "shelf.hover",
    "shelf.drop",
    "shelf.group",
    "shelf.remove",
    "shelf.out",
    "shelf.clear",
    "control.end",
    "control.toggle",
    "control.clean",
    "control.uninstall",
    "tools.available",
    "tools.done",
    "tools.rollback",
    "tools.fail",
];

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn every_event_has_a_clip() {
    let table: Value = serde_json::from_str(&std::fs::read_to_string(root().join("spec/sound-events.json")).unwrap()).unwrap();
    assert_eq!(table["schema"], 1);
    let events = table["events"].as_object().unwrap();
    let mut ids: Vec<&str> = events.keys().map(String::as_str).collect();
    ids.sort_unstable();
    let mut want = IDS.to_vec();
    want.sort_unstable();
    assert_eq!(ids, want);
    let clip_exists = |c: &str| root().join(format!("assets/sounds/glass/{c}.wav")).is_file();
    for (id, e) in events {
        let clip = e["clip"].as_str().unwrap();
        assert!(clip_exists(clip), "{id}: missing clip {clip}");
        for v in e["variants"].as_array().into_iter().flatten() {
            assert!(clip_exists(v.as_str().unwrap()), "{id}: missing variant {v}");
        }
        assert!(matches!(e["level"].as_str(), Some("normal" | "frequent" | "hero")), "{id}: level");
    }
}

#[cfg(feature = "sound")]
#[test]
fn every_app_has_its_events_and_labels() {
    use arcade_link::sound::app_events;
    let counts = [
        ("arcade.wheel", 6),
        ("arcade.find", 7),
        ("arcade.look", 4),
        ("arcade.lens", 6),
        ("arcade.box", 6),
        ("arcade.clipboard", 8),
        ("arcade.shelf", 7),
        ("arcade.control", 4),
        ("arcade.tools", 4),
    ];
    for (app, n) in counts {
        let ev = app_events(app);
        assert_eq!(ev.len(), n, "{app}");
        assert!(ev.iter().all(|e| !e.label.is_empty()), "{app}");
    }
    assert!(arcade_link::sound::register("arcade.wheel", "Arcade Wheel", &std::env::temp_dir()).is_ok());
}
