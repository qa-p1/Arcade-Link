//! The suite sound settings (`sound.json` beside the registry) and each app's override.

use crate::paths::{self, Locations};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io;

/// Current `sound.json` schema.
pub const SCHEMA: u32 = 1;

/// The suite-wide sound settings. Unknown fields from newer versions survive a save (FS-2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuitePrefs {
    pub schema: u32,
    pub enabled: bool,
    pub volume: u8,
    pub frequent: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for SuitePrefs {
    fn default() -> Self {
        SuitePrefs { schema: SCHEMA, enabled: true, volume: 60, frequent: true, extra: Map::new() }
    }
}

/// One app's own sound settings, kept under the key `sound` in that app's settings.
/// `None` follows the suite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frequent: Option<bool>,
}

impl SuitePrefs {
    /// The saved settings. A missing or malformed file, or a malformed field, reads as the default.
    pub fn load(locations: &Locations) -> SuitePrefs {
        let Some(Value::Object(map)) = std::fs::read_to_string(locations.sound_prefs()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
            return SuitePrefs::default();
        };
        let d = SuitePrefs::default();
        let mut extra = map.clone();
        let mut take = |k: &str| extra.remove(k);
        let enabled = take("enabled").and_then(|v| v.as_bool()).unwrap_or(d.enabled);
        let volume = take("volume").and_then(|v| v.as_u64()).map_or(d.volume, |v| v.min(100) as u8);
        let frequent = take("frequent").and_then(|v| v.as_bool()).unwrap_or(d.frequent);
        let schema = take("schema").and_then(|v| v.as_u64()).map_or(SCHEMA, |v| v as u32);
        SuitePrefs { schema: schema.max(SCHEMA), enabled, volume, frequent, extra }
    }

    /// Writes the settings atomically (FS-3).
    pub fn save(&self, locations: &Locations) -> io::Result<()> {
        let mut out = self.clone();
        out.volume = out.volume.min(100);
        let text = serde_json::to_string_pretty(&out).map_err(io::Error::other)?;
        paths::write_atomic(&locations.sound_prefs(), text.as_bytes(), false)
    }
}

/// The settings that apply to one app: its override where set, else the suite's.
/// Returns `(enabled, volume, frequent)`; volume is clamped to 100.
pub fn effective(suite: &SuitePrefs, app: &AppOverride) -> (bool, u8, bool) {
    (app.enabled.unwrap_or(suite.enabled), app.volume.unwrap_or(suite.volume).min(100), app.frequent.unwrap_or(suite.frequent))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(tag: &str) -> (std::path::PathBuf, Locations) {
        let dir = std::env::temp_dir().join(format!("arcade-link-sound-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let l = Locations::under(&dir);
        (dir, l)
    }

    fn write(l: &Locations, text: &str) {
        let p = l.sound_prefs();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn missing_suite_prefs_defaults() {
        let (dir, l) = loc("missing");
        let p = SuitePrefs::load(&l);
        assert_eq!((p.enabled, p.volume, p.frequent), (true, 60, true));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn corrupt_suite_prefs_defaults() {
        let (dir, l) = loc("corrupt");
        for text in ["{not json", "[1,2]", "3", ""] {
            write(&l, text);
            assert_eq!(SuitePrefs::load(&l), SuitePrefs::default(), "{text}");
        }
        write(&l, r#"{"enabled": "yes", "volume": -4, "frequent": false}"#);
        let p = SuitePrefs::load(&l);
        assert_eq!((p.enabled, p.volume, p.frequent), (true, 60, false));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn future_schema_reads_known_fields() {
        let (dir, l) = loc("future");
        write(&l, r#"{"schema": 7, "enabled": false, "volume": 30, "frequent": true, "spatial": true}"#);
        let p = SuitePrefs::load(&l);
        assert_eq!((p.schema, p.enabled, p.volume), (7, false, 30));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn unknown_fields_survive_save() {
        let (dir, l) = loc("unknown");
        write(&l, r#"{"schema": 2, "enabled": true, "volume": 40, "frequent": true, "spatial": {"x": 1}}"#);
        let mut p = SuitePrefs::load(&l);
        p.volume = 70;
        p.save(&l).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(l.sound_prefs()).unwrap()).unwrap();
        assert_eq!(v["spatial"]["x"], 1);
        assert_eq!(v["volume"], 70);
        assert_eq!(v["schema"], 2);
        assert_eq!(SuitePrefs::load(&l).volume, 70);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn override_wins_over_suite() {
        let suite = SuitePrefs { enabled: true, volume: 60, frequent: true, ..SuitePrefs::default() };
        assert_eq!(effective(&suite, &AppOverride::default()), (true, 60, true));
        let o = AppOverride { enabled: Some(false), volume: Some(20), frequent: Some(false) };
        assert_eq!(effective(&suite, &o), (false, 20, false));
        let o: AppOverride = serde_json::from_str(r#"{"volume": 35}"#).unwrap();
        assert_eq!(effective(&suite, &o), (true, 35, true));
    }

    #[test]
    fn volume_clamped_to_100() {
        let (dir, l) = loc("clamp");
        write(&l, r#"{"volume": 250}"#);
        assert_eq!(SuitePrefs::load(&l).volume, 100);
        let o = AppOverride { volume: Some(200), ..AppOverride::default() };
        assert_eq!(effective(&SuitePrefs::default(), &o).1, 100);
        std::fs::remove_dir_all(dir).ok();
    }
}
