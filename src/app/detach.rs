// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::time::{Duration, Instant};

use elaris_ui::{AppHandle, Tx, WindowHandle};

use super::{AppState, unregister_window};
use crate::platform::desktop_drag::Placement;
use crate::tab::TabId;

const OPEN_TIMEOUT: Duration = Duration::from_secs(5);
const READY_POLL_INTERVAL: Duration = Duration::from_millis(32);

thread_local! {
    static PENDING: RefCell<Option<Detach>> = const { RefCell::new(None) };
}

struct Detach {
    source: u64,
    destination: u64,
    tab: TabId,
    /// The pane slots the released card stands for: a split's row brings the whole split.
    slots: Vec<Option<TabId>>,
    window: WindowHandle,
    app: AppHandle<AppState>,
    deadline: Instant,
    submitted: bool,
}

pub(crate) fn release(source: &AppState, tab: TabId, grouped: bool) -> bool {
    if elaris_ui::is_headless()
        || source.browser.tab(tab).is_none()
        || super::transfer::in_progress()
        || PENDING.with_borrow(Option::is_some)
    {
        return false;
    }
    let Some(placement) = placement(source.window_id) else {
        return false;
    };
    let Some(mut destination) = source.new_window_for_detach() else {
        return false;
    };
    destination.pending_detach = true;
    let id = destination.window_id;
    let (window, app) = crate::queue_browser_window(destination, Some(placement));
    PENDING.replace(Some(Detach {
        source: source.window_id,
        destination: id,
        tab,
        slots: if grouped {
            super::transfer::card_slots(&source.browser, source.tab_drag.card_members())
        } else {
            vec![Some(tab)]
        },
        window,
        app,
        deadline: Instant::now() + OPEN_TIMEOUT,
        submitted: false,
    }));
    true
}

pub(super) fn poll(state: &mut AppState, tx: &mut Tx) {
    PENDING.with_borrow_mut(|pending| {
        let Some(detach) = pending
            .as_mut()
            .filter(|detach| detach.source == state.window_id)
        else {
            return;
        };
        if detach.submitted {
            if !super::transfer::in_progress()
                && let Some(detach) = pending.take()
            {
                discard(detach);
            }
            return;
        }
        let error = detach.app.window_error().or_else(|| {
            (Instant::now() >= detach.deadline)
                .then(|| "the new window did not become ready".to_owned())
        });
        if let Some(error) = error {
            elaris_core::log::warn!("browser", "could not detach tab: {error}");
            if let Some(detach) = pending.take() {
                discard(detach);
            }
            return;
        }
        let (Some(tab), Some(tabs)) = (
            state.browser.tab(detach.tab),
            super::transfer::released_tabs(&state.browser, detach.tab, &detach.slots),
        ) else {
            if let Some(detach) = pending.take() {
                discard(detach);
            }
            return;
        };
        if detach.window.is_ready() {
            let section = tab.section();
            if state.request_tab_transfer(tabs, detach.destination, section, 0, None) {
                detach.submitted = true;
                return;
            }
        }
        tx.wake_after(READY_POLL_INTERVAL);
    });
}

pub(super) fn committed(state: &mut AppState, tabs: &[TabId]) {
    if PENDING.with_borrow(|pending| {
        pending.as_ref().is_some_and(|detach| {
            detach.destination == state.window_id && tabs.contains(&detach.tab)
        })
    }) {
        PENDING.replace(None);
        state.pending_detach = false;
    }
}

pub(crate) fn cancel(state: &mut AppState) -> bool {
    cancel_pending(state, false)
}

pub(super) fn closing(state: &mut AppState) {
    cancel_pending(state, true);
}

fn cancel_pending(state: &mut AppState, closing: bool) -> bool {
    let detach = PENDING.with_borrow_mut(|pending| {
        if pending.as_ref().is_some_and(|detach| {
            detach.source == state.window_id || detach.destination == state.window_id
        }) {
            pending.take()
        } else {
            None
        }
    });
    if let Some(detach) = detach {
        if !closing || detach.destination != state.window_id {
            discard(detach);
        }
        state.cancel_tab_transfer();
        return true;
    }
    false
}

fn discard(detach: Detach) {
    // A cancelled destination no longer counts as a browser window during source teardown.
    unregister_window(detach.destination);
    detach.window.close();
}

#[cfg(target_os = "macos")]
fn placement(source: u64) -> Option<Placement> {
    let windows = super::WINDOW_REGISTRY.get()?.lock().ok()?;
    crate::platform::desktop_drag::placement(windows.get(&source)?, windows.values())
}

#[cfg(target_os = "linux")]
fn placement(source: u64) -> Option<Placement> {
    crate::platform::desktop_drag::placement(&super::native_window(source)?)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn placement(_: u64) -> Option<Placement> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(source: &AppState, card: &[TabId], destination: AppState, deadline: Instant) -> u64 {
        let id = destination.window_id;
        let app = elaris_ui::App::new(crate::app_spec(AppState::new_window, false))
            .init(move || destination);
        let handle = app.handle();
        let window = elaris_ui::open_window(elaris_ui::WindowSpec::from_app(
            format!("detach-test-{id}"),
            app,
        ));
        super::super::register_window(id, window.clone());
        PENDING.replace(Some(Detach {
            source: source.window_id,
            destination: id,
            tab: card[0],
            slots: super::super::transfer::card_slots(&source.browser, card),
            window,
            app: handle,
            deadline,
            submitted: false,
        }));
        id
    }

    #[test]
    fn native_creation_timeout_preserves_source_and_removes_destination() {
        let _registry = super::super::tests::session_registry_guard();
        let mut source = AppState::new(Some("one.example"));
        let before = source.session_snapshot();
        let tab = source.browser.active_tab().unwrap().id();
        let id = pending(&source, &[tab], AppState::new_window(), Instant::now());
        poll(&mut source, &mut Tx::default());
        assert!(PENDING.with_borrow(Option::is_none));
        assert_eq!(source.session_snapshot(), before);
        assert!(
            !super::super::WINDOW_REGISTRY
                .get()
                .unwrap()
                .lock()
                .unwrap()
                .contains_key(&id)
        );
    }

    #[test]
    fn cancellation_before_readiness_keeps_the_original_tab() {
        let _registry = super::super::tests::session_registry_guard();
        let mut source = AppState::new(Some("one.example"));
        let id = source.browser.active_tab().unwrap().id();
        pending(
            &source,
            &[id],
            AppState::new_window(),
            Instant::now() + OPEN_TIMEOUT,
        );
        poll(&mut source, &mut Tx::default());
        assert!(PENDING.with_borrow(Option::is_some));
        assert!(cancel(&mut source));
        assert!(!cancel(&mut source));
        assert_eq!(source.browser.active_tab().unwrap().id(), id);
    }

    #[test]
    fn a_split_that_shrinks_before_the_window_opens_cancels_the_detach() {
        let _registry = super::super::tests::session_registry_guard();
        let mut source = AppState::new(Some("keep.example"));
        source.browser.set_split_view_limit(3);
        let [a, b, c] = ["a.example", "b.example", "c.example"]
            .map(|url| source.browser.open_tab(url).unwrap());
        source.browser.activate_tab(a);
        source.browser.place_split(b, 1);
        source.browser.place_split(c, 2);
        let id = pending(
            &source,
            &[a, b, c],
            AppState::new_window(),
            Instant::now() + OPEN_TIMEOUT,
        );
        // A config reload lowers the limit after release: c leaves the split.
        source.browser.set_split_view_limit(2);

        poll(&mut source, &mut Tx::default());
        assert!(PENDING.with_borrow(Option::is_none));
        assert!(
            [a, b, c]
                .iter()
                .all(|tab| source.browser.tab(*tab).is_some())
        );
        assert!(
            !super::super::WINDOW_REGISTRY
                .get()
                .unwrap()
                .lock()
                .unwrap()
                .contains_key(&id)
        );
    }
}
