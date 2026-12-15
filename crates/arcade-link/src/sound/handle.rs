//! The `Sounds` handle each app keeps: `play` hands the event to one worker
//! thread and returns at once. The worker gates it and plays it, and exits
//! after a stretch of silence so an idle app runs no audio thread (RT-6).

use super::clips::{clip, Clip};
use super::gate::{events, Env, Gate};
use super::os::{read_os_gates, OsGates};
use super::output::{system_output, Output};
use super::prefs::{effective, AppOverride, SuitePrefs};
use crate::paths::Locations;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often the worker re-reads `sound.json` and the OS settings.
const REFRESH: Duration = Duration::from_secs(2);

/// Knobs for tests and special hosts. `Options::default()` is what apps use.
#[derive(Clone, Copy)]
pub struct Options {
    /// When the app started (the quiet window counts from here).
    pub started: Instant,
    /// The worker exits after this long without a sound.
    pub idle: Duration,
    /// Reads the OS sound settings.
    pub os: fn() -> OsGates,
}

impl Default for Options {
    fn default() -> Self {
        Options { started: Instant::now(), idle: Duration::from_secs(30), os: read_os_gates }
    }
}

enum Msg {
    Play { event: String, arg: Option<u8>, at: Instant },
    Override(AppOverride),
    Sync(Sender<()>),
}

struct Shared {
    app_id: String,
    locations: Locations,
    options: Options,
    output: Mutex<Box<dyn Output>>,
    state: Mutex<State>,
    tx: Mutex<Option<Sender<Msg>>>,
    running: AtomicBool,
}

struct State {
    gate: Gate,
    app: AppOverride,
    suite: SuitePrefs,
    os: OsGates,
    read_at: Option<Instant>,
}

/// An app's sound player. Cheap to clone; every clone shares one worker.
#[derive(Clone)]
pub struct Sounds(Arc<Shared>);

impl Sounds {
    /// The player for `app_id`, playing through the system's sound output.
    pub fn start(app_id: &str, locations: &Locations) -> Sounds {
        Sounds::with(app_id, locations, system_output(app_id), Options::default())
    }

    /// The player with a chosen output and options (tests, tools).
    pub fn with(app_id: &str, locations: &Locations, output: Box<dyn Output>, options: Options) -> Sounds {
        Sounds(Arc::new(Shared {
            app_id: app_id.to_string(),
            locations: locations.clone(),
            options,
            output: Mutex::new(output),
            state: Mutex::new(State {
                gate: Gate::new(options.started),
                app: AppOverride::default(),
                suite: SuitePrefs::default(),
                os: OsGates::default(),
                read_at: None,
            }),
            tx: Mutex::new(None),
            running: AtomicBool::new(false),
        }))
    }

    /// Plays the sound for `event_id` (e.g. `wheel.select`) if the rules allow it.
    pub fn play(&self, event_id: &str) {
        self.send(Msg::Play { event: event_id.to_string(), arg: None, at: Instant::now() });
    }

    /// Plays variant `index` of `event_id` (`wheel.hover` pitch per slice, `control.toggle` off/on).
    /// An event without variants plays its one clip; an index past the end plays nothing.
    pub fn play_arg(&self, event_id: &str, index: u8) {
        self.send(Msg::Play { event: event_id.to_string(), arg: Some(index), at: Instant::now() });
    }

    /// The app's own sound settings (from its settings file, key `sound`).
    pub fn set_override(&self, app: AppOverride) {
        self.send(Msg::Override(app));
    }

    /// The app id this player was made for.
    pub fn app_id(&self) -> &str {
        &self.0.app_id
    }

    /// Waits (up to 2 s) until everything sent so far has been handled. For tests.
    pub fn sync(&self) {
        let (tx, rx) = channel();
        self.send(Msg::Sync(tx));
        rx.recv_timeout(Duration::from_secs(2)).ok();
    }

    /// Whether the worker thread is alive. For tests.
    pub fn worker_running(&self) -> bool {
        self.0.running.load(Ordering::SeqCst)
    }

    fn send(&self, msg: Msg) {
        let Ok(mut tx) = self.0.tx.lock() else { return };
        let msg = match tx.as_ref() {
            Some(t) => match t.send(msg) {
                Ok(()) => return,
                Err(e) => e.0,
            },
            None => msg,
        };
        let (t, rx) = channel();
        let shared = Arc::clone(&self.0);
        shared.running.store(true, Ordering::SeqCst);
        let spawned = std::thread::Builder::new().name("arcade-sound".into()).spawn(move || worker(&shared, &rx));
        if spawned.is_err() {
            self.0.running.store(false, Ordering::SeqCst);
            return;
        }
        t.send(msg).ok();
        *tx = Some(t);
    }
}

fn worker(shared: &Shared, rx: &Receiver<Msg>) {
    loop {
        let msg = match rx.recv_timeout(shared.options.idle) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => {
                // Exit only if nothing slipped in: sends happen under this lock.
                let Ok(mut tx) = shared.tx.lock() else { break };
                match rx.try_recv() {
                    Ok(m) => m,
                    Err(_) => {
                        *tx = None;
                        break;
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        handle(shared, msg);
    }
    if let Ok(mut out) = shared.output.lock() {
        catch_unwind(AssertUnwindSafe(|| out.idle())).ok();
    }
    shared.running.store(false, Ordering::SeqCst);
}

fn handle(shared: &Shared, msg: Msg) {
    match msg {
        Msg::Sync(done) => {
            done.send(()).ok();
        }
        Msg::Override(app) => {
            if let Ok(mut st) = shared.state.lock() {
                st.app = app;
            }
        }
        Msg::Play { event, arg, at } => {
            let Some(def) = events().get(&event) else {
                debug_once(&format!("unknown sound event {event}"));
                return;
            };
            let name = match (arg, def.variants.is_empty()) {
                (Some(i), false) => match def.variants.get(usize::from(i)) {
                    Some(v) => v.as_str(),
                    None => return,
                },
                _ => def.clip.as_str(),
            };
            let Some(c) = clip(name) else { return };
            let gain = {
                let Ok(mut st) = shared.state.lock() else { return };
                if st.read_at.is_none_or(|t| at.saturating_duration_since(t) >= REFRESH) {
                    st.suite = SuitePrefs::load(&shared.locations);
                    st.os = (shared.options.os)();
                    st.read_at = Some(at);
                }
                let (enabled, volume, frequent) = effective(&st.suite, &st.app);
                let env = Env { enabled, volume, frequent, os_ui_sounds: st.os.ui_sounds, os_input_feedback: st.os.input_feedback, dnd: st.os.dnd };
                st.gate.decide(def, at, &env)
            };
            if let Some(g) = gain {
                play_safely(shared, &c, &event, g);
            }
        }
    }
}

fn play_safely(shared: &Shared, c: &Clip, event: &str, gain: f32) {
    let Ok(mut out) = shared.output.lock() else { return };
    let ok = catch_unwind(AssertUnwindSafe(|| out.play_event(&shared.app_id, event, c, gain))).is_ok();
    if !ok {
        debug_once("sound output failed; staying silent");
    }
}

fn debug_once(what: &str) {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if let Ok(mut seen) = SEEN.lock() {
        if seen.len() < 32 && !seen.iter().any(|s| s == what) {
            seen.push(what.to_string());
            if std::env::var_os("ARCADE_SOUND_DEBUG").is_some() {
                eprintln!("arcade sound: {what}");
            }
        }
    }
}
