// SPDX-License-Identifier: GPL-3.0-only

//! Quit on Ctrl+C or Ctrl+Break in the launching console through the normal session-saving
//! path. Windows runs the handler on a thread of its own, so it records the request and wakes
//! the event loop directly.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::core::BOOL;

static REQUESTED: AtomicBool = AtomicBool::new(false);
type Wake = Box<dyn Fn() + Send>;
static WAKE: OnceLock<Mutex<Wake>> = OnceLock::new();

unsafe extern "system" fn on_console_event(event: u32) -> BOOL {
    // Close, logoff and shutdown end the process once the handler returns, so they are left
    // to the window messages that reach the app first.
    if event != CTRL_C_EVENT && event != CTRL_BREAK_EVENT {
        return 0;
    }
    REQUESTED.store(true, Ordering::SeqCst);
    if let Some(wake) = WAKE.get()
        && let Ok(wake) = wake.lock()
    {
        wake();
    }
    1
}

/// Routes console interrupts to the app. `wake` must wake the event loop, so the next poll can
/// see the request.
pub(crate) fn install(wake: impl Fn() + Send + 'static) {
    if WAKE.set(Mutex::new(Box::new(wake))).is_err() {
        return;
    }
    // SAFETY: the handler touches only statics that live for the whole process.
    if unsafe { SetConsoleCtrlHandler(Some(on_console_event), 1) } == 0 {
        elaris_core::log::warn!(
            "lifecycle",
            "cannot handle console interrupts: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// Whether an interrupt has arrived since the last call. Clears the request.
pub(crate) fn take_request() -> bool {
    REQUESTED.swap(false, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Console::CTRL_CLOSE_EVENT;

    #[test]
    fn interrupts_wake_and_other_events_pass_through() {
        let (send, receive) = std::sync::mpsc::channel();
        install(move || send.send(()).unwrap());
        for _ in 0..3 {
            // SAFETY: the handler is safe to call from any thread.
            assert_eq!(unsafe { on_console_event(CTRL_C_EVENT) }, 1);
            receive.try_recv().unwrap();
            assert!(take_request());
            assert!(!take_request());
        }
        // SAFETY: as above.
        assert_eq!(unsafe { on_console_event(CTRL_CLOSE_EVENT) }, 0);
        assert!(!take_request());
    }
}
