//! Windows: lists an app's sounds in the Sound control panel so people can
//! change or silence each one there. Other systems have no such panel; there
//! both functions do nothing.

use std::io;
use std::path::Path;

/// Adds `app_id`'s events under `HKCU\AppEvents`, with clips copied to `data_dir/sounds/`.
/// A sound the user already changed (`.Current`) is left alone.
pub fn register(app_id: &str, app_name: &str, data_dir: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return win::register_under(win::ROOT, app_id, app_name, data_dir);
    #[allow(unreachable_code)]
    {
        let _ = (app_id, app_name, data_dir);
        Ok(())
    }
}

/// Removes everything [`register`] added for `app_id`.
pub fn unregister(app_id: &str) -> io::Result<()> {
    #[cfg(windows)]
    return win::unregister_under(win::ROOT, app_id);
    #[allow(unreachable_code)]
    {
        let _ = app_id;
        Ok(())
    }
}

/// The events of one app: every `<app>.*` id, from the app id's last part.
pub fn app_events(app_id: &str) -> Vec<&'static super::EventDef> {
    let prefix = format!("{}.", app_id.rsplit('.').next().unwrap_or(app_id));
    let mut v: Vec<_> = super::events().values().filter(|e| e.id.starts_with(&prefix)).collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

#[cfg(windows)]
#[doc(hidden)]
pub mod win {
    use super::app_events;
    use crate::sound::clip;
    use std::io;
    use std::path::Path;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE,
        REG_SZ, RRF_RT_REG_SZ,
    };

    pub const ROOT: &str = "AppEvents";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn check(code: u32) -> io::Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    fn set_default(path: &str, value: &str) -> io::Result<()> {
        let mut key: HKEY = std::ptr::null_mut();
        let p = wide(path);
        check(unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                p.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        })?;
        let v = wide(value);
        let r = check(unsafe { RegSetValueExW(key, std::ptr::null(), 0, REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) });
        unsafe { RegCloseKey(key) };
        r
    }

    fn exists(path: &str) -> bool {
        let p = wide(path);
        let mut size = 0u32;
        unsafe { RegGetValueW(HKEY_CURRENT_USER, p.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) == 0 }
    }

    pub fn register_under(root: &str, app_id: &str, app_name: &str, data_dir: &Path) -> io::Result<()> {
        let dir = data_dir.join("sounds");
        std::fs::create_dir_all(&dir)?;
        let app_key = format!(r"{root}\Schemes\Apps\{app_id}");
        set_default(&app_key, app_name)?;
        for e in app_events(app_id) {
            let Some(c) = clip(&e.clip) else { continue };
            let file = dir.join(format!("{}.wav", c.name));
            if !file.is_file() {
                crate::paths::write_atomic(&file, c.wav, false)?;
            }
            let file = file.to_string_lossy();
            set_default(&format!(r"{root}\EventLabels\{}", e.id), &e.label)?;
            set_default(&format!(r"{app_key}\{}\.Default", e.id), &file)?;
            let current = format!(r"{app_key}\{}\.Current", e.id);
            if !exists(&current) {
                set_default(&current, &file)?;
            }
        }
        Ok(())
    }

    pub fn unregister_under(root: &str, app_id: &str) -> io::Result<()> {
        let del = |path: &str| {
            let p = wide(path);
            let code = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, p.as_ptr()) };
            if code == 0 || code == 2 {
                Ok(())
            } else {
                check(code)
            }
        };
        del(&format!(r"{root}\Schemes\Apps\{app_id}"))?;
        for e in app_events(app_id) {
            del(&format!(r"{root}\EventLabels\{}", e.id))?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const TEST_ROOT: &str = r"Software\ArcadeTest\AppEvents";

        fn read(path: &str) -> Option<String> {
            crate::sound::os::windows_default_value(path)
        }

        #[test]
        fn register_creates_events_and_keeps_user_choice() {
            let dir = std::env::temp_dir().join(format!("arcade-sound-reg-{}", std::process::id()));
            register_under(TEST_ROOT, "arcade.wheel", "Arcade Wheel", &dir).unwrap();
            let cur = format!(r"{TEST_ROOT}\Schemes\Apps\arcade.wheel\wheel.select\.Current");
            assert!(read(&cur).unwrap().ends_with("select.wav"));
            assert_eq!(read(&format!(r"{TEST_ROOT}\EventLabels\wheel.select")).unwrap(), "Action picked on release");
            set_default(&cur, "").unwrap();
            register_under(TEST_ROOT, "arcade.wheel", "Arcade Wheel", &dir).unwrap();
            assert_eq!(read(&cur).unwrap(), "");
            unregister_under(TEST_ROOT, "arcade.wheel").unwrap();
            assert_eq!(read(&cur), None);
            std::fs::remove_dir_all(dir).ok();
        }
    }
}
