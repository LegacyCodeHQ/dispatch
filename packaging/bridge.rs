//! Release-only boundary to the Sparkle user driver.
use std::{
    ffi::{CStr, c_char},
    sync::OnceLock,
};

type Callbacks = (fn(String), fn(bool));
static CALLBACKS: OnceLock<Callbacks> = OnceLock::new();

unsafe extern "C" {
    fn dispatch_updates_start(ready: extern "C" fn(*const c_char), ended: extern "C" fn(bool));
    fn dispatch_updates_install();
}

extern "C" fn prepared(version: *const c_char) {
    if !version.is_null() {
        // SAFETY: NSString's NUL-terminated UTF8String lives through this callback.
        let version = unsafe { CStr::from_ptr(version) }
            .to_string_lossy()
            .into_owned();
        if let Some((ready, _)) = CALLBACKS.get() {
            ready(version);
        }
    }
}

extern "C" fn aborted(cancelled: bool) {
    if let Some((_, ended)) = CALLBACKS.get() {
        ended(cancelled);
    }
}

pub fn connect(ready: fn(String), ended: fn(bool)) {
    if CALLBACKS.set((ready, ended)).is_ok() {
        // SAFETY: Both C callbacks live for the entire process.
        unsafe { dispatch_updates_start(prepared, aborted) };
    }
}

pub fn install(_retry: bool) {
    // SAFETY: The driver serializes requests on the main queue and owns the reply.
    unsafe { dispatch_updates_install() };
}
