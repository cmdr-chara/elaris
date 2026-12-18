// SPDX-License-Identifier: GPL-3.0-only

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use crate::platform::desktop_drag::DesktopPointer;
use elaris_ui::{Drag, Tx};

use super::{AppState, WINDOW_REGISTRY};
use crate::tab::TabId;
use crate::ui::{DragVisual, TabDropTarget};

#[cfg(target_os = "macos")]
const RELEASE_EVENT_GRACE: Duration = Duration::from_millis(16);

thread_local! {
    static APPEARANCE: RefCell<Option<DragAppearance>> = const { RefCell::new(None) };
    static DRAG: Cell<Option<IncomingDrag>> = const { Cell::new(None) };
}

/// What another window draws for a dragged card: one face per tab, in the card's order.
pub(crate) struct DragAppearance {
    pub(crate) faces: Vec<TabFace>,
    /// The pane slots the card stands for: the move goes ahead only while they are unchanged.
    slots: Vec<Option<TabId>>,
}

pub(crate) struct TabFace {
    pub(crate) label: String,
    pub(crate) favicon: Option<elaris_ui::Pixels>,
}

impl DragAppearance {
    pub(crate) fn of(browser: &crate::browser::Browser, tabs: &[TabId]) -> Self {
        Self {
            faces: tabs
                .iter()
                .filter_map(|id| browser.tab(*id))
                .map(|tab| TabFace {
                    label: tab.label().to_owned(),
                    favicon: tab.favicon.clone(),
                })
                .collect(),
            slots: super::transfer::card_slots(browser, tabs),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct IncomingDrag {
    source: u64,
    destination: u64,
    tab: TabId,
    /// The drag holds a split's row and carries the whole split.
    grouped: bool,
    point: [f32; 2],
    visual: DragVisual,
    phase: Phase,
    deadline: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Hovering,
    Released,
    Ready(TabDropTarget),
    Submitted(TabDropTarget),
}

/// Returns whether the pointer is over another browser window. The destination computes the
/// insertion target from its own layout, using the release point again before requesting a move.
pub(crate) fn track(
    state: &AppState,
    tab: TabId,
    grouped: bool,
    drag: &Drag,
    release: bool,
) -> bool {
    let incoming = locate(state.window_id, drag).and_then(|(destination, point)| {
        let mut visual = state.tab_drag.visual()?;
        let local = drag.window_point();
        visual.to = [
            point[0] + visual.to[0] - local[0],
            point[1] + visual.to[1] - local[1],
        ];
        Some(IncomingDrag {
            source: state.window_id,
            destination,
            tab,
            grouped,
            point,
            visual,
            deadline: release.then(|| Instant::now() + Duration::from_secs(2)),
            phase: if release {
                Phase::Released
            } else {
                Phase::Hovering
            },
        })
    });
    if let Some(incoming) = incoming {
        if !DRAG.get().is_some_and(|active| active.tab == tab) {
            let card = if grouped {
                state.tab_drag.card_members()
            } else {
                &[tab]
            };
            APPEARANCE.replace(Some(DragAppearance::of(&state.browser, card)));
        }
        publish(Some(incoming));
        true
    } else {
        clear(state.window_id);
        false
    }
}

pub(crate) fn release_pending(window: u64) -> bool {
    DRAG.get()
        .is_some_and(|drag| drag.source == window && drag.phase != Phase::Hovering)
}

pub(crate) fn clear(window: u64) -> bool {
    if DRAG
        .get()
        .is_some_and(|drag| drag.source == window || drag.destination == window)
    {
        publish(None);
        return true;
    }
    false
}

fn publish(incoming: Option<IncomingDrag>) {
    if incoming.is_none() {
        APPEARANCE.replace(None);
    }
    if DRAG.replace(incoming) != incoming {
        crate::engine::wake_all_windows();
    }
}

pub(crate) fn incoming_visual<T>(
    window: u64,
    draw: impl FnOnce(&DragAppearance, DragVisual) -> T,
) -> Option<T> {
    let drag = DRAG.get().filter(|drag| drag.destination == window)?;
    APPEARANCE.with_borrow(|appearance| Some(draw(appearance.as_ref()?, drag.visual)))
}

pub(crate) fn shows_elsewhere(window: u64) -> bool {
    DRAG.get().is_some_and(|drag| drag.source == window)
}

pub(super) fn finish(state: &mut AppState, tabs: &[TabId], success: bool, tx: &mut Tx) {
    let Some(drag) = DRAG
        .get()
        .filter(|drag| tabs.contains(&drag.tab) && drag.destination == state.window_id)
    else {
        return;
    };
    if let Phase::Submitted(target) = drag.phase {
        if success {
            // A split lands on its joined row, which holds every pane.
            let members = super::transfer::moving_tabs(&state.browser, drag.tab, drag.grouped);
            state.tab_drag.settle_incoming(drag.visual, target, members);
        }
        state.tab_drag.set_incoming(None);
        state.tab_drag.set_incoming_visual(None);
        tx.animated();
        tx.motion(crate::ui::TAB_REORDER_MOTION);
        publish(None);
    }
}

pub(super) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let mut preview = None;
    if expire(state, tx) {
        return true;
    }
    if let Some(drag) = DRAG.get() {
        if drag.destination == state.window_id {
            let target = match drag.phase {
                Phase::Ready(target) | Phase::Submitted(target) => Some(target),
                _ if !state.sidebar.collapsed => {
                    let favourite_splits = crate::ui::split_tabs::favourite_splits(state);
                    state.tab_drag.set_favourite_splits(favourite_splits);
                    state.sync_folder_outline();
                    state
                        .tab_drag
                        .incoming_target(state.browser.tabs(), drag.point)
                }
                _ => None,
            };
            preview = target.map(|target| (drag.tab, target));
            if drag.phase == Phase::Released {
                publish(target.map(|target| IncomingDrag {
                    phase: Phase::Ready(target),
                    ..drag
                }));
            }
        } else if drag.source == state.window_id
            && let Phase::Ready(target) = drag.phase
        {
            let tabs = APPEARANCE.with_borrow(|appearance| {
                super::transfer::released_tabs(
                    &state.browser,
                    drag.tab,
                    &appearance.as_ref()?.slots,
                )
            });
            if let Some(tabs) = tabs
                && state.request_tab_transfer(
                    tabs,
                    drag.destination,
                    target.section,
                    target.index,
                    target.slot,
                )
            {
                publish(Some(IncomingDrag {
                    phase: Phase::Submitted(target),
                    ..drag
                }));
            } else {
                publish(None);
            }
        }
    }

    let drag = DRAG.get();
    let visual = drag
        .filter(|drag| drag.destination == state.window_id)
        .map(|drag| drag.visual);
    let was_over = state.tab_drag.drag_over();
    let layout_changed = state.tab_drag.set_incoming(preview)
        | state.tab_drag.set_outside(shows_elsewhere(state.window_id));
    let visual_changed = state.tab_drag.set_incoming_visual(visual);
    // The sidebar's spot to pin into comes and goes with the drag.
    if layout_changed || was_over != state.tab_drag.drag_over() {
        tx.animated();
        tx.motion(crate::ui::TAB_REORDER_MOTION);
    }
    layout_changed || visual_changed
}

fn expire(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(drag) = DRAG
        .get()
        .filter(|drag| drag.destination == state.window_id || drag.source == state.window_id)
    else {
        return false;
    };
    #[cfg(target_os = "macos")]
    let mut drag = drag;
    #[cfg(target_os = "macos")]
    if drag.phase == Phase::Hovering && drag.source == state.window_id {
        if let Some((destination, point)) =
            DesktopPointer::current().and_then(|pointer| locate_pointer(drag.source, &pointer))
        {
            drag.visual.to = [
                drag.visual.to[0] + point[0] - drag.point[0],
                drag.visual.to[1] + point[1] - drag.point[1],
            ];
            drag.destination = destination;
            drag.point = point;
            publish(Some(drag));
        }
        if !DesktopPointer::primary_button_down() {
            if drag.deadline.is_none() {
                drag.deadline = Some(Instant::now() + RELEASE_EVENT_GRACE);
                DRAG.set(Some(drag));
            }
        } else {
            drag.deadline = None;
            DRAG.set(Some(drag));
            // Let Rune pace pointer sampling to the active display.
            tx.wake_after(Duration::ZERO);
        }
    }
    let Some(deadline) = drag.deadline else {
        return false;
    };
    if drag.phase == Phase::Hovering && drag.source != state.window_id {
        return false;
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    if !remaining.is_zero() {
        tx.wake_after(remaining);
        return false;
    }
    #[cfg(target_os = "macos")]
    if drag.phase == Phase::Hovering
        && state.tab_drag.is_dragging()
        && DesktopPointer::current()
            .and_then(|pointer| locate_pointer(drag.source, &pointer))
            .is_some_and(|(window, _)| window == drag.destination)
    {
        state.tab_drag.end(state.browser.tabs(), true);
        drag.phase = Phase::Released;
        drag.deadline = Some(Instant::now() + Duration::from_secs(2));
        publish(Some(drag));
        tx.wake_after(Duration::ZERO);
        return true;
    }
    if matches!(drag.phase, Phase::Submitted(_)) {
        state.cancel_tab_transfer();
    }
    state.cancel_tab_drag();
    state.tab_drag.set_outside(false);
    state.tab_drag.set_incoming(None);
    state.tab_drag.set_incoming_visual(None);
    tx.animated();
    tx.motion(crate::ui::TAB_REORDER_MOTION);
    true
}

fn locate(source: u64, drag: &Drag) -> Option<(u64, [f32; 2])> {
    locate_pointer(source, &DesktopPointer::from_drag(drag)?)
}

fn locate_pointer(source: u64, pointer: &DesktopPointer) -> Option<(u64, [f32; 2])> {
    let windows = WINDOW_REGISTRY
        .get()?
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let private = crate::app::is_private_window(source);
    let mut hits = windows
        .iter()
        .filter(|&(&id, _)| {
            crate::app::is_private_window(id) == private && !crate::app::is_mini_window(id)
        })
        .filter_map(|(&id, window)| pointer.in_window(window).map(|point| (id, point)));
    let hit = hits.next()?;
    // X11 placements alone cannot establish stacking order for overlapping frames.
    (hit.0 != source && hits.next().is_none()).then_some(hit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_reads_its_own_sidebar_drop_geometry() {
        use crate::tab::{Tab, TabSection};

        let source = AppState::new(Some("source.example"));
        let destination = AppState::new(Some("destination.example"));
        let existing = destination.browser.active_tab().map(Tab::id).unwrap();
        let incoming = source.browser.active_tab().map(Tab::id).unwrap();
        let mut runtime = elaris_ui::Runtime::new(
            destination,
            crate::ui::view,
            (900.0, 640.0),
            elaris_ui::Env::default(),
        );
        runtime.frame(0.0);
        runtime.frame(0.0);
        let [x, y, w, h] = runtime.state.tab_drag.tab_rect(existing).unwrap();
        let point = [x + 0.5 * w, y + 0.75 * h];
        let destination = &mut runtime.state;
        DRAG.set(Some(IncomingDrag {
            source: source.window_id,
            destination: destination.window_id,
            tab: incoming,
            grouped: false,
            point,
            visual: DragVisual {
                tab: incoming,
                section: TabSection::Regular,
                to: point,
                to_size: [w, h],
                settling: false,
            },
            phase: Phase::Released,
            deadline: Some(Instant::now() + Duration::from_secs(2)),
        }));
        assert!(poll(destination, &mut Tx::default()));
        let ready = DRAG.get().map(|drag| drag.phase);
        clear(source.window_id);
        assert!(matches!(
            ready,
            Some(Phase::Ready(TabDropTarget {
                section: TabSection::Regular,
                index: 1,
                folder: None,
                ..
            }))
        ));
        assert!(source.browser.tab(incoming).is_some());
        assert!(destination.browser.tab(existing).is_some());
    }

    #[test]
    fn expired_release_clears_preview_without_removing_the_source_tab() {
        let source = AppState::new(Some("one.example"));
        let mut destination = AppState::new(None);
        let tab = source.browser.active_tab().unwrap().id();
        let target = TabDropTarget {
            section: crate::tab::TabSection::Regular,
            index: 0,
            folder: None,
            slot: None,
        };
        destination.tab_drag.set_incoming(Some((tab, target)));
        DRAG.set(Some(IncomingDrag {
            source: source.window_id,
            destination: destination.window_id,
            tab,
            grouped: false,
            point: [30.0, 130.0],
            visual: DragVisual {
                tab,
                section: target.section,
                to: [30.0, 130.0],
                to_size: [220.0, 34.0],
                settling: false,
            },
            phase: Phase::Ready(target),
            deadline: Some(Instant::now()),
        }));
        assert!(poll(&mut destination, &mut Tx::default()));
        assert!(DRAG.get().is_none());
        assert!(
            destination
                .tab_drag
                .preview_items(destination.browser.shown_tabs(), target.section)
                .is_empty()
        );
        assert!(source.browser.tab(tab).is_some());
    }
}
