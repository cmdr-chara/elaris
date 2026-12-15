// SPDX-License-Identifier: GPL-3.0-only

//! The process-wide registry of Rune windows: their handles, which are private, which is active,
//! and which are open.

use super::AppState;
use super::is_mini_window;
use super::mini;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub(super) static WINDOW_REGISTRY: OnceLock<Mutex<HashMap<u64, elaris_ui::WindowHandle>>> =
    OnceLock::new();
static ACTIVE_WINDOW: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static PERFORMANCE_HANDLES: RefCell<HashMap<u64, elaris_ui::AppHandle<AppState>>> = RefCell::new(HashMap::new());
}

pub(crate) struct PerformanceSource {
    pub(crate) browser_window_id: u64,
    pub(crate) enabled: bool,
    pub(crate) paused: bool,
    pub(crate) recording: bool,
    pub(crate) snapshot: Option<elaris_ui::performance::PerformanceSnapshot>,
}

pub(crate) fn register_performance_handle(id: u64, handle: elaris_ui::AppHandle<AppState>) {
    let revision = option_env!("ELARIS_COMMIT").filter(|revision| !revision.is_empty());
    if let Some(revision) = revision {
        handle.performance().set_build_revision(revision);
    }
    PERFORMANCE_HANDLES.with(|handles| {
        handles.borrow_mut().insert(id, handle);
    });
}

pub(crate) fn with_performance_recorder<R>(
    id: u64,
    f: impl FnOnce(&elaris_ui::performance::PerformanceRecorder) -> R,
) -> Option<R> {
    PERFORMANCE_HANDLES.with(|handles| {
        handles
            .borrow()
            .get(&id)
            .map(|handle| f(handle.performance()))
    })
}

pub(crate) fn performance_sources(
    selected_window_id: Option<u64>,
    known_revision: Option<u64>,
) -> Vec<PerformanceSource> {
    PERFORMANCE_HANDLES.with(|handles| {
        let mut sources = handles
            .borrow()
            .iter()
            .map(|(&browser_window_id, handle)| {
                let recorder = handle.performance();
                PerformanceSource {
                    browser_window_id,
                    enabled: recorder.is_enabled(),
                    paused: recorder.is_paused(),
                    recording: recorder.is_recording(),
                    snapshot: (selected_window_id == Some(browser_window_id))
                        .then(|| match known_revision {
                            Some(revision) => recorder.snapshot_if_changed(revision),
                            None => Some(recorder.snapshot()),
                        })
                        .flatten(),
                }
            })
            .collect::<Vec<_>>();
        sources.sort_by_key(|source| source.browser_window_id);
        sources
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn native_window(id: u64) -> Option<elaris_ui::WindowHandle> {
    WINDOW_REGISTRY.get()?.lock().ok()?.get(&id).cloned()
}

pub(crate) fn register_window(id: u64, handle: elaris_ui::WindowHandle) {
    WINDOW_REGISTRY
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .expect("window registry poisoned")
        .insert(id, handle);
}

static PRIVATE_WINDOWS: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();

pub(super) fn mark_private_window(id: u64) {
    PRIVATE_WINDOWS
        .get_or_init(Default::default)
        .lock()
        .expect("private window registry poisoned")
        .insert(id);
}

/// How many private windows are open.
pub(crate) fn private_window_count() -> usize {
    PRIVATE_WINDOWS.get().map_or(0, |windows| {
        windows
            .lock()
            .expect("private window registry poisoned")
            .len()
    })
}

/// Tabs only move between windows of the same kind, since a page cannot change session.
pub(crate) fn is_private_window(id: u64) -> bool {
    PRIVATE_WINDOWS.get().is_some_and(|windows| {
        windows
            .lock()
            .expect("private window registry poisoned")
            .contains(&id)
    })
}

pub(crate) fn unregister_window(id: u64) {
    mini::forget(id);
    PERFORMANCE_HANDLES.with(|handles| {
        handles.borrow_mut().remove(&id);
    });
    if let Some(windows) = PRIVATE_WINDOWS.get() {
        windows
            .lock()
            .expect("private window registry poisoned")
            .remove(&id);
    }
    if let Some(registry) = WINDOW_REGISTRY.get() {
        registry
            .lock()
            .expect("window registry poisoned")
            .remove(&id);
    }
    let _ = ACTIVE_WINDOW.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed);
}

pub(crate) fn activate_window(id: u64) {
    ACTIVE_WINDOW.store(id, Ordering::Relaxed);
}

/// How many full browser windows are open. Mini windows are not part of the saved layout.
#[cfg(target_os = "linux")]
pub(crate) fn open_window_count() -> usize {
    WINDOW_REGISTRY.get().map_or(0, |registry| {
        registry
            .lock()
            .expect("window registry poisoned")
            .keys()
            .filter(|&&id| !is_mini_window(id))
            .count()
    })
}

/// How many open windows carry a saved session: not private, not mini. Private windows never
/// persist, so they must not make a closing normal window look like one of several.
pub(crate) fn session_window_count() -> usize {
    WINDOW_REGISTRY.get().map_or(0, |registry| {
        registry
            .lock()
            .expect("window registry poisoned")
            .keys()
            .filter(|&&id| !is_mini_window(id) && !is_private_window(id))
            .count()
    })
}

pub(crate) fn reopen_or_create_window() {
    let existing = WINDOW_REGISTRY.get().and_then(|registry| {
        registry
            .lock()
            .expect("window registry poisoned")
            .iter()
            .find(|&(&id, _)| !is_mini_window(id))
            .map(|(_, handle)| handle.clone())
    });
    if let Some(handle) = existing {
        handle.open();
    } else {
        crate::open_browser_window();
    }
}
