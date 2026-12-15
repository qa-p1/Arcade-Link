//! The `Sounds` handle: gating, never blocking, never panicking.
#![cfg(feature = "sound")]

use arcade_link::paths::Locations;
use arcade_link::sound::testing::Recorder;
use arcade_link::sound::{AppOverride, Clip, Options, OsGates, Output, Sounds};
use std::time::{Duration, Instant};

fn locations(tag: &str) -> Locations {
    let dir = std::env::temp_dir().join(format!("arcade-link-sound-play-{tag}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    Locations::under(&dir)
}

fn opts() -> Options {
    Options { started: Instant::now() - Duration::from_secs(5), os: || OsGates::default(), ..Options::default() }
}

#[test]
fn recorder_sees_gated_events() {
    let rec = Recorder::default();
    let s = Sounds::with("arcade.wheel", &locations("gated"), Box::new(rec.clone()), opts());
    s.play("wheel.select");
    s.play("wheel.select");
    s.sync();
    assert_eq!(rec.events(), vec![("select".to_string(), 0.6)]);
}

#[test]
fn variants_pick_by_index() {
    let rec = Recorder::default();
    let s = Sounds::with("arcade.wheel", &locations("variants"), Box::new(rec.clone()), opts());
    s.play_arg("wheel.hover", 4);
    s.play_arg("control.toggle", 0);
    s.play_arg("control.toggle", 9);
    s.sync();
    let names: Vec<String> = rec.events().into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["tick-4", "switch-off"]);
}

#[test]
fn override_turns_an_app_off() {
    let rec = Recorder::default();
    let s = Sounds::with("arcade.find", &locations("override"), Box::new(rec.clone()), opts());
    s.set_override(AppOverride { enabled: Some(false), ..AppOverride::default() });
    s.play("find.open");
    s.set_override(AppOverride { volume: Some(100), ..AppOverride::default() });
    s.play("find.launch");
    s.sync();
    assert_eq!(rec.events(), vec![("select".to_string(), 1.0)]);
}

#[test]
fn suite_switch_off_is_respected() {
    let l = locations("suite");
    arcade_link::sound::SuitePrefs { enabled: false, ..Default::default() }.save(&l).unwrap();
    let rec = Recorder::default();
    let s = Sounds::with("arcade.find", &l, Box::new(rec.clone()), opts());
    s.play("find.open");
    s.sync();
    assert!(rec.events().is_empty());
}

#[test]
fn unknown_event_is_ignored() {
    let rec = Recorder::default();
    let s = Sounds::with("arcade.find", &locations("unknown"), Box::new(rec.clone()), opts());
    s.play("find.explode");
    s.play_arg("find.open", 3);
    s.sync();
    assert_eq!(rec.events().len(), 1);
}

#[test]
fn play_is_non_blocking() {
    struct Slow;
    impl Output for Slow {
        fn play(&mut self, _: &Clip, _: f32) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let s = Sounds::with("arcade.find", &locations("slow"), Box::new(Slow), opts());
    let t = Instant::now();
    for _ in 0..1000 {
        s.play("find.nav");
    }
    assert!(t.elapsed() < Duration::from_millis(50), "{:?}", t.elapsed());
}

#[test]
fn play_without_device_is_silent() {
    struct Broken;
    impl Output for Broken {
        fn play(&mut self, _: &Clip, _: f32) {
            panic!("no audio device");
        }
    }
    let s = Sounds::with("arcade.find", &locations("broken"), Box::new(Broken), opts());
    s.play("find.open");
    s.sync();
    s.play("find.close");
    s.sync();
}

#[test]
fn startup_window_is_quiet() {
    let rec = Recorder::default();
    let o = Options { started: Instant::now(), os: || OsGates::default(), ..Options::default() };
    let s = Sounds::with("arcade.find", &locations("startup"), Box::new(rec.clone()), o);
    s.play("find.open");
    s.sync();
    assert!(rec.events().is_empty());
}

#[test]
fn os_ui_sounds_off_is_respected() {
    let rec = Recorder::default();
    let o = Options { os: || OsGates { ui_sounds: false, ..OsGates::default() }, ..opts() };
    let s = Sounds::with("arcade.find", &locations("os"), Box::new(rec.clone()), o);
    s.play("find.open");
    s.sync();
    assert!(rec.events().is_empty());
}

#[test]
fn worker_exits_when_idle() {
    let rec = Recorder::default();
    let o = Options { idle: Duration::from_millis(50), ..opts() };
    let s = Sounds::with("arcade.find", &locations("idle"), Box::new(rec.clone()), o);
    s.play("find.open");
    s.sync();
    assert!(s.worker_running());
    std::thread::sleep(Duration::from_millis(200));
    assert!(!s.worker_running());
    s.play("find.close");
    s.sync();
    assert_eq!(rec.events().len(), 2);
}
