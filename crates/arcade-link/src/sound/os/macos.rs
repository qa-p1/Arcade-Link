//! macOS "Play user interface sound effects", read from the global preferences.

use super::{gates_from_macos, OsGates};
use std::ffi::{c_char, c_void};

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFPreferencesAnyApplication: CFStringRef;
    fn CFStringCreateWithCString(alloc: *const c_void, s: *const c_char, encoding: u32) -> CFStringRef;
    fn CFPreferencesCopyAppValue(key: CFStringRef, app: CFStringRef) -> CFTypeRef;
    fn CFPreferencesAppSynchronize(app: CFStringRef) -> u8;
    fn CFGetTypeID(v: CFTypeRef) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(v: CFTypeRef) -> u8;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(v: CFTypeRef, kind: isize, out: *mut c_void) -> u8;
    fn CFRelease(v: CFTypeRef);
}

const UTF8: u32 = 0x0800_0100;
const SINT64: isize = 4;

fn uiaudio() -> Option<i64> {
    unsafe {
        let key = CFStringCreateWithCString(std::ptr::null(), c"com.apple.sound.uiaudio.enabled".as_ptr(), UTF8);
        if key.is_null() {
            return None;
        }
        CFPreferencesAppSynchronize(kCFPreferencesAnyApplication);
        let v = CFPreferencesCopyAppValue(key, kCFPreferencesAnyApplication);
        CFRelease(key);
        if v.is_null() {
            return None;
        }
        let ty = CFGetTypeID(v);
        let out = if ty == CFBooleanGetTypeID() {
            Some(i64::from(CFBooleanGetValue(v)))
        } else if ty == CFNumberGetTypeID() {
            let mut n = 0i64;
            (CFNumberGetValue(v, SINT64, (&mut n as *mut i64).cast()) != 0).then_some(n)
        } else {
            None
        };
        CFRelease(v);
        out
    }
}

pub(super) fn read() -> OsGates {
    gates_from_macos(uiaudio())
}
