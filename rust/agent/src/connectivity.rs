//! Map macOS's default network path to worker events. A satisfied path
//! doesn't guarantee a reachable Git server. Let Git report those failures.
use dispatch::Network;

#[cfg(target_os = "macos")]
mod mac {
    use super::Network;
    use block2::RcBlock;
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[link(name = "Network", kind = "framework")]
    unsafe extern "C" {
        fn nw_path_monitor_create() -> Handle;
        fn nw_path_monitor_set_update_handler(monitor: Handle, block: Handle);
        fn nw_path_monitor_set_queue(monitor: Handle, queue: Handle);
        fn nw_path_monitor_start(monitor: Handle);
        fn nw_path_monitor_cancel(monitor: Handle);
        fn nw_path_get_status(path: Handle) -> i32;
        fn nw_release(object: Handle);
        fn dispatch_queue_create(label: *const std::ffi::c_char, attr: Handle) -> Handle;
        fn dispatch_release(queue: Handle);
    }

    pub struct Monitor(Handle);

    impl Drop for Monitor {
        fn drop(&mut self) {
            // SAFETY: this worker owns the single create reference.
            unsafe {
                nw_path_monitor_cancel(self.0);
                nw_release(self.0);
            }
        }
    }

    pub fn watch(send: impl Fn(Network) + Send + Sync + 'static) -> Option<Monitor> {
        let handler = RcBlock::new(move |path: Handle| {
            // SAFETY: Network supplies a valid path for this callback.
            let status = unsafe { nw_path_get_status(path) };
            // A connection that can be established on demand should be tried.
            send(if matches!(status, 1 | 3) { Network::Online } else { Network::Offline });
        });
        // SAFETY: the monitor copies the block and retains its serial queue.
        // The callback captures only an owned, thread-safe channel handle.
        unsafe {
            let monitor = nw_path_monitor_create();
            if monitor.is_null() { return None; }
            let queue = dispatch_queue_create(c"com.legacycode.dispatch.network".as_ptr(), std::ptr::null_mut());
            if queue.is_null() {
                nw_release(monitor);
                return None;
            }
            nw_path_monitor_set_queue(monitor, queue);
            nw_path_monitor_set_update_handler(monitor, RcBlock::as_ptr(&handler).cast());
            nw_path_monitor_start(monitor);
            dispatch_release(queue);
            Some(Monitor(monitor))
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::watch;

#[cfg(not(target_os = "macos"))]
pub fn watch(_: impl Fn(Network) + Send + Sync + 'static) -> Option<()> { None }
