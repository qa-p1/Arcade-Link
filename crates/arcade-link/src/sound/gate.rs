//! The policy gate: decides whether a sound plays and at what gain.
//!
//! Pure and clock-injected so the vector file can replay it exactly.

use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How a moment is weighted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Plays at full gain.
    Normal,
    /// Repeats often (hover, arrows, copy): plays at the frequent gain and has its own switch.
    Frequent,
    /// A rare moment (pairing): full gain.
    Hero,
}

/// Everything outside the app that decides whether sound plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Env {
    /// Sounds switched on (suite switch, then the app's own override).
    pub enabled: bool,
    /// 0..=100.
    pub volume: u8,
    /// Frequent sounds switched on.
    pub frequent: bool,
    /// The OS lets apps play UI sounds.
    pub os_ui_sounds: bool,
    /// The OS lets apps play input feedback sounds.
    pub os_input_feedback: bool,
    /// The OS is in Do Not Disturb or focus mode.
    pub dnd: bool,
}

impl Default for Env {
    fn default() -> Self {
        Env { enabled: true, volume: 60, frequent: true, os_ui_sounds: true, os_input_feedback: true, dnd: false }
    }
}

/// One row of `spec/sound-events.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct EventDef {
    /// Filled from the table key, e.g. `wheel.select`.
    #[serde(skip)]
    pub id: String,
    /// Clip name under `assets/sounds/glass/`.
    pub clip: String,
    /// What happens, for people (the Windows Sound panel lists it).
    #[serde(default)]
    pub label: String,
    /// Weight.
    pub level: Level,
    /// Minimum time between two plays of this event.
    #[serde(default, rename = "min_interval_ms", deserialize_with = "millis")]
    pub min_interval: Option<Duration>,
    /// Can play while the app is in the background; muted by Do Not Disturb.
    #[serde(default)]
    pub offscreen: bool,
    /// Alternative clips picked by index (`play_arg`).
    #[serde(default)]
    pub variants: Vec<String>,
}

fn millis<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Duration>, D::Error> {
    Ok(Option::<u64>::deserialize(d)?.map(Duration::from_millis))
}

/// The timing rules, from the table's `rules` object.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Rules {
    pub dedupe_ms: u64,
    pub repeat_window_ms: u64,
    pub repeat_step: f32,
    pub repeat_floor: f32,
    pub frequent_gain: f32,
    pub startup_quiet_ms: u64,
    pub burst_window_ms: u64,
    pub burst_max: usize,
}

#[derive(Deserialize)]
struct Table {
    schema: u32,
    rules: Rules,
    events: HashMap<String, EventDef>,
}

static TABLE: OnceLock<(Rules, HashMap<String, EventDef>)> = OnceLock::new();

fn table() -> &'static (Rules, HashMap<String, EventDef>) {
    TABLE.get_or_init(|| {
        let mut t: Table =
            serde_json::from_str(include_str!("../../../../spec/sound-events.json")).expect("spec/sound-events.json is valid (tests/sound_events.rs)");
        debug_assert_eq!(t.schema, 1);
        for (id, e) in &mut t.events {
            e.id.clone_from(id);
        }
        (t.rules, t.events)
    })
}

/// Every event the suite knows, keyed by id.
pub fn events() -> &'static HashMap<String, EventDef> {
    &table().1
}

/// The shared timing rules.
pub fn rules() -> &'static Rules {
    &table().0
}

#[derive(Clone, Copy)]
struct Last {
    at: Instant,
    repeats: i32,
}

/// Per-app gate state.
pub struct Gate {
    started: Instant,
    last: HashMap<String, Last>,
    recent: VecDeque<Instant>,
}

impl Gate {
    /// `started` is when the app started; nothing plays in the quiet window after it.
    pub fn new(started: Instant) -> Gate {
        Gate { started, last: HashMap::new(), recent: VecDeque::new() }
    }

    /// The gain (0..=1) to play `event` at, or `None` to stay silent.
    pub fn decide(&mut self, event: &EventDef, now: Instant, env: &Env) -> Option<f32> {
        let r = rules();
        let ms = Duration::from_millis;
        if !env.enabled || !env.os_ui_sounds || env.volume == 0 {
            return None;
        }
        if event.level == Level::Frequent && (!env.frequent || !env.os_input_feedback) {
            return None;
        }
        if event.offscreen && env.dnd {
            return None;
        }
        if now.saturating_duration_since(self.started) < ms(r.startup_quiet_ms) {
            return None;
        }
        let prev = self.last.get(&event.id).copied();
        if let Some(p) = prev {
            let since = now.saturating_duration_since(p.at);
            if since < ms(r.dedupe_ms) || event.min_interval.is_some_and(|min| since < min) {
                return None;
            }
        }
        while self.recent.front().is_some_and(|t| now.saturating_duration_since(*t) >= ms(r.burst_window_ms)) {
            self.recent.pop_front();
        }
        if self.recent.len() >= r.burst_max {
            return None;
        }
        let repeats = match prev {
            Some(p) if now.saturating_duration_since(p.at) < ms(r.repeat_window_ms) => p.repeats + 1,
            _ => 0,
        };
        self.last.insert(event.id.clone(), Last { at: now, repeats });
        self.recent.push_back(now);
        let decay = (1.0 - r.repeat_step).powi(repeats).max(r.repeat_floor);
        let level = if event.level == Level::Frequent { r.frequent_gain } else { 1.0 };
        Some(f32::from(env.volume.min(100)) / 100.0 * level * decay)
    }
}
