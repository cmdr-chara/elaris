// SPDX-License-Identifier: GPL-3.0-only

//! Rearranging a split by hand: a handle at the top of each pane opens the pane's menu, and
//! dragging it drops the pane onto another, to swap the two or to put it beside, above or below
//! that pane.

use std::time::Duration;

use elaris_ui::tok::type_;
use elaris_ui::{Align, Anim, Cursor, Drag, El, Phase, Side, Tx, el, icon, row, text};

use crate::app::AppState;
use crate::browser::split::{self, PaneDrop, Split};
use crate::shortcuts::Shortcut;
use crate::tab::{Tab, TabId};
use crate::ui::components::menu::{Menu, MenuItem};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

/// How far down a pane the pointer shows its grip.
pub(super) const GRIP_BAND: f32 = 40.0;
const GRIP_TOP: f32 = 6.0;
const GRIP_HEIGHT: f32 = 22.0;
const GRIP_ICON: f32 = 12.0;
const CARD_WIDTH: f32 = 220.0;
/// The widest the handle's title gets.
const TITLE_WIDTH: f32 = 200.0;
/// Panes narrower than this show only the handle's grip and chevron.
const NARROW_PANE: f32 = 260.0;
/// How far the pointer travels before a press on the handle drags the pane.
const DRAG_SLOP: f32 = 4.0;
/// How long the focused pane's handle shows after focus moves to it.
const HANDLE_AWAKE: f64 = 2.0;
/// How much of the dragged pane still shows through while it is away.
const SOURCE_DIM: f32 = 0.72;

/// A pane being dragged by its grip, the tab it showed when the drag began, and where it would
/// land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PaneDrag {
    pub(crate) from: usize,
    pub(crate) tab: TabId,
    pub(crate) target: Option<(usize, PaneDrop)>,
    /// The tab the target pane showed when it was picked. The drop lands only while that pane
    /// still shows it, as a closing pane shifts the others into its slot.
    pub(crate) onto: Option<TabId>,
}

/// The split on screen when its panes can be rearranged: two or more, each showing a tab.
fn arrangeable(state: &AppState) -> Option<Split> {
    state
        .browser
        .displayed_split()
        .filter(|split| split.pane_count >= 2 && split.panes().iter().all(Option::is_some))
        .filter(|_| state.browser.fullscreen_tab().is_none())
}

/// Shows pane `side`'s handle while the pointer is within [`GRIP_BAND`] of its top. True when
/// that changed, so the view needs rebuilding.
pub(super) fn track_grip(state: &mut AppState, side: usize, y: Option<f32>) -> bool {
    let grip = y
        .filter(|y| *y < GRIP_BAND && arrangeable(state).is_some())
        .map(|_| side);
    let changed = state.pane_grip != grip && (grip.is_some() || state.pane_grip == Some(side));
    if changed {
        state.pane_grip = grip;
    }
    changed
}

/// The focused pane's handle shows for a moment after focus moves to it, then fades, so it never
/// sits over the page's own controls for long.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PaneHandle {
    tab: Option<TabId>,
    since: f64,
    awake: bool,
}

/// Wakes the focused pane's handle when focus moves to another pane, and lets it fade after
/// [`HANDLE_AWAKE`]. True when it woke or faded.
pub(crate) fn poll_handle(state: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let tab = arrangeable(state).and(state.browser.active_tab().map(Tab::id));
    let handle = &mut state.pane_handle;
    if handle.tab != tab {
        handle.tab = tab;
        handle.since = clock;
    }
    let left = HANDLE_AWAKE - (clock - handle.since);
    let awake = tab.is_some() && left > 0.0;
    if awake {
        tx.wake_after(Duration::from_secs_f64(left));
    }
    let changed = handle.awake != awake;
    handle.awake = awake;
    changed
}

/// The handle drawn at the top of pane `side`: the pane's tab with a menu, and a grip to drag the
/// pane onto another. It shows near the pointer, on the focused pane for a moment after focus
/// moves, and while its menu is open; otherwise it is faded out and lets presses through.
pub(super) fn grip(
    state: &AppState,
    theme: &Theme,
    side: usize,
    reduced: bool,
    overlays: &mut Vec<El>,
) -> Option<El> {
    let split = arrangeable(state)?;
    let tab = split.panes()[side].and_then(|id| state.browser.tab(id))?;
    let id = tab.id();
    let focused = state.browser.focused_side() == side;
    let menu_open = state.pane_menu == Some(id);
    // A drag's handle stays on the pane it left only while that pane still shows the dragged tab.
    let shown = state.pane_drag.map_or(
        state.pane_grip == Some(side) || menu_open || (focused && state.pane_handle.awake),
        |drag| drag.from == side && drag.tab == id,
    );
    let fade = match (reduced, shown) {
        (true, _) => Anim::INSTANT,
        (false, true) => theme::HOVER_ENTER,
        (false, false) => theme::HOVER_EXIT,
    };
    let narrow = split.pane_rect(state.split_rect, side)[2] < NARROW_PANE;
    let title = tab.label();
    let mut handle = row()
        .key("pane-grip")
        .h(GRIP_HEIGHT)
        .px(8.0)
        .gap(4.0)
        .center()
        .radius(GRIP_HEIGHT / 2.0)
        .fill(theme.overlay_panel)
        .border(
            1.0,
            if focused {
                theme.accent.alpha(0.45)
            } else {
                theme.overlay_border
            },
        )
        .shadow(4.0, 16.0, theme.overlay_shadow)
        .opacity(if shown { 1.0 } else { 0.0 })
        .opacity_motion(fade)
        .cursor(if state.pane_drag.is_some() {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        })
        .label(format!("{title} pane"))
        .help("Click for options, drag to move")
        .child(icon(&icons::GRIP, GRIP_ICON).color(theme.text_muted));
    if !narrow {
        handle = handle.child(
            text(title)
                .font(type_::LABEL)
                .color(if focused {
                    theme.text
                } else {
                    theme.text_muted
                })
                .single_line()
                .truncate()
                .max_w(TITLE_WIDTH)
                .min_w(0.0)
                .shrink(),
        );
    }
    let handle = handle
        .child(icon(&icons::CHEVRON_DOWN, GRIP_ICON).color(theme.text_muted))
        .on_drag(move |state: &mut AppState, drag, tx| drag_handle(state, side, id, drag, tx));
    let handle = menu(state, id, side, &split, handle).build(state, theme, overlays);
    let handle = if shown { handle } else { handle.inert() };
    // A full-width track centres the handle over the pane.
    Some(
        row()
            .key("pane-grip-track")
            .pin(Some(0.0), Some(GRIP_TOP), Some(0.0), None)
            .px(8.0)
            .justify_center()
            .child(handle),
    )
}

/// A press on a pane's handle: a click opens its menu, and a drag past a few points moves the
/// pane.
fn drag_handle(state: &mut AppState, side: usize, id: TabId, drag: &mut Drag, tx: &mut Tx) {
    let point = drag.window_point();
    match drag.phase {
        Phase::Down => tx.live_only(),
        Phase::Move => {
            // The card and the dimmed source appear on the move that starts the drag.
            let started = state.pane_drag.is_none();
            if started {
                if drag.dx.hypot(drag.dy) < DRAG_SLOP {
                    tx.live_only();
                    return;
                }
                state.pane_menu = None;
                state.pane_drag = Some(PaneDrag {
                    from: side,
                    tab: id,
                    target: None,
                    onto: None,
                });
            }
            state.pane_drag_card.set(card_origin(point));
            let target = drop_target(state, side, point);
            let onto = target.and_then(|(to, _)| shown_in(state, to));
            match &mut state.pane_drag {
                Some(drag) if started || (drag.target, drag.onto) != (target, onto) => {
                    drag.target = target;
                    drag.onto = onto;
                    tx.animated();
                }
                _ => tx.live_only(),
            }
        }
        Phase::Up => {
            let Some(pane_drag) = state.pane_drag.take() else {
                if !drag.cancelled() {
                    if state.pane_menu == Some(id) {
                        state.pane_menu = None;
                    } else {
                        if state.browser.active_tab().map(Tab::id) != Some(id) {
                            state.activate(id);
                            tx.focus(super::panes::page_focus_key(&state.browser), false);
                        }
                        state.pane_menu = Some(id);
                    }
                    tx.animated();
                }
                return;
            };
            // The split or its layout may have changed since the last move, so the drop lands
            // only if it is still the one the preview showed.
            if let PaneDrag {
                tab,
                target: Some((to, drop)),
                onto,
                ..
            } = pane_drag
                && !drag.cancelled()
                && arrangeable(state)
                    .is_some_and(|split| split.panes().get(side) == Some(&Some(tab)))
                && drop_target(state, side, point) == Some((to, drop))
                && shown_in(state, to) == onto
                && state.browser.move_pane(side, to, drop)
            {
                // Keys follow the active page to its new side.
                tx.focus(super::panes::page_focus_key(&state.browser), false);
            }
            state.pane_grip = None;
            tx.animated();
        }
    }
}

/// The menu a pane's handle opens, acting on the pane showing `id`.
fn menu(state: &AppState, id: TabId, side: usize, split: &Split, trigger: El) -> Menu {
    let room = split.pane_count < state.browser.split_view_limit.min(split::MAX_PANES);
    let step = |label: &str, icon: &'static elaris_ui::Icon, shortcut, step: isize| {
        MenuItem::new(label)
            .icon(icon)
            .shortcut_of(shortcut)
            .on_select_tx(move |state: &mut AppState, tx| {
                state.pane_menu = None;
                if focus_pane(state, id, tx) {
                    state.move_active_pane(step, tx);
                }
            })
    };
    let add = |label: &str, icon: &'static elaris_ui::Icon, shortcut, below: bool| {
        MenuItem::new(label)
            .icon(icon)
            .shortcut_of(shortcut)
            .disabled(!room)
            .on_select_tx(move |state: &mut AppState, tx| {
                state.pane_menu = None;
                if focus_pane(state, id, tx) {
                    state.add_split_pane(below, tx);
                }
            })
    };
    Menu::new(format!("pane-menu-{}", id.raw()))
        .trigger(trigger)
        .open(state.pane_menu == Some(id))
        .placement(Side::Bottom, Align::Center)
        .on_close(|state: &mut AppState| state.pane_menu = None)
        .item(
            step("Move Left", &icons::BACK, Shortcut::MovePaneLeft, -1)
                .disabled(split.row_neighbor(side, -1).is_none()),
        )
        .item(
            step("Move Right", &icons::FORWARD, Shortcut::MovePaneRight, 1)
                .disabled(split.row_neighbor(side, 1).is_none()),
        )
        .separator()
        .item(add("Add Pane", &icons::PLUS, Shortcut::AddSplitPane, false))
        .item(add(
            "Add Pane Below",
            &icons::ARROW_DOWN,
            Shortcut::AddSplitPaneBelow,
            true,
        ))
        .item(
            MenuItem::new("Even Out Panes")
                .icon(&icons::SPLIT_VIEW)
                .disabled(split.is_even())
                .on_select_tx(move |state: &mut AppState, tx| {
                    state.pane_menu = None;
                    state.browser.even_split();
                    tx.animated();
                }),
        )
        .separator()
        .item(
            MenuItem::new("Remove from Split")
                .icon(&icons::CLOSE)
                .on_select_tx(move |state: &mut AppState, tx| {
                    state.pane_menu = None;
                    if focus_pane(state, id, tx) {
                        state.remove_split_pane(id, tx);
                        tx.focus(super::panes::page_focus_key(&state.browser), false);
                    }
                }),
        )
        .item(
            MenuItem::new("Exit Split View")
                .icon(&icons::SPLIT_VIEW)
                .on_select_tx(move |state: &mut AppState, tx| {
                    state.pane_menu = None;
                    if focus_pane(state, id, tx) {
                        state.exit_split_of(id, tx);
                        tx.focus(super::panes::page_focus_key(&state.browser), false);
                    }
                }),
        )
}

/// Makes `id` the active pane of the split on screen, as a menu opened on its handle acts on it.
/// False once it left the split.
fn focus_pane(state: &mut AppState, id: TabId, tx: &mut Tx) -> bool {
    if !arrangeable(state).is_some_and(|split| split.contains(id)) {
        return false;
    }
    if state.browser.active_tab().map(Tab::id) != Some(id) {
        state.activate(id);
    }
    tx.focus(super::panes::page_focus_key(&state.browser), false);
    tx.animated();
    true
}

/// The top-left of the dragged pane's card, centred on the pointer.
fn card_origin([x, y]: [f32; 2]) -> [f32; 2] {
    [x - CARD_WIDTH / 2.0, y - theme::ROW_HEIGHT / 2.0]
}

/// The tab pane `index` of the split on screen shows.
fn shown_in(state: &AppState, index: usize) -> Option<TabId> {
    state
        .browser
        .displayed_split()?
        .panes()
        .get(index)
        .copied()?
}

/// The pane under `point` and how pane `from` would land on it, when that changes the split.
fn drop_target(state: &AppState, from: usize, point: [f32; 2]) -> Option<(usize, PaneDrop)> {
    let split = state.browser.displayed_split()?;
    let to = split.pane_at(state.split_rect, point)?;
    let [x, y, width, height] = split.pane_rect(state.split_rect, to);
    let drop = PaneDrop::at([(point[0] - x) / width, (point[1] - y) / height]);
    split.moved(from, to, drop).map(|_| (to, drop))
}

/// While a pane is dragged: its own pane dimmed, and the place it would land lit in the
/// layout it would make, springing there from the pane as the target changes.
pub(super) fn preview(
    state: &AppState,
    split: &Split,
    theme: &Theme,
    radius: f32,
    reduced: bool,
) -> Vec<El> {
    // A pane closing mid-drag can slide another tab into the dragged slot.
    let Some(drag) = state
        .pane_drag
        .filter(|drag| split.panes().get(drag.from) == Some(&Some(drag.tab)))
    else {
        return Vec::new();
    };
    let [_, _, width, height] = state.split_rect;
    let rect = [0.0, 0.0, width, height];
    let [x, y, w, h] = split.pane_rect(rect, drag.from);
    let source = el()
        .key("pane-drag-source")
        .absolute(x, y)
        .size(w, h)
        .radius(radius)
        .fill(theme.page.alpha(SOURCE_DIM))
        .inert()
        .a11y_hidden();
    let landing = drag.target.and_then(|(to, drop)| {
        if split.panes().get(to).copied().flatten() != drag.onto {
            return None;
        }
        let moved = split.moved(drag.from, to, drop)?;
        let id = split.panes()[drag.from];
        let index = moved.panes().iter().position(|pane| *pane == id)?;
        Some((moved.pane_rect(rect, index), drop))
    });
    let onto = drag
        .onto
        .and_then(|id| state.browser.tab(id))
        .map_or("", Tab::label);
    let ([x, y, w, h], label) = landing.map_or(([x, y, w, h], String::new()), |(rect, drop)| {
        let action = match drop {
            PaneDrop::Swap => "Swap with",
            PaneDrop::Before => "Dock left of",
            PaneDrop::After => "Dock right of",
            PaneDrop::Above => "Dock above",
            PaneDrop::Below => "Dock below",
        };
        (rect, format!("{action} {onto}"))
    });
    let target = super::overlay::indicator(theme, radius)
        .key("pane-drop-preview")
        .absolute(x, y)
        .size(w, h)
        .border(2.0, theme.accent)
        .center()
        .opacity(if landing.is_some() { 1.0 } else { 0.0 })
        .motion(theme::spatial_motion(reduced, theme::TAB_REORDER_MOTION))
        .child(super::overlay::drop_label(theme, &label));
    vec![source, target]
}

/// The card that follows the pointer while a pane is dragged, showing the pane's tab.
pub(super) fn card(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    let Some(tab) = state
        .pane_drag
        .filter(|drag| state.browser.visible_tabs().get(drag.from) == Some(&Some(drag.tab)))
        .and_then(|drag| state.browser.tab(drag.tab))
    else {
        return;
    };
    let card = row()
        .key("pane-drag-card")
        .absolute(0.0, 0.0)
        .live_offset(&state.pane_drag_card)
        .size(CARD_WIDTH, theme::ROW_HEIGHT)
        .px(theme::ROW_PADDING)
        .gap(theme::ROW_GAP)
        .center_y()
        .radius(theme::ROW_RADIUS)
        .continuous_corners()
        .clip_soft(0.0)
        .fill(theme.tab_drag)
        .shadow(
            theme::TAB_DRAG_SHADOW_Y,
            theme::TAB_DRAG_SHADOW_BLUR,
            theme.tab_active_shadow,
        )
        .child(crate::ui::sidebar::tabs::tab_icon(
            state,
            tab,
            true,
            theme::ICON,
            theme,
        ))
        .child(
            text(tab.label())
                .font(type_::BODY)
                .color(theme.text)
                .single_line()
                .truncate()
                .min_w(0.0)
                .shrink(),
        );
    overlays.push(
        el().key("pane-drag-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .inert()
            .a11y_hidden()
            .child(card),
    );
}
