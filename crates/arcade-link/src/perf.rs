//! Instant surfaces (PERF-3, Link 1.4): what an overlay reports about the
//! time from its global shortcut to its first painted frame.
//!
//! Record one sample per show, from the moment the shortcut reached the app to
//! the first frame the compositor got, and put [`FirstFrameStats::to_json`] in
//! `app.status`'s `status.firstFrameMs` (and in `--status` if the app prints
//! one). The budget is 100 ms at the 95th percentile of the last 20 shows.
//!
//! The warm-surface pattern that makes this possible (create the window ahead,
//! keep it hidden, show it only after its first frame is painted; on-demand
//! apps keep it for 60 s after hiding) is in SPEC §7.1 and ARCADE_APP.md PERF-3.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// PERF-3's budget: shortcut to first painted frame, at the 95th percentile.
pub const FIRST_FRAME_BUDGET_MS: u32 = 100;
/// How many recent shows the percentile covers.
pub const FIRST_FRAME_WINDOW: usize = 20;
/// How long an on-demand app keeps its hidden surface (and process) after a hide.
pub const WARM_GRACE: Duration = Duration::from_secs(60);

/// The last [`FIRST_FRAME_WINDOW`] shortcut-to-first-frame times, in milliseconds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirstFrameStats {
    samples: VecDeque<u32>,
}

impl FirstFrameStats {
    pub fn new() -> FirstFrameStats {
        FirstFrameStats { samples: VecDeque::with_capacity(FIRST_FRAME_WINDOW) }
    }

    /// Adds one show's time, dropping the oldest beyond the window.
    pub fn record(&mut self, ms: u32) {
        if self.samples.len() == FIRST_FRAME_WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(ms);
    }

    /// Adds the time since `shortcut` (when the key press reached the app), rounded up to whole milliseconds.
    pub fn record_since(&mut self, shortcut: Instant) -> u32 {
        let d = shortcut.elapsed();
        let ms = d.as_micros().div_ceil(1000).min(u32::MAX as u128) as u32;
        self.record(ms);
        ms
    }

    /// The newest sample.
    pub fn last(&self) -> Option<u32> {
        self.samples.back().copied()
    }

    /// The 95th percentile (nearest rank: the `ceil(0.95 n)`-th smallest) of the samples kept.
    pub fn p95(&self) -> Option<u32> {
        if self.samples.is_empty() {
            return None;
        }
        let mut sorted: Vec<u32> = self.samples.iter().copied().collect();
        sorted.sort_unstable();
        let rank = (sorted.len() * 95).div_ceil(100).max(1);
        Some(sorted[rank - 1])
    }

    pub fn samples(&self) -> usize {
        self.samples.len()
    }

    /// Within budget (or nothing measured yet).
    pub fn within_budget(&self) -> bool {
        self.p95().is_none_or(|p| p <= FIRST_FRAME_BUDGET_MS)
    }

    /// `{"last": ms, "p95": ms, "samples": n}`; `last` and `p95` are null before the first show.
    pub fn to_json(&self) -> Value {
        json!({"last": self.last(), "p95": self.p95(), "samples": self.samples()})
    }
}

/// Reads `status.firstFrameMs` from an `app.status` result (or the status object itself): `(last, p95, samples)`,
/// or `None` when the app doesn't report it or the value is malformed.
pub fn read_first_frame(status: &Value) -> Option<(Option<u64>, Option<u64>, u64)> {
    let v = status.get("status").and_then(|s| s.get("firstFrameMs")).or_else(|| status.get("firstFrameMs"))?;
    let o = v.as_object()?;
    let samples = o.get("samples")?.as_u64()?;
    let num = |k: &str| match o.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or(()),
    };
    Some((num("last").ok()?, num("p95").ok()?, samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p95_over_the_last_twenty() {
        let mut s = FirstFrameStats::new();
        assert_eq!(s.to_json(), json!({"last": null, "p95": null, "samples": 0}));
        assert!(s.within_budget());
        for ms in 1..=30 {
            s.record(ms);
        }
        assert_eq!(s.samples(), 20);
        assert_eq!(s.last(), Some(30));
        // Samples 11..=30; the 19th smallest is 29.
        assert_eq!(s.p95(), Some(29));
        s.record(500);
        assert_eq!(s.p95(), Some(30));
        assert!(s.within_budget());
        let mut one = FirstFrameStats::new();
        one.record(140);
        assert_eq!(one.p95(), Some(140));
        assert!(!one.within_budget());
    }

    #[test]
    fn reads_the_status_field() {
        let mut s = FirstFrameStats::new();
        s.record(42);
        let status = json!({"id": "arcade.find", "status": {"firstFrameMs": s.to_json()}});
        assert_eq!(read_first_frame(&status), Some((Some(42), Some(42), 1)));
        assert_eq!(read_first_frame(&json!({"status": {"firstFrameMs": "fast"}})), None);
        assert_eq!(read_first_frame(&json!({"status": {}})), None);
        assert_eq!(read_first_frame(&json!({"firstFrameMs": {"last": null, "p95": null, "samples": 0}})), Some((None, None, 0)));
    }

    /// Property: p95 is always one of the kept samples, at least the median and at most the maximum.
    #[test]
    fn p95_is_a_kept_sample_between_median_and_max() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for _ in 0..300 {
            let mut s = FirstFrameStats::new();
            let n = 1 + (seed % 40) as usize;
            for _ in 0..n {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                s.record((seed % 400) as u32);
            }
            let mut kept: Vec<u32> = s.samples.iter().copied().collect();
            kept.sort_unstable();
            let p = s.p95().unwrap();
            assert!(kept.contains(&p));
            assert!(p >= kept[(kept.len() - 1) / 2] && p <= *kept.last().unwrap());
        }
    }
}
