//! UI sounds for Arcade apps (SPEC §8.8, rules SND-1..3).
//!
//! The clips are the Glass voice rendered from the approved sound bench
//! (`tools/sounds`), the event table is `spec/sound-events.json`, and the
//! policy gate is replayed against `spec/vectors/sound.json` here and in
//! the Qt twin (`qt/ArcadeSound.*`).

mod gate;

pub use gate::{events, Env, EventDef, Gate, Level, Rules};
