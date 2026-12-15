//! The OS settings that gate UI sounds: whether apps may play UI and input
//! sounds, and whether Do Not Disturb is on. Reading never panics; anything
//! unknown reads as sounds allowed and no Do Not Disturb.
//!
//! Volume and mute are not read: clips play through the app's own audio
//! stream, which the OS mixer already scales and mutes.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(all(windows, test))]
pub(crate) use windows::default_value as windows_default_value;

use std::path::PathBuf;

/// What the OS allows right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OsGates {
    pub ui_sounds: bool,
    pub input_feedback: bool,
    pub dnd: bool,
}

impl Default for OsGates {
    fn default() -> Self {
        OsGates { ui_sounds: true, input_feedback: true, dnd: false }
    }
}

/// Reads the current OS settings.
pub fn read_os_gates() -> OsGates {
    #[cfg(target_os = "linux")]
    return linux::read();
    #[cfg(target_os = "macos")]
    return macos::read();
    #[cfg(windows)]
    return windows::read();
    #[allow(unreachable_code)]
    OsGates::default()
}

/// Windows only: the file the user set for this app's event in the Sound panel.
/// `None`: not registered (play the built-in clip); `Some(None)`: the user chose no sound;
/// `Some(Some(path))`: play that file. Always `None` on other systems.
pub fn windows_event_file(app_id: &str, event: &str) -> Option<Option<PathBuf>> {
    #[cfg(windows)]
    return event_file_from(windows::event_current(app_id, event));
    #[allow(unreachable_code)]
    {
        let _ = (app_id, event);
        None
    }
}

/// GNOME's settings (also honoured by most other Linux desktops that ship the schemas).
/// `read(schema, key)` returns `None` when the schema, key or GIO itself is missing.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn gates_from_gsettings(read: impl Fn(&str, &str) -> Option<bool>) -> OsGates {
    // `input-feedback-sounds` is deliberately not read: it ships `false` and almost nobody
    // changes it, so honouring it would silence every Frequent sound on any system that has
    // the GNOME schemas installed. Frequent sounds follow `event-sounds` and the app's own
    // Frequent switch instead.
    let d = OsGates::default();
    let ui = read("org.gnome.desktop.sound", "event-sounds").unwrap_or(d.ui_sounds);
    OsGates { ui_sounds: ui, input_feedback: ui, dnd: read("org.gnome.desktop.notifications", "show-banners").map_or(d.dnd, |banners| !banners) }
}

/// Windows: `scheme` is the default value of `HKCU\AppEvents\Schemes` (`.None` for "No Sounds");
/// `notification_state` is `SHQueryUserNotificationState`'s answer.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn gates_from_windows(scheme: Option<&str>, notification_state: Option<i32>) -> OsGates {
    let ui = !scheme.is_some_and(|s| s.eq_ignore_ascii_case(".None"));
    // QUNS_BUSY 2, QUNS_RUNNING_D3D_FULL_SCREEN 3, QUNS_PRESENTATION_MODE 4, QUNS_QUIET_TIME 6.
    let dnd = matches!(notification_state, Some(2 | 3 | 4 | 6));
    OsGates { ui_sounds: ui, input_feedback: ui, dnd }
}

/// macOS: the value of `com.apple.sound.uiaudio.enabled` ("Play user interface sound effects").
/// Do Not Disturb has no public API, so it always reads as off.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn gates_from_macos(uiaudio: Option<i64>) -> OsGates {
    let ui = uiaudio != Some(0);
    OsGates { ui_sounds: ui, input_feedback: ui, dnd: false }
}

/// The `.Current` default value of an app event key in the Windows Sound panel.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn event_file_from(current: Option<String>) -> Option<Option<PathBuf>> {
    current.map(|v| if v.trim().is_empty() { None } else { Some(PathBuf::from(v)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gates_without_gio() {
        assert_eq!(gates_from_gsettings(|_, _| None), OsGates::default());
    }

    #[test]
    fn gnome_event_sounds_off() {
        let g = gates_from_gsettings(|schema, key| match (schema, key) {
            ("org.gnome.desktop.sound", "event-sounds") => Some(false),
            ("org.gnome.desktop.notifications", "show-banners") => Some(false),
            _ => None,
        });
        assert_eq!(g, OsGates { ui_sounds: false, input_feedback: false, dnd: true });
    }

    #[test]
    fn gnome_input_feedback_default_does_not_mute_frequent() {
        let g = gates_from_gsettings(|schema, key| match (schema, key) {
            ("org.gnome.desktop.sound", "input-feedback-sounds") => Some(false),
            ("org.gnome.desktop.sound", "event-sounds") => Some(true),
            _ => None,
        });
        assert!(g.input_feedback);
    }

    #[test]
    fn windows_no_sounds_scheme() {
        assert!(!gates_from_windows(Some(".None"), Some(5)).ui_sounds);
        assert!(gates_from_windows(Some(".Default"), None).ui_sounds);
        assert!(gates_from_windows(None, Some(6)).dnd);
        assert!(!gates_from_windows(None, Some(5)).dnd);
    }

    #[test]
    fn windows_event_blanked_is_some_none() {
        assert_eq!(event_file_from(None), None);
        assert_eq!(event_file_from(Some(String::new())), Some(None));
        assert_eq!(event_file_from(Some(r"C:\Windows\Media\chord.wav".into())), Some(Some(r"C:\Windows\Media\chord.wav".into())));
    }

    #[test]
    fn macos_key_missing_is_on() {
        assert_eq!(gates_from_macos(None), OsGates::default());
        assert!(!gates_from_macos(Some(0)).ui_sounds);
        assert!(gates_from_macos(Some(1)).ui_sounds);
    }

    #[test]
    fn reading_never_panics() {
        let _ = read_os_gates();
        let _ = windows_event_file("arcade.wheel", "wheel.select");
    }
}
