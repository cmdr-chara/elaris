// SPDX-License-Identifier: GPL-3.0-only

//! Spaces in the sidebar: the dock of dots, which sits in the bottom toolbar row where
//! Customize Toolbar can move it, and the pager that carries the tab list aside as a swipe pulls
//! it and brings the next space's tabs in beside it.

use elaris_session::spaces::{Space, SpaceId};
use elaris_ui::{Anim, Color, El, Spring, col, el, icon, row};

use crate::app::AppState;
use crate::ui::theme::{self, Theme};

/// The key of the dock, which the editor popover opens above when it creates a space.
pub(crate) const DOCK: &str = "space-dock";

pub(crate) fn tab_key(id: SpaceId) -> String {
    format!("space-tab-{}", id.raw())
}

fn cell_width(count: usize, room: f32) -> f32 {
    let width = room.max(0.0) / count.max(1) as f32;
    (width * 2.0).floor().min(theme::SPACE_DOT_PITCH * 2.0) / 2.0
}

/// How lit the cell of the space at `at` is: fully for the one on screen, and trading places with
/// the one a swipe is pulling in as the fingers move.
/// Past either end there is no neighbour, so the open cell stays lit.
fn ink(at: usize, open: usize, count: usize, position: f32) -> f32 {
    let toward = if position < 0.0 {
        open.checked_sub(1)
    } else {
        Some(open + 1).filter(|next| *next < count)
    };
    let pulled = toward.map_or(0.0, |_| position.abs().min(1.0));
    if at == open {
        1.0 - pulled
    } else if Some(at) == toward {
        pulled
    } else {
        0.0
    }
}

/// The centered row of compact space indicators. Absent where spaces are.
pub(crate) fn dock(
    state: &AppState,
    theme: &Theme,
    room: f32,
    cx: Option<&mut elaris_ui::Cx<AppState>>,
) -> Option<El> {
    if !state.has_spaces() {
        return None;
    }
    let spaces = state.browser.spaces();
    let reduced = state.reduced_motion();
    let open = spaces.index_of(state.browser.active_space()).unwrap_or(0);
    let width = cell_width(spaces.len(), room);
    let height = theme::SPACE_PILL_HEIGHT;
    let pill_width = (width * spaces.len() as f32 + 16.0).min(room);
    let tint = if theme.dark {
        Color::WHITE.alpha(0.12)
    } else {
        Color::BLACK.alpha(0.35)
    };
    let ui = &state.spaces_ui;
    let motion = if ui.swiping() || reduced {
        Spring::NONE
    } else {
        theme::SPACE_SETTLE
    };
    let mut radios = row()
        .key("space-dock-radios")
        .role("radiogroup")
        .label("Spaces")
        .focus_group()
        .directional_focus();
    for (at, entry) in spaces.all().iter().enumerate() {
        let id = entry.id;
        let lit = ink(at, open, spaces.len(), ui.position);
        radios = radios.child(
            el().key(tab_key(id))
                .role("radio")
                .label(entry.name.clone())
                .help(entry.name.clone())
                .checked(at == open)
                .focus_selected(at == open)
                .position_in_set(at + 1, spaces.len())
                .focusable(true)
                .w(width)
                .h(height)
                .radius(width / 2.0)
                .center()
                .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
                .continuous_corners()
                .fill(elaris_ui::Color::TRANSPARENT)
                .hover(elaris_ui::Color::TRANSPARENT)
                .press(Color::TRANSPARENT)
                .on_press_tx(move |state: &mut AppState, tx| state.switch_space(id, tx))
                .on_double_press_tx(move |state: &mut AppState, tx| {
                    state.open_space_editor(Some(id), tx);
                })
                .on_secondary_press(move |state: &mut AppState, _, tx| {
                    state.open_space_editor(Some(id), tx);
                })
                .child(mark(entry, lit, motion, width)),
        );
    }
    let pill = el()
        .key("space-pill")
        .interactive_glass()
        .press_scale(if reduced { 1.0 } else { 1.055 })
        .press_motion(Spring::new(0.2, 0.24), theme::SIDEBAR_SETTLE)
        .size(pill_width, height)
        .radius(height / 2.0)
        .fill(tint)
        .border(0.5, Color::WHITE.alpha(0.16))
        .center()
        .child(radios);
    let pill = crate::ui::press_ripple::glass(pill, "space-pill", state, pill_width, height / 2.0);
    let pill = if let Some(cx) = cx {
        theme.native_glass_panel(cx, true, "space-pill", height / 2.0, pill)
    } else {
        pill
    };
    Some(
        row()
            .key(DOCK)
            .size(room, theme::ICON_BUTTON)
            .center()
            .child(pill),
    )
}

fn mark(space: &Space, lit: f32, motion: Spring, cell: f32) -> El {
    let opacity = theme::SPACE_DIM_OPACITY + (1.0 - theme::SPACE_DIM_OPACITY) * lit;
    let diameter = theme::SPACE_DOT_SQUEEZED.min((cell - 2.0).max(0.0));
    let mark = el()
        .size(diameter, diameter)
        .radius(diameter / 2.0)
        .fill(Color::WHITE);
    mark.key(format!("space-mark-{}", space.id.raw()))
        .matched(creation_match(space.id))
        .matched_motion(theme::SPACE_CREATOR_LAND)
        .opacity(opacity)
        .opacity_motion(motion)
        .inert()
        .a11y_hidden()
}

/// The creator's front card becomes the new mark in the dock.
pub(crate) fn creation_match(id: SpaceId) -> String {
    format!("space-creation-{}", id.raw())
}

/// Pulling past the last space completes the ring. A tinted center signals that releasing
/// will create a space, keeping the ring and plus anchored as the threshold is crossed.
pub(crate) fn edge(state: &AppState, theme: &Theme) -> Vec<El> {
    use crate::app::space_swipe::{NEW_FILL, NEW_SHOW};
    if !state.has_spaces() {
        return Vec::new();
    }
    let spaces = state.browser.spaces();
    let at_last = spaces
        .index_of(state.browser.active_space())
        .is_some_and(|at| at + 1 == spaces.len());
    let pulled = state
        .spaces_ui
        .pulled_past_last(at_last, state.sidebar.width);
    let shown = (pulled / NEW_SHOW).clamp(0.0, 1.0);
    let fill = (pulled / NEW_FILL).clamp(0.0, 1.0);
    let full = fill >= 1.0;
    let reduced = state.reduced_motion();
    let strip = theme::SPACE_EDGE_STRIP;
    let start = strip + theme::SPACE_EDGE_START_PAST;
    let rest = strip - theme::SPACE_EDGE_REST_GAP - theme::SPACE_EDGE_DISC;
    let size = theme::SPACE_EDGE_DISC;
    let motion = if reduced {
        Spring::NONE
    } else {
        theme::SPACE_EDGE_SPRING
    };
    let ink = theme.text;
    let ring = theme::SPACE_EDGE_RING;
    let radius = size / 2.0;
    let layer = || {
        el().absolute(0.0, 0.0)
            .size(size, size)
            .radius(radius)
            .inert()
    };
    // The pull is the ring: a faint track with an arc that sweeps clockwise from the top as the
    // fingers pull, and is complete the moment the pull is.
    let sweep = (fill < 1.0 && fill > 0.0).then(|| {
        layer()
            .key("space-edge-sweep")
            .conic_gradient(
                [0.5, 0.5],
                0.0,
                [
                    (0.0, ink),
                    (fill, ink),
                    (fill + 0.002, ink.alpha(0.0)),
                    (1.0, ink.alpha(0.0)),
                ],
            )
            .cutout_circle([radius, radius], radius - ring, radius - ring)
    });
    let ready = layer()
        .key("space-edge-ready")
        .fill(ink.alpha(theme::SPACE_EDGE_READY_ALPHA))
        .opacity(if full { 1.0 } else { 0.0 })
        .opacity_motion(motion);
    let disc = el()
        .key("space-edge-disc")
        .size(size, size)
        .radius(radius)
        .fill(theme.hover)
        .border(
            ring,
            if full {
                ink
            } else {
                ink.alpha(theme::SPACE_EDGE_TRACK_ALPHA)
            },
        )
        .opacity((shown / 0.2).clamp(0.0, 1.0))
        .opacity_motion(motion)
        .children(sweep)
        .child(ready)
        .child(
            layer()
                .center()
                .child(icon(&crate::ui::icons::PLUS, theme::SPACE_EDGE_GLYPH).color(ink)),
        );
    // The edge swells toward the fingers: a soft light that leans out of the sidebar's border,
    // brightest where the disc is and stronger once the ring is full.
    let glow = el()
        .key("space-edge-glow")
        .absolute(state.sidebar.width - theme::SPACE_GLOW_WIDTH, 0.0)
        .w(theme::SPACE_GLOW_WIDTH)
        .h_full()
        .radial_gradient(
            [1.0, 0.5],
            [theme::SPACE_GLOW_WIDTH, theme::SPACE_GLOW_HEIGHT],
            [
                (0.0, ink.alpha(theme::SPACE_GLOW_ALPHA)),
                (1.0, ink.alpha(0.0)),
            ],
        )
        .opacity(shown * (theme::SPACE_GLOW_FLOOR + (1.0 - theme::SPACE_GLOW_FLOOR) * fill))
        .opacity_motion(motion)
        .inert()
        .a11y_hidden();
    vec![
        glow,
        row()
            .key("space-edge")
            .absolute(state.sidebar.width - strip, 0.0)
            .w(strip)
            .h_full()
            .center_y()
            .offset(start + shown * (rest - start), 0.0)
            .offset_motion(Anim::from(motion))
            .inert()
            .a11y_hidden()
            .child(disc),
    ]
}

/// The tab lists of the spaces as one strip, a page wide each, which a swipe slides along and a
/// switch settles onto the new space: the page being left stays beside it until it is out of
/// sight, so the two move as one surface instead of one replacing the other.
pub(super) fn pager(state: &AppState, theme: &Theme, content: El) -> El {
    if !state.has_spaces() {
        return content;
    }
    let ui = &state.spaces_ui;
    let width = state.sidebar.width;
    let spaces = state.browser.spaces();
    let active = state.browser.active_space();
    let place = |id| spaces.index_of(id).unwrap_or(0) as f32 * width;
    let page = |id: elaris_session::spaces::SpaceId, body: El| {
        col()
            .key(format!("space-page-{}", id.raw()))
            // Layout callbacks anchor previews and drop targets in window coordinates.
            // Offset pages in paint, like the strip, so their offsets cancel at rest.
            .absolute(0.0, 0.0)
            .offset(place(id), 0.0)
            .offset_motion(Anim::INSTANT)
            .w_full()
            .h_full()
            .child(body)
    };
    let mut strip = col()
        .key("space-pages")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .offset(-(place(active) + ui.position * width), 0.0)
        .offset_motion(if ui.swiping() || state.reduced_motion() {
            Anim::INSTANT
        } else {
            Anim::from(theme::SPACE_SETTLE)
        })
        .child(page(active, content));
    let pulled = state.neighbour_space(ui.ghost).filter(|id| *id != active);
    let left = ui.trail.filter(|id| *id != active && Some(*id) != pulled);
    // Two keys, so a space pulled back in starts from the top as its own list will.
    for (id, key) in [(pulled, "space-ghost"), (left, "space-trail")] {
        if let Some(id) = id {
            strip = strip.child(page(id, super::tabs::ghost_page(state, theme, id, key)));
        }
    }
    strip
}

/// Swipe previews carry the destination name without a second interactive menu.
pub(super) fn heading(
    state: &AppState,
    theme: &Theme,
    id: SpaceId,
    overlays: Option<&mut Vec<El>>,
) -> Option<El> {
    use crate::ui::components::{
        controls,
        menu::{Menu, MenuItem},
    };
    use crate::ui::icons;
    use elaris_ui::{text, tok::type_};
    if !state.has_spaces() || !state.settings.show_space_name {
        return None;
    }
    let space = state.browser.spaces().get(id)?;
    let heading = row()
        .key(format!("space-heading-{}", id.raw()))
        .w_full()
        .h(theme::ICON_BUTTON)
        .pl(theme::ROW_PADDING)
        .center_y()
        .hover_group()
        .child(
            text(space.name.clone())
                .font(type_::TITLE)
                .color(theme.text_muted)
                .single_line()
                .grow(1.0)
                .min_w(0.0),
        );
    let Some(layer) = overlays else {
        return Some(heading);
    };
    let open = state.spaces_ui.menu_open;
    let mut trigger = controls::icon_button(
        "space-actions",
        "Space options",
        &icons::MORE,
        theme::ICON_BUTTON,
        theme,
    )
    .on_press_tx(|state: &mut AppState, tx| {
        state.spaces_ui.menu_open = !state.spaces_ui.menu_open;
        if state.spaces_ui.menu_open {
            tx.focus_when_shown("space-actions-menu-item0", true);
        }
    });
    if !open {
        trigger = trigger.group_opacity(0.0, 1.0);
    }
    let menu = Menu::new("space-actions-menu")
        .trigger(trigger)
        .focus_return("space-actions")
        .placement(elaris_ui::Side::Right, elaris_ui::Align::Start)
        .open(open)
        .on_close(|state: &mut AppState| state.spaces_ui.menu_open = false)
        .item(
            MenuItem::new("Edit Space…").on_select_tx(move |state: &mut AppState, tx| {
                state.spaces_ui.menu_open = false;
                state.open_space_editor(Some(id), tx);
            }),
        )
        .separator()
        .item(
            MenuItem::new("New Folder").on_select_tx(|state: &mut AppState, tx| {
                state.spaces_ui.menu_open = false;
                state.new_empty_folder(crate::tab::TabSection::Regular, None, tx);
            }),
        )
        .item(
            MenuItem::new("New Space…")
                .disabled(!state.can_add_space())
                .on_select_tx(|state: &mut AppState, tx| {
                    state.spaces_ui.menu_open = false;
                    state.open_space_editor(None, tx);
                }),
        )
        .separator()
        .item(
            MenuItem::new("Delete Space…")
                .disabled(state.browser.spaces().len() == 1)
                .on_select_tx(move |state: &mut AppState, tx| {
                    state.spaces_ui.menu_open = false;
                    state.open_space_editor(Some(id), tx);
                    state.ask_delete_space();
                }),
        );
    Some(heading.child(menu.build(state, theme, layer)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_cells_fit_the_room_without_changing_the_roomy_dock() {
        assert_eq!(cell_width(4, 217.0), 14.0);
        assert_eq!(cell_width(6, 116.0), 14.0);
        assert_eq!(cell_width(16, 116.0), 7.0);
        for count in 1..=16 {
            for room in [0.0, 20.0, 90.0, 116.0, 217.0] {
                let width = cell_width(count, room);
                assert!((0.0..=theme::SPACE_DOT_PITCH).contains(&width));
                assert!(width * count as f32 <= room);
            }
        }
    }

    #[test]
    fn a_swipe_trades_light_between_the_open_cell_and_the_one_pulled_in() {
        assert_eq!(ink(1, 1, 3, 0.0), 1.0);
        assert_eq!(ink(2, 1, 3, 0.25), 0.25);
        assert_eq!(ink(1, 1, 3, 0.25), 0.75);
        assert_eq!(ink(0, 1, 3, -0.5), 0.5);
        assert_eq!(ink(0, 1, 3, 0.5), 0.0);
    }

    #[test]
    fn past_either_end_the_open_cell_stays_lit() {
        assert_eq!(ink(0, 0, 3, -0.4), 1.0);
        assert_eq!(ink(2, 2, 3, 0.4), 1.0);
    }
}
