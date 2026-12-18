// SPDX-License-Identifier: GPL-3.0-only

//! A theme drawn in miniature: its window colour (and fade), a tab and its accent, with the
//! name beneath. Settings and the space editor choose themes by these tiles, so what a person
//! picks is what they will see.

use elaris_core::settings::Settings;
use elaris_core::theme::{Look, ThemeInfo, ThemeSpec};
use elaris_ui::tok::{space, type_};
use elaris_ui::{Color, El, Tx, col, el, row, text};

use crate::app::AppState;
use crate::ui::theme::{self, Theme};

/// How a tile is laid out.
pub(crate) struct Tile<'a> {
    pub(crate) key: String,
    pub(crate) name: &'a str,
    pub(crate) description: &'a str,
    pub(crate) spec: &'a ThemeSpec,
    pub(crate) selected: bool,
    pub(crate) position: (usize, usize),
    /// The preview's height in points.
    pub(crate) height: f32,
}

impl<'a> Tile<'a> {
    pub(crate) fn of(info: &'a ThemeInfo, spec: &'a ThemeSpec, selected: bool) -> Self {
        Self {
            key: format!("theme-{}", info.id),
            name: &info.name,
            description: &info.description,
            spec,
            selected,
            position: (0, 1),
            height: theme::THEME_TILE_HEIGHT,
        }
    }
}

/// The tile as a radio button; the caller adds its width and `on_press`.
pub(crate) fn tile(tile: Tile, settings: &Settings, theme: &Theme) -> El {
    let Tile {
        key,
        name,
        description,
        spec,
        selected,
        position: (index, count),
        height,
    } = tile;
    let preview_theme = theme::for_look(&Look::new(settings, spec), theme.dark);
    let opaque = |color: Color| color.alpha(1.0);
    let window = opaque(preview_theme.window);
    let mut preview = el()
        .w_full()
        .h(height)
        .radius(theme::FIELD_RADIUS)
        .continuous_corners()
        .border(1.0, theme.control_border.alpha(0.35))
        .px(space::S2)
        .center_y()
        .gap(space::S1)
        .a11y_hidden();
    preview = match preview_theme.window_to {
        Some(to) => preview.gradient(window, opaque(to)),
        None => preview.fill(window),
    };
    let preview = preview
        .child(
            el().w(0.0)
                .grow(1.0)
                .h(height * 0.3)
                .radius(height * 0.15)
                .fill(opaque(preview_theme.tab_active)),
        )
        .child(
            el().size(height * 0.22, height * 0.22)
                .radius(height * 0.11)
                .fill(preview_theme.accent),
        );
    el().key(key)
        .role("radio")
        .label(name)
        .description(description)
        .checked(selected)
        .position_in_set(index + 1, count)
        .focusable(true)
        .focus_selected(selected)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .padding(theme::SELECTED_BORDER)
        .radius(theme::FIELD_RADIUS + theme::SELECTED_BORDER)
        .continuous_corners()
        .border(
            theme::SELECTED_BORDER,
            if selected {
                theme.accent
            } else {
                Color::TRANSPARENT
            },
        )
        .hover(theme.hover)
        .press(theme.press)
        .child(
            col().w_full().gap(space::S1).child(preview).child(
                row().w_full().px(space::S1).child(
                    text(name)
                        .font(type_::LABEL)
                        .color(if selected {
                            theme.text
                        } else {
                            theme.text_muted
                        })
                        .single_line()
                        .a11y_hidden(),
                ),
            ),
        )
}

/// Picking a theme as the window's default, from Settings.
pub(crate) fn pick_default(id: String) -> impl Fn(&mut AppState, &mut Tx) + 'static {
    move |state, tx| {
        state.set_default_theme(&id);
        tx.animated();
    }
}
