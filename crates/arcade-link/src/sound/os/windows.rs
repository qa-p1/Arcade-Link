//! Windows Sound panel scheme, app event files and the notification state.

use super::{gates_from_windows, OsGates};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The default value of `HKCU\<subkey>`, expanded, or `None` when missing.
pub(crate) fn default_value(subkey: &str) -> Option<String> {
    let key = wide(subkey);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut size = 0u32;
    let code = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) };
    if code != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let code = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), flags, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    if code != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub(super) fn event_current(app_id: &str, event: &str) -> Option<String> {
    default_value(&format!(r"AppEvents\Schemes\Apps\{app_id}\{event}\.Current"))
}

pub(super) fn read() -> OsGates {
    let scheme = default_value(r"AppEvents\Schemes");
    let mut state = 0;
    let quns = (unsafe { SHQueryUserNotificationState(&mut state) } == 0).then_some(state);
    gates_from_windows(scheme.as_deref(), quns)
}
