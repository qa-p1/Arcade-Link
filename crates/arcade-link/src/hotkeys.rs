//! Picking and checking global shortcuts (Link 1.4, SPEC §8.5 "Recording and conflicts").
//!
//! - [`record`] (Windows): a short-lived low-level keyboard hook that sees the next chord before the
//!   system and other apps' hotkeys do, so Win combinations, Print Screen and keys another program
//!   already holds can be picked. It swallows what it records, only while this process is in front,
//!   and ends on the first chord, on Escape, or when dropped.
//! - [`probe`]: whether the OS would give this process the chord right now (Windows `RegisterHotKey`).
//! - [`system_action`]: what the OS itself does with a chord, from the catalog's system sheets.
//! - [`check`]: the one conflict a recorder shows, best first: another Arcade app, then a known
//!   system shortcut, then a chord some other program holds.
//! - [`release_from_peer`]: "Take it" for an Arcade conflict, through the peer's `app.shortcuts.set`
//!   with an empty accelerator.

use std::sync::OnceLock;
use std::time::Duration;

use crate::accelerator::{self, Platform};
use crate::registry::Registry;
use crate::shortcuts::Sheet;
use crate::{Locations, PeerInfo};

/// This build's platform.
pub fn platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::Macos
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

/// Who already has a chord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictKind {
    /// Another Arcade app publishes it in its manifest.
    Arcade { app_id: String, app_name: String, shortcut_id: String },
    /// The OS uses it (system sheet). `held`: the OS also refuses to hand it out.
    System { action: String, held: bool },
    /// Some other program holds it right now (the OS refused it; Windows can't say which program).
    Held,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub kind: ConflictKind,
    /// One sentence for under the recorder.
    pub message: String,
}

impl Conflict {
    /// A conflict the app was given as plain text (an app's own desktop check, e.g. Hyprland binds).
    pub fn other(message: impl Into<String>) -> Self {
        Self { kind: ConflictKind::System { action: String::new(), held: false }, message: message.into() }
    }

    /// Whether this app can still get the chord: from a peer (it gives it up), or over a system
    /// shortcut the OS doesn't hold. A chord the OS refuses can't be overwritten.
    pub fn can_overwrite(&self) -> bool {
        match &self.kind {
            ConflictKind::Arcade { .. } => true,
            ConflictKind::System { held, .. } => !held,
            ConflictKind::Held => false,
        }
    }

    /// The overwrite button's label.
    pub fn overwrite_label(&self) -> String {
        match &self.kind {
            ConflictKind::Arcade { app_name, .. } => format!("Take it from {}", short_name(app_name)),
            _ => "Use anyway".into(),
        }
    }
}

impl From<String> for Conflict {
    fn from(message: String) -> Self {
        Self::other(message)
    }
}

fn short_name(name: &str) -> &str {
    name.strip_prefix("Arcade ").unwrap_or(name)
}

fn os_name() -> &'static str {
    match platform() {
        Platform::Windows => "Windows",
        Platform::Macos => "macOS",
        Platform::Linux => "Your desktop",
    }
}

/// What the OS does with `accelerator`, from the bundled system sheet (catalog `shortcuts/`).
pub fn system_action(accelerator: &str) -> Option<String> {
    system_action_on(accelerator, platform())
}

pub fn system_action_on(accelerator: &str, os: Platform) -> Option<String> {
    static WINDOWS: OnceLock<Option<Sheet>> = OnceLock::new();
    static MACOS: OnceLock<Option<Sheet>> = OnceLock::new();
    let sheet = match os {
        Platform::Windows => WINDOWS.get_or_init(|| Sheet::from_json(include_str!("../data/windows-system.json")).ok()),
        Platform::Macos => MACOS.get_or_init(|| Sheet::from_json(include_str!("../data/macos-system.json")).ok()),
        Platform::Linux => return None,
    };
    let sheet = sheet.as_ref()?;
    for group in &sheet.groups {
        for shortcut in &group.shortcuts {
            for key in shortcut.effective(os).ok()? {
                if accelerator::conflicts(key, accelerator).unwrap_or(false) {
                    return Some(shortcut.title.clone());
                }
            }
        }
    }
    None
}

/// Whether the OS would give this process `accelerator` now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Free,
    /// Another program (or the OS) holds it.
    Held,
    /// This platform can't tell (macOS, Linux) or the chord can't be a native hotkey.
    Unknown,
}

/// Asks the OS. On Windows this briefly registers the chord on the calling thread; a chord this
/// process already holds reads as [`Probe::Held`], so [`check`] skips the app's own bindings.
pub fn probe(accelerator: &str) -> Probe {
    #[cfg(windows)]
    {
        win::probe(accelerator)
    }
    #[cfg(not(windows))]
    {
        let _ = accelerator;
        Probe::Unknown
    }
}

fn same(a: &str, b: &str) -> bool {
    accelerator::conflicts(a, b).unwrap_or_else(|_| a.eq_ignore_ascii_case(b))
}

/// The conflict to show for `accelerator`, or `None` when it's free. `own` lists the chords this
/// process holds now (they are never conflicts with itself). `registry` is Link's view of the other
/// apps (`None` when Link is off).
pub fn check(registry: Option<&Registry>, me: &str, accelerator: &str, own: &[&str]) -> Option<Conflict> {
    if accelerator.trim().is_empty() {
        return None;
    }
    let os = platform();
    let shown = accelerator::display(accelerator, os).unwrap_or_else(|_| accelerator.to_string());
    if let Some(registry) = registry {
        for peer in registry.peers(me) {
            if let Some(s) = peer.shortcuts.iter().find(|s| !s.accelerator.is_empty() && same(&s.accelerator, accelerator)) {
                return Some(Conflict {
                    kind: ConflictKind::Arcade { app_id: peer.id.clone(), app_name: peer.name.clone(), shortcut_id: s.id.clone() },
                    message: format!("{} already uses {shown}.", peer.name),
                });
            }
        }
    }
    let mine = own.iter().any(|o| same(o, accelerator));
    let held = !mine && probe(accelerator) == Probe::Held;
    if let Some(action) = system_action_on(accelerator, os) {
        let message = if held {
            format!("{} uses {shown} for “{action}” and doesn't let other apps take it.", os_name())
        } else {
            format!("{} uses {shown} for “{action}”. Using it here replaces that everywhere.", os_name())
        };
        return Some(Conflict { kind: ConflictKind::System { action, held }, message });
    }
    if held {
        return Some(Conflict {
            kind: ConflictKind::Held,
            message: format!("Another program already uses {shown}. Change it there, or choose another shortcut."),
        });
    }
    None
}

/// "Take it": asks a running peer to clear its binding (`app.shortcuts.set` with an empty
/// accelerator, Link 1.4). `false` when the peer isn't running or answers with an error; the caller
/// then tells the user to change it in that app. Any other answer is a release: `applied` and `via`
/// say how a binding goes live, and a clear binds nothing, so a peer that binds by hand on this
/// desktop (`manual`, as on Wayland without Hyprland) has still let go.
pub fn release_from_peer(locations: &Locations, me: &PeerInfo, app_id: &str, shortcut_id: &str) -> bool {
    let Ok(mut client) = crate::Client::connect_with(locations, app_id, me, Duration::from_millis(800)) else { return false };
    client.shortcuts_set(shortcut_id, "").is_ok()
}

/// Brings this process's main visible window to the front and gives it the keyboard, after a global shortcut opened
/// it (Windows only lets the foreground process hand focus over, so a window shown on a shortcut would otherwise open
/// behind the active app and look like the shortcut did nothing). Call it from the window's thread once it is shown.
/// A no-op elsewhere; returns whether a window was raised.
pub fn bring_to_front() -> bool {
    #[cfg(windows)]
    {
        win::bring_to_front()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// One step of a recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordEvent {
    /// Modifiers held so far, canonical (`Ctrl+Alt`), for a live preview.
    Held(String),
    /// A complete canonical chord.
    Chord(String),
    /// The chord can't be a shortcut; say why and keep recording.
    Invalid(String),
    /// Escape, or the app lost the foreground.
    Cancel,
    /// Backspace or Delete alone: clear the binding.
    Clear,
}

/// Why a chord can't be a global shortcut, if it can't: plain typing keys need a modifier other than
/// Shift (Shift+A would type a capital A nowhere else).
pub fn unusable(accelerator: &str) -> Option<&'static str> {
    let canonical = accelerator::normalize(accelerator).ok()?;
    if canonical.contains(' ') {
        return Some("Global shortcuts can't be key sequences. Choose one combination.");
    }
    let parts: Vec<&str> = canonical.split('+').collect();
    let (key, mods) = parts.split_last()?;
    if ["Ctrl", "Alt", "Shift", "Super"].contains(key) {
        return Some("Add a key to the modifiers.");
    }
    let standalone = (key.starts_with('F') && key[1..].parse::<u8>().is_ok())
        || [
            "Print",
            "Pause",
            "ScrollLock",
            "Insert",
            "Menu",
            "VolumeUp",
            "VolumeDown",
            "VolumeMute",
            "MicMute",
            "MediaPlayPause",
            "MediaNext",
            "MediaPrevious",
            "MediaStop",
        ]
        .contains(key)
        || key.starts_with("Code");
    let strong = mods.iter().any(|m| *m != "Shift");
    if !standalone && !strong {
        return Some(if cfg!(target_os = "macos") {
            "Include Control, Option or Command, or use a function key."
        } else if cfg!(windows) {
            "Include Ctrl, Alt or Win, or use a function key."
        } else {
            "Include Ctrl, Alt or Super, or use a function key."
        });
    }
    if key.starts_with("Mouse") || key.starts_with("Wheel") {
        return Some("Mouse buttons can't be global shortcuts here. Choose a key.");
    }
    None
}

/// A live recording; drop it to stop.
pub struct Recording {
    rx: std::sync::mpsc::Receiver<RecordEvent>,
    #[cfg(windows)]
    thread: u32,
    #[cfg(windows)]
    raw_keyboard: win::RawKeyboard,
}

impl Recording {
    /// The next event, if any (never blocks).
    pub fn try_next(&self) -> Option<RecordEvent> {
        self.rx.try_recv().ok()
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            win::stop(self.thread);
            self.raw_keyboard.restore();
        }
    }
}

/// Starts recording the next chord system-wide (Windows). `None` where the platform's UI toolkit
/// events are used instead (macOS, Linux), or when another recording is running.
pub fn record() -> Option<Recording> {
    #[cfg(windows)]
    {
        win::record()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::Mutex;

    use super::{Probe, RecordEvent, Recording};

    #[repr(C)]
    struct KbdLlHookStruct {
        vk_code: u32,
        scan_code: u32,
        flags: u32,
        time: u32,
        extra: usize,
    }

    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: [i32; 2],
        private: u32,
    }

    type HookProc = unsafe extern "system" fn(i32, usize, isize) -> isize;

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowsHookExW(id: i32, proc_: HookProc, module: *mut c_void, thread: u32) -> *mut c_void;
        fn UnhookWindowsHookEx(hook: *mut c_void) -> i32;
        fn CallNextHookEx(hook: *mut c_void, code: i32, wparam: usize, lparam: isize) -> isize;
        fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
        fn PostThreadMessageW(thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn RegisterHotKey(hwnd: *mut c_void, id: i32, modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn GetCurrentProcessId() -> u32;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(proc_: unsafe extern "system" fn(*mut c_void, isize) -> i32, lparam: isize) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut [i32; 4]) -> i32;
        fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn BringWindowToTop(hwnd: *mut c_void) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn AttachThreadInput(attach: u32, to: u32, on: i32) -> i32;
        fn SendInput(count: u32, inputs: *const MouseInput, size: i32) -> u32;
        fn GetRegisteredRawInputDevices(devices: *mut RawInputDevice, count: *mut u32, size: u32) -> u32;
        fn RegisterRawInputDevices(devices: *const RawInputDevice, count: u32, size: u32) -> i32;
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RawInputDevice {
        usage_page: u16,
        usage: u16,
        flags: u32,
        target: *mut c_void,
    }

    const RIDEV_REMOVE: u32 = 0x1;

    /// This process's raw keyboard registrations, set aside while recording.
    ///
    /// Windows skips a process's own low-level keyboard hook while one of its windows is in front
    /// and the process takes raw keyboard input, which winit (eframe, Tauri) always does. So the
    /// recorder would hear nothing from its own window. The registrations come back when the
    /// recording ends; the toolkit's ordinary key messages are unaffected.
    pub struct RawKeyboard(Vec<RawInputDevice>);

    // SAFETY: the window handles are only passed back to RegisterRawInputDevices.
    unsafe impl Send for RawKeyboard {}

    impl RawKeyboard {
        pub fn suspend() -> Self {
            let size = std::mem::size_of::<RawInputDevice>() as u32;
            let mut count = 0u32;
            // SAFETY: the first call only reports the count; the second fills a buffer that size.
            let all = unsafe {
                GetRegisteredRawInputDevices(std::ptr::null_mut(), &mut count, size);
                if count == 0 {
                    return Self(Vec::new());
                }
                let mut all = vec![RawInputDevice { usage_page: 0, usage: 0, flags: 0, target: std::ptr::null_mut() }; count as usize];
                let got = GetRegisteredRawInputDevices(all.as_mut_ptr(), &mut count, size);
                if got == u32::MAX {
                    return Self(Vec::new());
                }
                all.truncate(got as usize);
                all
            };
            let keyboards: Vec<RawInputDevice> = all.into_iter().filter(|d| d.usage_page == 1 && (d.usage == 6 || d.usage == 7)).collect();
            let removals: Vec<RawInputDevice> = keyboards.iter().map(|d| RawInputDevice { flags: RIDEV_REMOVE, target: std::ptr::null_mut(), ..*d }).collect();
            // SAFETY: well-formed RAWINPUTDEVICE array.
            if !removals.is_empty() && unsafe { RegisterRawInputDevices(removals.as_ptr(), removals.len() as u32, size) } == 0 {
                return Self(Vec::new());
            }
            Self(keyboards)
        }

        pub fn restore(&mut self) {
            if self.0.is_empty() {
                return;
            }
            let size = std::mem::size_of::<RawInputDevice>() as u32;
            // SAFETY: the registrations read back in `suspend`.
            unsafe {
                RegisterRawInputDevices(self.0.as_ptr(), self.0.len() as u32, size);
            }
            self.0.clear();
        }
    }

    /// INPUT holding a MOUSEINPUT: the union is pointer-aligned, so 64-bit Windows pads after `type`.
    #[repr(C)]
    struct MouseInput {
        kind: u32,
        #[cfg(target_pointer_width = "64")]
        _pad: u32,
        dx: i32,
        dy: i32,
        data: u32,
        flags: u32,
        time: u32,
        extra: usize,
    }

    fn focus(hwnd: *mut c_void) -> bool {
        // SAFETY: Win32 window calls on our own window; the input attachment is undone at once.
        unsafe {
            let fg = GetForegroundWindow();
            if fg == hwnd {
                return true;
            }
            let current = GetCurrentThreadId();
            let fg_thread = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
            let attached = fg_thread != 0 && fg_thread != current && AttachThreadInput(fg_thread, current, 1) != 0;
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            if attached {
                AttachThreadInput(fg_thread, current, 0);
            }
            GetForegroundWindow() == hwnd
        }
    }

    unsafe extern "system" fn find_main(hwnd: *mut c_void, lparam: isize) -> i32 {
        // SAFETY: lparam is the &mut Option<HWND> passed below.
        let found = unsafe { &mut *(lparam as *mut Option<usize>) };
        // SAFETY: plain window queries.
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let mut r = [0i32; 4];
            GetWindowRect(hwnd, &mut r);
            // Skip the 1–18 px helper windows tray icons and toolkits keep.
            if pid == GetCurrentProcessId() && IsWindowVisible(hwnd) != 0 && r[2] - r[0] > 64 && r[3] - r[1] > 64 {
                *found = Some(hwnd as usize);
                return 0;
            }
        }
        1
    }

    pub fn bring_to_front() -> bool {
        let mut found: Option<usize> = None;
        // SAFETY: EnumWindows calls find_main synchronously with our pointer.
        unsafe {
            EnumWindows(find_main, &mut found as *mut Option<usize> as isize);
        }
        let Some(hwnd) = found else { return false };
        let hwnd = hwnd as *mut c_void;
        const HWND_TOPMOST: isize = -1;
        const HWND_NOTOPMOST: isize = -2;
        const FLAGS: u32 = 0x0002 | 0x0001 | 0x0040; // NOMOVE | NOSIZE | SHOWWINDOW
                                                     // SAFETY: Win32 window calls on our own window.
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, 9); // SW_RESTORE
            }
            SetWindowPos(hwnd, HWND_TOPMOST as *mut c_void, 0, 0, 0, 0, FLAGS);
            SetWindowPos(hwnd, HWND_NOTOPMOST as *mut c_void, 0, 0, 0, 0, FLAGS);
        }
        if focus(hwnd) {
            return true;
        }
        // A locked foreground (ForegroundLockTimeout) refuses a process that didn't just get input. One empty mouse
        // event (no movement, no button) is input of ours, and the second try is allowed. Nothing else sees it.
        let nudge = MouseInput {
            kind: 0,
            #[cfg(target_pointer_width = "64")]
            _pad: 0,
            dx: 0,
            dy: 0,
            data: 0,
            flags: 0,
            time: 0,
            extra: 0,
        };
        // SAFETY: one well-formed INPUT record.
        unsafe {
            SendInput(1, &nudge, std::mem::size_of::<MouseInput>() as i32);
        }
        focus(hwnd)
    }

    const WH_KEYBOARD_LL: i32 = 13;
    const WM_KEYDOWN: usize = 0x100;
    const WM_SYSKEYDOWN: usize = 0x104;
    const WM_QUIT: u32 = 0x12;
    const LLKHF_EXTENDED: u32 = 0x01;
    const MOD_ALT: u32 = 1;
    const MOD_CONTROL: u32 = 2;
    const MOD_SHIFT: u32 = 4;
    const MOD_WIN: u32 = 8;
    const MOD_NOREPEAT: u32 = 0x4000;

    const CTRL: u8 = 1;
    const ALT: u8 = 2;
    const SHIFT: u8 = 4;
    const SUPER: u8 = 8;

    struct State {
        tx: Sender<RecordEvent>,
        hook: usize,
        thread: u32,
        mods: u8,
        /// A chord was sent: keep swallowing until every modifier is up, then stop.
        done: bool,
    }

    static STATE: Mutex<Option<State>> = Mutex::new(None);

    fn modifier_bit(vk: u32) -> Option<u8> {
        match vk {
            0x11 | 0xA2 | 0xA3 => Some(CTRL),
            0x12 | 0xA4 | 0xA5 => Some(ALT),
            0x10 | 0xA0 | 0xA1 => Some(SHIFT),
            0x5B | 0x5C => Some(SUPER),
            _ => None,
        }
    }

    fn mods_text(mods: u8) -> String {
        let mut parts = Vec::new();
        for (bit, name) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (SUPER, "Super")] {
            if mods & bit != 0 {
                parts.push(name);
            }
        }
        parts.join("+")
    }

    /// The canonical key for a virtual-key code (US positions for punctuation).
    pub fn key_name(vk: u32, extended: bool) -> Option<String> {
        let s = match vk {
            0x41..=0x5A | 0x30..=0x39 => return Some(char::from_u32(vk)?.to_string()),
            0x70..=0x87 => return Some(format!("F{}", vk - 0x6F)),
            0x60..=0x69 => return Some(format!("Numpad{}", vk - 0x60)),
            0x0D if extended => "NumpadEnter",
            0x0D => "Enter",
            0x20 => "Space",
            0x09 => "Tab",
            0x1B => "Escape",
            0x08 => "Backspace",
            0x2E => "Delete",
            0x2D => "Insert",
            0x24 => "Home",
            0x23 => "End",
            0x21 => "PageUp",
            0x22 => "PageDown",
            0x26 => "Up",
            0x28 => "Down",
            0x25 => "Left",
            0x27 => "Right",
            0xBD => "Minus",
            0xBB => "Equal",
            0xDB => "BracketLeft",
            0xDD => "BracketRight",
            0xDC | 0xE2 => "Backslash",
            0xBA => "Semicolon",
            0xDE => "Quote",
            0xC0 => "Backquote",
            0xBC => "Comma",
            0xBE => "Period",
            0xBF => "Slash",
            0x2C => "Print",
            0x13 => "Pause",
            0x91 => "ScrollLock",
            0x14 => "CapsLock",
            0x90 => "NumLock",
            0x5D => "Menu",
            0x6B => "NumpadAdd",
            0x6D => "NumpadSubtract",
            0x6A => "NumpadMultiply",
            0x6F => "NumpadDivide",
            0x6E => "NumpadDecimal",
            0xAF => "VolumeUp",
            0xAE => "VolumeDown",
            0xAD => "VolumeMute",
            0xB3 => "MediaPlayPause",
            0xB0 => "MediaNext",
            0xB1 => "MediaPrevious",
            0xB2 => "MediaStop",
            0 | 0xFF => return None,
            other => return Some(format!("Code{other}")),
        };
        Some(s.to_string())
    }

    /// The virtual-key code for a canonical key.
    pub fn vk_of(key: &str) -> Option<u32> {
        if key.len() == 1 {
            let c = key.as_bytes()[0];
            if c.is_ascii_uppercase() || c.is_ascii_digit() {
                return Some(u32::from(c));
            }
        }
        if let Some(n) = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
            return Some(0x6F + n);
        }
        if let Some(n) = key.strip_prefix("Numpad").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n <= 9) {
            return Some(0x60 + n);
        }
        if let Some(n) = key.strip_prefix("Code").and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..0xFF).contains(n)) {
            return Some(n);
        }
        (0u32..0xFF).find(|vk| key_name(*vk, key == "NumpadEnter").as_deref() == Some(key) && !(0x41..=0x5A).contains(vk) && !(0x30..=0x39).contains(vk))
    }

    /// `(MOD_*, vk)` for a single canonical chord.
    pub fn native(accelerator: &str) -> Option<(u32, u32)> {
        let canonical = crate::accelerator::normalize(accelerator).ok()?;
        if canonical.contains(' ') {
            return None;
        }
        let parts: Vec<&str> = canonical.split('+').collect();
        let (key, mods) = parts.split_last()?;
        let mut m = 0;
        for name in mods {
            m |= match *name {
                "Ctrl" => MOD_CONTROL,
                "Alt" => MOD_ALT,
                "Shift" => MOD_SHIFT,
                "Super" => MOD_WIN,
                _ => return None,
            };
        }
        Some((m, vk_of(key)?))
    }

    pub fn probe(accelerator: &str) -> Probe {
        let Some((mods, vk)) = native(accelerator) else { return Probe::Unknown };
        const ID: i32 = 0xA7C0;
        // SAFETY: thread-bound registration with no window, undone at once.
        unsafe {
            if RegisterHotKey(std::ptr::null_mut(), ID, mods | MOD_NOREPEAT, vk) != 0 {
                UnregisterHotKey(std::ptr::null_mut(), ID);
                Probe::Free
            } else {
                Probe::Held
            }
        }
    }

    fn foreground_is_ours() -> bool {
        // SAFETY: plain queries.
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut pid = 0u32;
            !hwnd.is_null() && GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == GetCurrentProcessId()
        }
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: usize, lparam: isize) -> isize {
        if code >= 0 && lparam != 0 {
            // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT.
            let info = unsafe { &*(lparam as *const KbdLlHookStruct) };
            if let Some(swallow) = handle(info.vk_code, info.flags & LLKHF_EXTENDED != 0, wparam == WM_KEYDOWN || wparam == WM_SYSKEYDOWN) {
                if swallow {
                    return 1;
                }
            }
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    /// `Some(true)`: swallow the key. `None`/`Some(false)`: pass it on.
    fn handle(vk: u32, extended: bool, down: bool) -> Option<bool> {
        let mut guard = STATE.lock().ok()?;
        let st = guard.as_mut()?;
        if !st.done && !foreground_is_ours() {
            // The user switched away (Alt+Tab, a click elsewhere): never eat another app's keys.
            let _ = st.tx.send(RecordEvent::Cancel);
            st.done = true;
            post_quit(st.thread);
            return Some(false);
        }
        if let Some(bit) = modifier_bit(vk) {
            if down {
                st.mods |= bit;
            } else {
                st.mods &= !bit;
            }
            if st.done {
                if st.mods == 0 {
                    post_quit(st.thread);
                }
            } else {
                let _ = st.tx.send(RecordEvent::Held(mods_text(st.mods)));
            }
            return Some(true);
        }
        if st.done {
            return Some(!down || st.mods != 0);
        }
        if !down {
            return Some(true);
        }
        let event = match vk {
            0x1B if st.mods == 0 => RecordEvent::Cancel,
            0x08 | 0x2E if st.mods == 0 => RecordEvent::Clear,
            _ => match key_name(vk, extended) {
                Some(key) => {
                    let mods = mods_text(st.mods);
                    let chord = if mods.is_empty() { key } else { format!("{mods}+{key}") };
                    match crate::accelerator::normalize(&chord) {
                        Ok(chord) => match super::unusable(&chord) {
                            Some(why) => RecordEvent::Invalid(why.into()),
                            None => RecordEvent::Chord(chord),
                        },
                        Err(_) => RecordEvent::Invalid("That key can't be a shortcut. Choose another.".into()),
                    }
                }
                None => RecordEvent::Invalid("That key can't be a shortcut. Choose another.".into()),
            },
        };
        let finished = !matches!(event, RecordEvent::Invalid(_));
        let _ = st.tx.send(event);
        if finished {
            st.done = true;
            if st.mods == 0 {
                post_quit(st.thread);
            }
        }
        Some(true)
    }

    fn post_quit(thread: u32) {
        // SAFETY: posting to our own hook thread.
        unsafe {
            PostThreadMessageW(thread, WM_QUIT, 0, 0);
        }
    }

    pub fn record() -> Option<Recording> {
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel::<Option<u32>>();
        if STATE.lock().ok()?.is_some() {
            return None;
        }
        std::thread::Builder::new()
            .name("arcade-shortcut-recorder".into())
            .spawn(move || {
                // SAFETY: the hook lives on this thread, which pumps messages until WM_QUIT.
                unsafe {
                    let thread = GetCurrentThreadId();
                    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, hook_proc, GetModuleHandleW(std::ptr::null()), 0);
                    if hook.is_null() {
                        let _ = ready_tx.send(None);
                        return;
                    }
                    if let Ok(mut g) = STATE.lock() {
                        *g = Some(State { tx, hook: hook as usize, thread, mods: 0, done: false });
                    }
                    let _ = ready_tx.send(Some(thread));
                    let mut msg = std::mem::zeroed::<Msg>();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
                    let state = STATE.lock().ok().and_then(|mut g| g.take());
                    UnhookWindowsHookEx(state.map_or(hook, |s| s.hook as *mut c_void));
                }
            })
            .ok()?;
        let thread = ready_rx.recv().ok()??;
        Some(Recording { rx, thread, raw_keyboard: RawKeyboard::suspend() })
    }

    pub fn stop(thread: u32) {
        post_quit(thread);
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn input_record_matches_windows() {
            assert_eq!(std::mem::size_of::<super::MouseInput>(), if cfg!(target_pointer_width = "64") { 40 } else { 28 });
            assert_eq!(std::mem::size_of::<super::RawInputDevice>(), if cfg!(target_pointer_width = "64") { 16 } else { 12 });
        }

        #[test]
        fn names_round_trip() {
            for key in ["A", "Z", "0", "9", "F1", "F24", "Space", "Slash", "BracketLeft", "Print", "Pause", "Numpad3", "NumpadAdd", "Menu", "Code200"] {
                let vk = super::vk_of(key).unwrap_or_else(|| panic!("{key}"));
                assert_eq!(super::key_name(vk, false).as_deref(), Some(key));
            }
            assert_eq!(super::native("Ctrl+Alt+Shift+L"), Some((2 | 1 | 4, 0x4C)));
            assert_eq!(super::native("Super+Slash"), Some((8, 0xBF)));
            assert_eq!(super::native("Ctrl+K Ctrl+S"), None);
        }
    }
}

#[cfg(windows)]
pub use win::{key_name as windows_key_name, native as windows_native, vk_of as windows_vk};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_sheets_load_and_match() {
        assert_eq!(system_action_on("Super+E", Platform::Windows).as_deref(), Some("Open File Explorer"));
        assert!(system_action_on("Ctrl+Alt+Shift+L", Platform::Windows).is_none());
        assert!(system_action_on("Super+Space", Platform::Macos).is_some());
        assert!(system_action_on("Super+E", Platform::Linux).is_none());
    }

    #[test]
    fn unusable_chords() {
        assert!(unusable("Shift+A").is_some());
        assert!(unusable("A").is_some());
        assert!(unusable("Ctrl").is_some());
        assert!(unusable("Ctrl+K Ctrl+S").is_some());
        assert!(unusable("F8").is_none());
        assert!(unusable("Shift+F8").is_none());
        assert!(unusable("Print").is_none());
        assert!(unusable("Super+Slash").is_none());
        assert!(unusable("Ctrl+Alt+BracketLeft").is_none());
    }

    #[test]
    fn overwrite_rules() {
        let peer = Conflict {
            kind: ConflictKind::Arcade { app_id: "arcade.find".into(), app_name: "Arcade Find".into(), shortcut_id: "main".into() },
            message: String::new(),
        };
        assert!(peer.can_overwrite());
        assert_eq!(peer.overwrite_label(), "Take it from Find");
        assert!(!Conflict { kind: ConflictKind::Held, message: String::new() }.can_overwrite());
        assert!(!Conflict { kind: ConflictKind::System { action: "Lock".into(), held: true }, message: String::new() }.can_overwrite());
        assert!(Conflict { kind: ConflictKind::System { action: "Copy".into(), held: false }, message: String::new() }.can_overwrite());
    }
}
