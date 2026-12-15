//! Where clips go. Each system output plays through the OS mixer, so the
//! OS volume and mute apply on top of the gain the gate chose. Nothing here
//! links an audio library at build time.
//!
//! - Linux: libcanberra (`media.role=event`), else libpulse-simple (PipeWire
//!   serves it too), loaded at run time; with neither, silence.
//! - Windows: `PlaySound` from memory, or the file the user set for the
//!   event in the Sound panel. One clip at a time per app.
//! - macOS: System Sound Services, from a gain-scaled copy in the cache.

use super::clips::Clip;

/// Plays clips. Called on the sound worker thread only; may block briefly.
pub trait Output: Send {
    /// Plays `clip` at `gain` (0..=1).
    fn play(&mut self, clip: &Clip, gain: f32);

    /// Plays the clip for `event`. Windows uses this to honour the Sound panel.
    fn play_event(&mut self, app_id: &str, event: &str, clip: &Clip, gain: f32) {
        let _ = (app_id, event);
        self.play(clip, gain);
    }

    /// The worker is going idle: release any device or server connection.
    fn idle(&mut self) {}
}

/// Plays nothing.
pub struct Silent;

impl Output for Silent {
    fn play(&mut self, _: &Clip, _: f32) {}
}

/// The best output this system offers.
pub fn system_output(app_id: &str) -> Box<dyn Output> {
    #[cfg(target_os = "linux")]
    {
        linux::choose(app_id, linux::Canberra::load, linux::Pulse::load).0
    }
    #[cfg(windows)]
    {
        let _ = app_id; // the Sound panel lookup takes it per event
        Box::new(windows::PlaySound::default())
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::SystemSounds::new(app_id))
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = app_id;
        Box::new(Silent)
    }
}

/// The name of the output [`system_output`] picks here: `canberra`, `pulse`, `playsound`,
/// `system-sounds` or `silent`.
pub fn system_backend(app_id: &str) -> &'static str {
    #[cfg(target_os = "linux")]
    {
        linux::choose(app_id, linux::Canberra::load, linux::Pulse::load).1
    }
    #[cfg(windows)]
    {
        let _ = app_id;
        "playsound"
    }
    #[cfg(target_os = "macos")]
    {
        let _ = app_id;
        "system-sounds"
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = app_id;
        "silent"
    }
}

/// Gain to decibels, for outputs that take a volume in dB.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn db(gain: f32) -> f32 {
    20.0 * gain.clamp(0.001, 1.0).log10()
}

/// Writes `bytes` to `<cache>/sounds/<file>` once and returns the path.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn cached(app_id: &str, file: &str, bytes: impl FnOnce() -> Vec<u8>) -> Option<std::path::PathBuf> {
    let path = crate::paths::app_dirs(app_id).cache.join("sounds").join(file);
    if !path.is_file() {
        crate::paths::write_atomic(&path, &bytes(), false).ok()?;
    }
    Some(path)
}

#[cfg(target_os = "linux")]
pub(crate) mod linux {
    use super::{cached, db, Output, Silent};
    use crate::sound::clips::{Clip, RATE};
    use libloading::Library;
    use std::ffi::{c_char, c_int, c_void, CString};

    type CtxCreate = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
    type CtxDestroy = unsafe extern "C" fn(*mut c_void) -> c_int;
    type CtxChangeProps = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
    type CtxPlayFull = unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *const c_void, *mut c_void) -> c_int;
    type PropCreate = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
    type PropDestroy = unsafe extern "C" fn(*mut c_void) -> c_int;
    type PropSets = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;

    /// libcanberra, the freedesktop event sound library.
    pub struct Canberra {
        _lib: Library,
        create: CtxCreate,
        destroy: CtxDestroy,
        change_props: CtxChangeProps,
        play_full: CtxPlayFull,
        prop_create: PropCreate,
        prop_destroy: PropDestroy,
        prop_sets: PropSets,
        ctx: *mut c_void,
        app_id: String,
    }

    // The context is only ever used from the one sound worker at a time (behind a Mutex).
    unsafe impl Send for Canberra {}

    impl Canberra {
        pub fn load(app_id: &str) -> Option<Canberra> {
            unsafe {
                let lib = Library::new("libcanberra.so.0").ok()?;
                Some(Canberra {
                    create: *lib.get(b"ca_context_create\0").ok()?,
                    destroy: *lib.get(b"ca_context_destroy\0").ok()?,
                    change_props: *lib.get(b"ca_context_change_props_full\0").ok()?,
                    play_full: *lib.get(b"ca_context_play_full\0").ok()?,
                    prop_create: *lib.get(b"ca_proplist_create\0").ok()?,
                    prop_destroy: *lib.get(b"ca_proplist_destroy\0").ok()?,
                    prop_sets: *lib.get(b"ca_proplist_sets\0").ok()?,
                    ctx: std::ptr::null_mut(),
                    app_id: app_id.to_string(),
                    _lib: lib,
                })
            }
        }

        fn props(&self, pairs: &[(&str, &str)]) -> Option<*mut c_void> {
            let mut p = std::ptr::null_mut();
            unsafe {
                if (self.prop_create)(&mut p) != 0 || p.is_null() {
                    return None;
                }
                for (k, v) in pairs {
                    let (k, v) = (CString::new(*k).ok()?, CString::new(*v).ok()?);
                    (self.prop_sets)(p, k.as_ptr(), v.as_ptr());
                }
            }
            Some(p)
        }

        fn context(&mut self) -> Option<*mut c_void> {
            if self.ctx.is_null() {
                let mut c = std::ptr::null_mut();
                if unsafe { (self.create)(&mut c) } != 0 || c.is_null() {
                    return None;
                }
                let name = self.app_id.clone();
                if let Some(p) = self.props(&[("application.name", &name), ("application.id", &name)]) {
                    unsafe {
                        (self.change_props)(c, p);
                        (self.prop_destroy)(p);
                    }
                }
                self.ctx = c;
            }
            Some(self.ctx)
        }
    }

    impl Output for Canberra {
        fn play(&mut self, clip: &Clip, gain: f32) {
            let Some(path) = cached(&self.app_id, &format!("{}.wav", clip.name), || clip.wav.to_vec()) else { return };
            let Some(ctx) = self.context() else { return };
            let path = path.to_string_lossy().into_owned();
            let volume = format!("{:.2}", db(gain));
            let Some(p) = self.props(&[("media.role", "event"), ("media.filename", &path), ("canberra.volume", &volume)]) else {
                return;
            };
            unsafe {
                (self.play_full)(ctx, 0, p, std::ptr::null(), std::ptr::null_mut());
                (self.prop_destroy)(p);
            }
        }

        fn idle(&mut self) {
            if !self.ctx.is_null() {
                unsafe { (self.destroy)(self.ctx) };
                self.ctx = std::ptr::null_mut();
            }
        }
    }

    impl Drop for Canberra {
        fn drop(&mut self) {
            self.idle();
        }
    }

    #[repr(C)]
    struct SampleSpec {
        format: c_int,
        rate: u32,
        channels: u8,
    }

    type SimpleNew = unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        c_int,
        *const c_char,
        *const c_char,
        *const SampleSpec,
        *const c_void,
        *const c_void,
        *mut c_int,
    ) -> *mut c_void;
    type SimpleWrite = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
    type SimpleDrain = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
    type SimpleFree = unsafe extern "C" fn(*mut c_void);

    /// libpulse-simple: one short-lived stream per clip (PulseAudio or PipeWire).
    pub struct Pulse {
        new: SimpleNew,
        write: SimpleWrite,
        drain: SimpleDrain,
        free: SimpleFree,
        app_id: CString,
        _lib: std::sync::Arc<Library>,
    }

    impl Pulse {
        pub fn load(app_id: &str) -> Option<Pulse> {
            unsafe {
                let lib = Library::new("libpulse-simple.so.0").ok()?;
                Some(Pulse {
                    new: *lib.get(b"pa_simple_new\0").ok()?,
                    write: *lib.get(b"pa_simple_write\0").ok()?,
                    drain: *lib.get(b"pa_simple_drain\0").ok()?,
                    free: *lib.get(b"pa_simple_free\0").ok()?,
                    app_id: CString::new(app_id).ok()?,
                    _lib: std::sync::Arc::new(lib),
                })
            }
        }
    }

    impl Output for Pulse {
        fn play(&mut self, clip: &Clip, gain: f32) {
            let pcm: Vec<u8> = clip.scaled(gain).split_off(44);
            let (new, write, drain, free) = (self.new, self.write, self.drain, self.free);
            let (name, lib) = (self.app_id.clone(), std::sync::Arc::clone(&self._lib));
            // One thread per clip so clips overlap; the burst rule caps them at four.
            std::thread::Builder::new()
                .name("arcade-sound-pa".into())
                .spawn(move || {
                    let _keep = lib;
                    let spec = SampleSpec { format: 3, rate: RATE, channels: 1 }; // PA_SAMPLE_S16LE
                    let mut err = 0;
                    unsafe {
                        let s = new(
                            std::ptr::null(),
                            name.as_ptr(),
                            1, // PA_STREAM_PLAYBACK
                            std::ptr::null(),
                            c"event".as_ptr(),
                            &spec,
                            std::ptr::null(),
                            std::ptr::null(),
                            &mut err,
                        );
                        if s.is_null() {
                            return;
                        }
                        if write(s, pcm.as_ptr().cast(), pcm.len(), &mut err) == 0 {
                            drain(s, &mut err);
                        }
                        free(s);
                    }
                })
                .ok();
        }
    }

    /// Picks canberra, then pulse, then silence. Returns the output and its name.
    pub fn choose(app_id: &str, canberra: impl FnOnce(&str) -> Option<Canberra>, pulse: impl FnOnce(&str) -> Option<Pulse>) -> (Box<dyn Output>, &'static str) {
        if let Some(c) = canberra(app_id) {
            return (Box::new(c), "canberra");
        }
        if let Some(p) = pulse(app_id) {
            return (Box::new(p), "pulse");
        }
        (Box::new(Silent), "silent")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn canberra_missing_falls_back() {
            assert_eq!(choose("arcade.find", |_| None, |_| None).1, "silent");
            if let Some(p) = Pulse::load("arcade.find") {
                assert_eq!(choose("arcade.find", |_| None, move |_| Some(p)).1, "pulse");
            }
            if Canberra::load("arcade.find").is_some() {
                assert_eq!(choose("arcade.find", Canberra::load, |_| None).1, "canberra");
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::Output;
    use crate::sound::clips::Clip;
    use crate::sound::os::windows_event_file;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT};

    /// `PlaySound`: no device handle of ours, nothing to keep open.
    #[derive(Default)]
    pub struct PlaySound {
        /// The playing clip; `SND_MEMORY | SND_ASYNC` reads it until the next call.
        current: Vec<u8>,
    }

    impl Output for PlaySound {
        fn play(&mut self, clip: &Clip, gain: f32) {
            let buf = clip.scaled(gain);
            unsafe { PlaySoundW(buf.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
            self.current = buf;
        }

        fn play_event(&mut self, app_id: &str, event: &str, clip: &Clip, gain: f32) {
            match windows_event_file(app_id, event) {
                Some(None) => {}
                Some(Some(path)) => {
                    let w: Vec<u16> = path.as_os_str().encode_wide_z();
                    unsafe { PlaySoundW(w.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_ASYNC | SND_NODEFAULT) };
                }
                None => self.play(clip, gain),
            }
        }

        fn idle(&mut self) {
            unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
            self.current = Vec::new();
        }
    }

    trait EncodeWideZ {
        fn encode_wide_z(&self) -> Vec<u16>;
    }

    impl EncodeWideZ for std::ffi::OsStr {
        fn encode_wide_z(&self) -> Vec<u16> {
            use std::os::windows::ffi::OsStrExt;
            self.encode_wide().chain(std::iter::once(0)).collect()
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{cached, Output};
    use crate::sound::clips::Clip;
    use std::collections::HashMap;
    use std::ffi::c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(a: *const c_void, buf: *const u8, len: isize, dir: u8) -> *const c_void;
        fn CFRelease(v: *const c_void);
    }
    #[link(name = "AudioToolbox", kind = "framework")]
    extern "C" {
        fn AudioServicesCreateSystemSoundID(url: *const c_void, out: *mut u32) -> i32;
        fn AudioServicesDisposeSystemSoundID(id: u32) -> i32;
        fn AudioServicesPlaySystemSound(id: u32);
    }

    /// System Sound Services, which follow the output volume and the
    /// "Play user interface sound effects" setting.
    pub struct SystemSounds {
        app_id: String,
        ids: HashMap<(&'static str, u8), u32>,
    }

    impl SystemSounds {
        pub fn new(app_id: &str) -> SystemSounds {
            SystemSounds { app_id: app_id.to_string(), ids: HashMap::new() }
        }
    }

    impl Output for SystemSounds {
        fn play(&mut self, clip: &Clip, gain: f32) {
            // Gain in 5 % steps, so at most 21 scaled copies of a clip ever exist.
            let step = (gain.clamp(0.0, 1.0) * 20.0).round() as u8;
            if step == 0 {
                return;
            }
            let key = (clip.name, step);
            if !self.ids.contains_key(&key) {
                let Some(path) = cached(&self.app_id, &format!("{}-{:03}.wav", clip.name, u32::from(step) * 5), || clip.scaled(f32::from(step) / 20.0)) else {
                    return;
                };
                let bytes = path.as_os_str().as_encoded_bytes();
                let mut id = 0;
                unsafe {
                    let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0);
                    if url.is_null() {
                        return;
                    }
                    let status = AudioServicesCreateSystemSoundID(url, &mut id);
                    CFRelease(url);
                    if status != 0 {
                        return;
                    }
                }
                self.ids.insert(key, id);
            }
            unsafe { AudioServicesPlaySystemSound(self.ids[&key]) };
        }

        fn idle(&mut self) {
            for (_, id) in self.ids.drain() {
                unsafe { AudioServicesDisposeSystemSoundID(id) };
            }
        }
    }
}
