//! UI sounds for Arcade apps (SPEC §8.8, rules SND-1..3).
//!
//! The clips are the Glass voice rendered from the approved sound bench
//! (`tools/sounds`), the event table is `spec/sound-events.json`, and the
//! policy gate is replayed against `spec/vectors/sound.json` here and in
//! the Qt twin (`qt/ArcadeSound.*`).
//!
//! ```no_run
//! # use arcade_link::{paths::Locations, sound::Sounds};
//! let sounds = Sounds::start("arcade.wheel", &Locations::discover());
//! sounds.play("wheel.select");
//! ```

mod clips;
mod gate;
mod handle;
mod os;
mod output;
mod prefs;
mod register;
pub mod testing;

pub use clips::{all as all_clips, clip, Clip, RATE};
pub use gate::{events, rules, Env, EventDef, Gate, Level, Rules};
pub use handle::{Options, Sounds};
pub use os::{read_os_gates, windows_event_file, OsGates};
pub use output::{system_backend, system_output, Output, Silent};
pub use prefs::{effective, AppOverride, SuitePrefs};
pub use register::{app_events, register, unregister};
