//! GNOME settings through GIO, loaded at run time so Arcade never links it.

use super::{gates_from_gsettings, OsGates};
use libloading::Library;
use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::OnceLock;

type SourceDefault = unsafe extern "C" fn() -> *mut c_void;
type SourceLookup = unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> *mut c_void;
type SchemaHasKey = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type SchemaUnref = unsafe extern "C" fn(*mut c_void);
type SettingsNew = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type GetBoolean = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type ObjectUnref = unsafe extern "C" fn(*mut c_void);

struct Gio {
    _lib: Library,
    source_default: SourceDefault,
    source_lookup: SourceLookup,
    schema_has_key: SchemaHasKey,
    schema_unref: SchemaUnref,
    settings_new: SettingsNew,
    get_boolean: GetBoolean,
    object_unref: ObjectUnref,
}

fn gio() -> Option<&'static Gio> {
    static GIO: OnceLock<Option<Gio>> = OnceLock::new();
    GIO.get_or_init(|| unsafe {
        let lib = Library::new("libgio-2.0.so.0").ok()?;
        let gobject = Library::new("libgobject-2.0.so.0").ok()?;
        let object_unref = *gobject.get::<ObjectUnref>(b"g_object_unref\0").ok()?;
        std::mem::forget(gobject);
        Some(Gio {
            source_default: *lib.get(b"g_settings_schema_source_get_default\0").ok()?,
            source_lookup: *lib.get(b"g_settings_schema_source_lookup\0").ok()?,
            schema_has_key: *lib.get(b"g_settings_schema_has_key\0").ok()?,
            schema_unref: *lib.get(b"g_settings_schema_unref\0").ok()?,
            settings_new: *lib.get(b"g_settings_new\0").ok()?,
            get_boolean: *lib.get(b"g_settings_get_boolean\0").ok()?,
            object_unref,
            _lib: lib,
        })
    })
    .as_ref()
}

/// A boolean key, or `None` when GIO, the schema or the key is missing
/// (`g_settings_new` aborts on an unknown schema, so look it up first).
fn get(schema: &str, key: &str) -> Option<bool> {
    let g = gio()?;
    let (schema_c, key_c) = (CString::new(schema).ok()?, CString::new(key).ok()?);
    unsafe {
        let source = (g.source_default)();
        if source.is_null() {
            return None;
        }
        let s = (g.source_lookup)(source, schema_c.as_ptr(), 1);
        if s.is_null() {
            return None;
        }
        let has = (g.schema_has_key)(s, key_c.as_ptr()) != 0;
        (g.schema_unref)(s);
        if !has {
            return None;
        }
        let settings = (g.settings_new)(schema_c.as_ptr());
        if settings.is_null() {
            return None;
        }
        let v = (g.get_boolean)(settings, key_c.as_ptr()) != 0;
        (g.object_unref)(settings);
        Some(v)
    }
}

pub(super) fn read() -> OsGates {
    gates_from_gsettings(get)
}
