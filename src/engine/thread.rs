// SPDX-License-Identifier: GPL-3.0-only

//! The engine thread: starting it, its loop, and finishing it as the process exits.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, Once};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::backend::{Backend, dispatch};
use super::{Command, Engine, Notify, Update, Wake, drain};

use elaris_core::perf::{self, Stage};

/// How many times in a row the engine is restarted before it stays down.
const MAX_RESTARTS: u32 = 3;
/// How long to wait before each restart, so Ladybird's helper processes have gone.
const RESTART_DELAY: Duration = Duration::from_millis(750);
/// How long a run must last before a failure after it counts as a first one again.
const HEALTHY_RUN: Duration = Duration::from_secs(60);

/// The waker for the current backend, which a restart replaces.
type WakerSlot<B> = Arc<Mutex<Option<<B as Backend>::Waker>>>;

/// What the process needs to finish the engine as it exits. Rune ends the process from within
/// its event loop once the window has gone, so the only place left to wait for the engine
/// without the UI waiting too is an exit handler. Ladybird allows one application per process,
/// so there is at most one engine.
struct Running {
    thread: JoinHandle<()>,
    commands: Sender<Command>,
    wake: Wake,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

unsafe extern "C" {
    fn atexit(callback: extern "C" fn()) -> i32;
}

/// Stops the engine if the browser has not, and waits for it, so its helper processes exit and no
/// Ladybird code is running when the process tears down Ladybird's statics. Exit handlers run in
/// reverse order of registration, so this runs before those, which Ladybird registered as it
/// started, earlier than this.
extern "C" fn finish_at_exit() {
    let running = RUNNING
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    if let Some(running) = running {
        // Rune's quit hook can queue shutdown before this exit handler runs. Repeating it is
        // safe, and covers OS exits that did not run the hook.
        request_shutdown(&running.commands, &running.wake);
        let _ = running.thread.join();
    }
}

/// Wake the engine if startup has installed its waker. Otherwise the queued command is seen
/// before the engine's first wait.
fn wake(wake_handle: &Wake) {
    if let Some(wake) = wake_handle.get() {
        wake();
    }
}

fn request_shutdown(commands: &Sender<Command>, wake_handle: &Wake) {
    if commands.send(Command::Shutdown).is_ok() {
        wake(wake_handle);
    }
}

pub(super) fn start<B: Backend>(
    notify: Notify,
    profile: std::path::PathBuf,
    download_directory: Option<std::path::PathBuf>,
) -> Result<Engine, String> {
    let (commands, received) = channel();
    let (sender, updates) = channel();
    let wake = Wake::default();
    let updates = Arc::new(super::SharedUpdates {
        receiver: Mutex::new(updates),
        pending: Mutex::new(VecDeque::new()),
        restarts: AtomicU64::new(0),
        failure: Mutex::default(),
    });
    let thread = {
        let wake = Arc::clone(&wake);
        let updates = Arc::clone(&updates);
        std::thread::Builder::new()
            .name("elaris-engine".to_owned())
            .spawn(move || {
                run::<B>(
                    &received,
                    &sender,
                    &updates.restarts,
                    &wake,
                    &*notify,
                    profile,
                    download_directory,
                )
            })
            .map_err(|e| format!("cannot start the engine thread: {e}"))?
    };
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running {
        thread,
        commands: commands.clone(),
        wake: Arc::clone(&wake),
    });
    static AT_EXIT: Once = Once::new();
    // SAFETY: `finish_at_exit` is a plain function that stays valid for the process.
    AT_EXIT.call_once(|| unsafe {
        atexit(finish_at_exit);
    });
    Ok(Engine {
        commands,
        supports_sleep: true,
        owner: super::Owner::DEFAULT,
        lease: None,
        ownership: Default::default(),
        application: false,
        updates,
        wake,
    })
}

/// The engine thread: starts the backend, runs its work as it comes, between commands, and closes
/// every view gracefully however it stops. When the backend fails or the thread panics, it starts
/// Ladybird again, up to [`MAX_RESTARTS`] times in a row, and counts each in `restarts` for the
/// windows to open their tabs again. Past that it reports the failure and stops.
fn run<B: Backend>(
    commands: &Receiver<Command>,
    updates: &Sender<Update>,
    restarts: &AtomicU64,
    wake: &Wake,
    notify: &(dyn Fn() + Send + Sync),
    profile: std::path::PathBuf,
    download_directory: Option<std::path::PathBuf>,
) {
    let report = |update| {
        if updates.send(update).is_ok() {
            notify();
        }
    };
    let slot = WakerSlot::<B>::default();
    let mut failures = 0;
    let mut first = true;
    loop {
        let started = Instant::now();
        let failure = match crate::startup_perf::measure_once("ladybird_runtime_start", || {
            start_runtime::<B>(&profile, download_directory.clone())
        }) {
            Ok((mut runtime, download_directory_error)) => {
                crate::startup_perf::mark_once("ladybird_runtime_ready");
                elaris_core::log::info!(
                    "engine",
                    "web engine ready in {:?}{}",
                    started.elapsed(),
                    if first { "" } else { " after a restart" }
                );
                if let Some(error) = download_directory_error {
                    report(Update::DownloadDirectoryFailed(
                        error,
                        elaris_core::context::ContextKey::DEFAULT,
                    ));
                }
                if !first {
                    // Whatever was queued names views the old backend had. The windows open
                    // theirs again once they see the count change.
                    if !drain(commands, |_| {}) {
                        runtime.close();
                        return;
                    }
                    restarts.fetch_add(1, Ordering::AcqRel);
                    notify();
                }
                first = false;
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    serve(&mut runtime, commands, &slot, wake, &report)
                }));
                #[cfg(target_os = "macos")]
                crate::platform::macos::dock_tag::queue_progress(Default::default());
                // A panic can leave the backend half-closed, so closing it must not take the thread down.
                let _ = catch_unwind(AssertUnwindSafe(|| runtime.close()));
                match outcome {
                    Ok(Ok(())) => return,
                    Ok(Err(error)) => error,
                    Err(panic) => format!("the web engine panicked: {}", panic_message(&*panic)),
                }
            }
            Err(error) => error,
        };
        if started.elapsed() >= HEALTHY_RUN {
            failures = 0;
        }
        failures += 1;
        elaris_core::log::error!(
            "engine",
            "the web engine stopped ({failures} in a row, {MAX_RESTARTS} restarts allowed): {failure}"
        );
        if failures > MAX_RESTARTS || !pause(commands, RESTART_DELAY) {
            report(Update::Failed(failure));
            return;
        }
        elaris_core::log::info!("engine", "restarting the web engine in {RESTART_DELAY:?}");
    }
}

/// Starts the backend, turning a panic while it starts into an error.
fn start_runtime<B: Backend>(
    profile: &std::path::Path,
    download_directory: Option<std::path::PathBuf>,
) -> Result<(B, Option<String>), String> {
    catch_unwind(AssertUnwindSafe(|| {
        B::start(profile.to_path_buf(), download_directory)
    }))
    .unwrap_or_else(|panic| {
        Err(format!(
            "the web engine panicked while starting: {}",
            panic_message(&*panic)
        ))
    })
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown cause")
}

/// Waits `delay` for a restart, reporting false if the browser shut the engine down meanwhile.
fn pause(commands: &Receiver<Command>, delay: Duration) -> bool {
    std::thread::sleep(delay);
    drain(commands, |_| {})
}

/// Applies commands and runs the backend until the browser shuts it down or the backend fails.
fn serve<B: Backend>(
    runtime: &mut B,
    commands: &Receiver<Command>,
    slot: &WakerSlot<B>,
    wake: &Wake,
    report: &impl Fn(Update),
) -> Result<(), String> {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(runtime.waker()?);
    // The wake handle is set once and reaches whichever backend is running.
    if wake.get().is_none() {
        let slot = Arc::clone(slot);
        let _ = wake.set(Box::new(move || {
            if let Some(waker) = &*slot.lock().unwrap_or_else(|e| e.into_inner()) {
                B::wake(waker);
            }
        }));
    }
    #[cfg(target_os = "macos")]
    let mut progress = elaris_core::downloads::PublicProgress::default();
    loop {
        if !dispatch(runtime, commands, report) {
            return Ok(());
        }
        runtime.wait()?;
        let events = perf::time(Stage::Pump, || runtime.handle_events());
        #[cfg(target_os = "macos")]
        if events
            .iter()
            .any(|event| matches!(event, Update::Download(..)))
        {
            let next = runtime.public_download_progress();
            if next != progress {
                progress = next;
                crate::platform::macos::dock_tag::queue_progress(progress);
            }
        }
        for update in events {
            report(update);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn shutdown_wakes_a_waiting_engine_and_joins_cleanly() {
        let (commands, received) = channel();
        let wake: Wake = Arc::new(std::sync::OnceLock::new());
        let woke = Arc::new(AtomicBool::new(false));
        let wake_flag = Arc::clone(&woke);
        assert!(
            wake.set(Box::new(move || wake_flag.store(true, Ordering::SeqCst)))
                .is_ok()
        );

        let thread = std::thread::spawn(move || {
            received.recv_timeout(Duration::from_secs(1)).unwrap();
            !drain(&received, |_| {})
        });
        request_shutdown(&commands, &wake);
        assert!(woke.load(Ordering::SeqCst));
        assert!(!thread.join().unwrap());
    }

    #[test]
    fn shutdown_before_waker_installation_stays_queued() {
        let (commands, received) = channel();
        let wake: Wake = Arc::new(std::sync::OnceLock::new());
        request_shutdown(&commands, &wake);
        assert!(matches!(received.try_recv(), Ok(Command::Shutdown)));
    }
}
