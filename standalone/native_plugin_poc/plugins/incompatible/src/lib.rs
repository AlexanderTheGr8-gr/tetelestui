//! Intentionally incompatible binary: the native loader must reject its build ID.
use std::ffi::{c_char, c_void};

#[unsafe(no_mangle)]
pub extern "C" fn tetelestui_plugin_abi_version() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn tetelestui_plugin_build_id() -> *const c_char {
    c"intentionally-wrong-build".as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn tetelestui_plugin_register(_registry: *mut c_void) -> i32 {
    0 // Reaching this function would itself be a loader bug.
}
