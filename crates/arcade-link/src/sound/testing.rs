//! A recording output for tests in Link and in the apps.

use super::{Clip, Output};
use std::sync::{Arc, Mutex};

/// Records every clip the gate let through, with its gain (3 decimals).
#[derive(Clone, Default)]
pub struct Recorder(Arc<Mutex<Vec<(String, f32)>>>);

impl Recorder {
    /// What played, oldest first.
    pub fn events(&self) -> Vec<(String, f32)> {
        self.0.lock().map(|v| v.clone()).unwrap_or_default()
    }
}

impl Output for Recorder {
    fn play(&mut self, clip: &Clip, gain: f32) {
        if let Ok(mut v) = self.0.lock() {
            v.push((clip.name.to_string(), (gain * 1000.0).round() / 1000.0));
        }
    }
}
