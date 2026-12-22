// SPDX-License-Identifier: GPL-3.0-only

//! Spaces in the sidebar: the dock of space icons, which sits in the bottom toolbar row where
//! Customize Toolbar can move it, and the pager that carries the tab list aside as a swipe pulls
//! it and brings the next space's tabs in beside it.

use elaris_session::spaces::{Space, SpaceId};
use elaris_ui::{Anim, El, Spring, col, el, icon, row};

use crate::app::AppState;
use crate::ui::components::controls;
use crate::ui::icons;
use crate::ui::spaces;
use crate::ui::theme::{self, Theme};

/// The key of the dock, which the editor popover opens above when it creates a space.
pub(crate) const DOCK: &str = "space-dock";

pub(crate) fn tab_key(id: SpaceId) -> String {
    format!("space-tab-{}", id.raw())
}

/// How wide each of `count` cells is in `room`, the one at `open` being the space on screen.
/// Every cell shares the room evenly, in half points and up to `SPACE_CELL_MAX`; below
/// `SPACE_CELL_OPEN` the open one keeps that width and the others split the rest.
pub(crate) fn cell_widths(count: usize, open: usize, room: f32) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    let room = room.max(0.0);
    let even = ((room / count as f32 * 2.0).floor() / 2.0).min(theme::SPACE_CELL_MAX);
    if count == 1 || even >= theme::SPACE_CELL_OPEN {
        return vec![even; count];
    }
    let rest = ((room - theme::SPACE_CELL_OPEN) / (count - 1) as f32 * 2.0).floor() / 2.0;
    let rest = rest.max(theme::SPACE_DOT_SQUEEZED);
    (0..count)
        .map(|at| {
            if at == open {
                theme::SPACE_CELL_OPEN
            } else {
                rest
            }
        })
        .collect()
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

/// The row of space icons with a button that makes another. Absent where spaces are.
pub(crate) fn dock(state: &AppState, theme: &Theme) -> Option<El> {
    if !state.has_spaces() {
        return None;
    }
    let spaces = state.browser.spaces();
    let reduced = state.reduced_motion();
    let open = spaces.index_of(state.browser.active_space()).unwrap_or(0);
    let ui = &state.spaces_ui;
    // The dock keeps the middle of the bottom row, and a crowded one squeezes instead of
    // crowding the buttons beside it. The New Space button at its end takes its share first.
    let room = (crate::ui::toolbar::dock_room(state) - theme::ICON_BUTTON).max(0.0);
    let widths = cell_widths(spaces.len(), open, room);
    let squeezed = widths.first().is_some_and(|first| {
        widths.len() > 1
            && widths
                .iter()
                .any(|width| (width - first).abs() > f32::EPSILON)
    });
    let motion = if ui.swiping() || reduced {
        Spring::NONE
    } else {
        theme::SPACE_SETTLE
    };
    let mut dock = row()
        .key(DOCK)
        .role("radiogroup")
        .label("Spaces")
        .focus_group()
        .directional_focus()
        .h(theme::ICON_BUTTON)
        .center_y();
    for (at, (entry, width)) in spaces.all().iter().zip(widths).enumerate() {
        let id = entry.id;
        let lit = ink(at, open, spaces.len(), ui.position);
        dock = dock.child(
            el().key(tab_key(id))
                .role("radio")
                .label(entry.name.clone())
                .help(entry.name.clone())
                .checked(at == open)
                .focus_selected(at == open)
                .position_in_set(at + 1, spaces.len())
                .focusable(true)
                .w(width)
                .h(theme::ICON_BUTTON)
                .radius(theme::ICON_BUTTON_RADIUS)
                .center()
                .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
                .continuous_corners()
                // Keep the active space legible even when two spaces use the same accent.
                // A squeezed dock shows dots, which a fill would only crowd.
                .fill(if squeezed || spaces.len() == 1 {
                    elaris_ui::Color::TRANSPARENT
                } else {
                    theme.address_field.alpha(theme.address_field.a * lit)
                })
                .hover(if squeezed {
                    elaris_ui::Color::TRANSPARENT
                } else {
                    theme.hover
                })
                .press(theme.press)
                .on_press_tx(move |state: &mut AppState, tx| state.switch_space(id, tx))
                .on_double_press_tx(move |state: &mut AppState, tx| {
                    state.open_space_editor(Some(id), tx);
                })
                .on_secondary_press(move |state: &mut AppState, _, tx| {
                    state.open_space_editor(Some(id), tx);
                })
                .child(mark(entry, at, squeezed && at != open, lit, motion)),
        );
    }
    // Keep creation discoverable for touch and pointer users. Swiping past the last space is a
    // shortcut, while this button remains available when a trackpad gesture is not practical.
    let new_space = controls::icon_button(
        "space-dock-new",
        "New Space",
        &icons::PLUS,
        theme::ICON_BUTTON,
        theme,
    )
    .disabled(!spaces.can_create())
    .on_press_tx(|state: &mut AppState, tx| state.open_space_editor(None, tx));
    dock = dock.child(new_space);
    Some(dock)
}

/// What a cell draws: the space's icon, or a dot when it has none or the dock is squeezed, in its
/// own colour and dimmed until it is the one on screen.
fn mark(space: &Space, ordinal: usize, dot: bool, lit: f32, motion: Spring) -> El {
    let look = spaces::look_of(space, ordinal);
    let color = theme::accent_color(look.accent);
    let opacity = theme::SPACE_DIM_OPACITY + (1.0 - theme::SPACE_DIM_OPACITY) * lit;
    let mark = match look.icon {
        Some(glyph) if !dot => icon(glyph, theme::SPACE_ICON).color(color),
        _ => {
            let size = if dot {
                theme::SPACE_DOT_SQUEEZED
            } else {
                theme::SPACE_DOT
            };
            el().size(size, size).radius(size / 2.0).fill(color)
        }
    };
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

/// One layer of tint per coloured space across the whole window, each as opaque as the space is
/// near the one on screen, so a swipe crossfades the window's colour with the fingers and a
/// switch with a spring. Layers stay mounted, and fade, rather than appearing.
pub(crate) fn tint(state: &AppState) -> Vec<El> {
    if !state.has_spaces() {
        return Vec::new();
    }
    let spaces = state.browser.spaces();
    let ui = &state.spaces_ui;
    let reduced = state.reduced_motion();
    let shown = spaces.index_of(state.browser.active_space()).unwrap_or(0) as f32 + ui.position;
    let motion = if ui.swiping() || reduced {
        Spring::NONE
    } else {
        theme::SPACE_SETTLE
    };
    // Preview in the same full-window layer, keeping its identity through creation.
    let draft = state
        .spaces_ui
        .editor
        .as_ref()
        .filter(|editor| editor.target.is_none())
        .and_then(|editor| {
            Some((
                spaces.next_id()?,
                spaces::tint_color(editor.color.as_deref())?,
            ))
        });
    spaces
        .all()
        .iter()
        .enumerate()
        .filter_map(|(at, space)| {
            let near = if draft.is_some() {
                0.0
            } else {
                (1.0 - (at as f32 - shown).abs()).max(0.0)
            };
            Some((space.id, spaces::tint_color(space.color.as_deref())?, near))
        })
        .chain(draft.map(|(id, color)| (id, color, 1.0)))
        .map(|(id, color, opacity)| {
            el().key(format!("space-tint-{}", id.raw()))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .gradient(
                    color.alpha(theme::SPACE_TINT_TOP),
                    color.alpha(theme::SPACE_TINT_BOTTOM),
                )
                .opacity(opacity)
                .opacity_motion(motion)
                .inert()
                .a11y_hidden()
        })
        .collect()
}

/// The window's colour in every space, one full-window layer each, as opaque as the space is
/// near the one on screen, so a swipe crossfades the backdrop with the fingers and a switch
/// settles with a spring. Empty when no space looks different from another, and the window
/// draws one layer of its own.
pub(crate) fn backdrop(state: &AppState, system_dark: bool) -> Vec<El> {
    if !state.has_spaces() {
        return Vec::new();
    }
    let spaces = state.browser.spaces();
    let themes = &state.settings.themes;
    let identity = |space: &Space| {
        space
            .theme
            .as_deref()
            .filter(|id| themes.contains(id))
            .unwrap_or_else(|| themes.default_id())
            .to_owned()
    };
    let first = spaces.all().first().map(identity);
    if spaces
        .all()
        .iter()
        .all(|space| Some(identity(space)) == first)
    {
        return Vec::new();
    }
    let ui = &state.spaces_ui;
    let shown = spaces.index_of(state.browser.active_space()).unwrap_or(0) as f32 + ui.position;
    let motion = if ui.swiping() || state.reduced_motion() {
        Spring::NONE
    } else {
        theme::SPACE_SETTLE
    };
    spaces
        .all()
        .iter()
        .enumerate()
        .map(|(at, space)| {
            let near = (1.0 - (at as f32 - shown).abs()).max(0.0);
            let look = state.settings.look(space.theme.as_deref());
            let theme = theme::for_look(&look, system_dark);
            crate::ui::window::tint_layer(
                format!("space-backdrop-{}", space.id.raw()),
                &theme,
                true,
            )
            .opacity(near)
            .opacity_motion(motion)
        })
        .collect()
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

/// The spring spaces settle and fade on, or none under reduced motion.
pub(crate) fn settle(state: &AppState) -> Spring {
    if state.reduced_motion() {
        Spring::NONE
    } else {
        theme::SPACE_SETTLE
    }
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
    let mut beside = vec![];
    for id in [state.neighbour_space(ui.ghost), ui.trail]
        .into_iter()
        .flatten()
    {
        if id != active && !beside.contains(&id) {
            beside.push(id);
        }
    }
    for id in beside {
        strip = strip.child(page(id, super::tabs::ghost_page(state, theme, id)));
    }
    strip
}

pub(super) fn active_color(state: &AppState, theme: &Theme) -> elaris_ui::Color {
    let spaces = state.browser.spaces();
    let id = state.browser.active_space();
    let Some(ordinal) = spaces.index_of(id) else {
        return theme.accent;
    };
    theme::accent_color(spaces::look_of(&spaces.all()[ordinal], ordinal).accent)
}

/// The space heading stays above the favourites and the scrolling tab list.
pub(super) fn heading(
    state: &AppState,
    theme: &Theme,
    clear: Option<El>,
    overlays: &mut Vec<El>,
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
    let id = state.browser.active_space();
    let space = state.browser.spaces().get(id)?;
    let ordinal = state.browser.spaces().index_of(id)?;
    let look = spaces::look_of(space, ordinal);
    let heading = row()
        .key(format!("space-heading-{}", id.raw()))
        .w_full()
        .h(theme::ROW_HEIGHT)
        .pl(theme::ROW_PADDING)
        .gap(theme::ROW_GAP)
        .center_y()
        .child(
            icon(look.icon.unwrap_or(&icons::SPACES), theme::ICON)
                .color(theme::accent_color(look.accent))
                .a11y_hidden(),
        )
        .child(
            text(space.name.clone())
                .font(type_::TITLE)
                .color(theme.text)
                .single_line()
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(clear);
    let open = state.spaces_ui.menu_open;
    let trigger = controls::icon_button(
        "space-actions",
        "Space options",
        &icons::CHEVRON_DOWN,
        theme::ICON_BUTTON,
        theme,
    )
    .on_press_tx(|state: &mut AppState, tx| {
        state.spaces_ui.menu_open = !state.spaces_ui.menu_open;
        if state.spaces_ui.menu_open {
            tx.focus_when_shown("space-actions-menu-item0", true);
        }
    });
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
                .disabled(!state.browser.spaces().can_create())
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
    Some(heading.child(menu.build(state, theme, overlays)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_roomy_dock_gives_every_cell_a_full_share() {
        assert_eq!(cell_widths(4, 0, 217.0), vec![34.0; 4]);
    }

    #[test]
    fn a_dock_that_just_fits_shares_the_room_evenly() {
        assert_eq!(cell_widths(6, 0, 150.0), vec![25.0; 6]);
    }

    #[test]
    fn a_crowded_dock_keeps_the_open_cell_and_squeezes_the_rest() {
        let widths = cell_widths(12, 3, 217.0);
        assert_eq!(widths[3], theme::SPACE_CELL_OPEN);
        assert_eq!(widths[0], 17.5);
        assert!(widths.iter().sum::<f32>() <= 217.0);
    }

    #[test]
    fn no_cell_shrinks_under_a_dot() {
        assert!(
            cell_widths(16, 0, 20.0)
                .iter()
                .skip(1)
                .all(|w| *w >= theme::SPACE_DOT_SQUEEZED)
        );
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
