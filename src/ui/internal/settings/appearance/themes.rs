// SPDX-License-Identifier: GPL-3.0-only

//! Themes: the presets and the user's own from `theme.toml`, as miniature windows. Picking one
//! changes the look of every space that hasn't chosen its own; a space chooses in its editor.

use elaris_core::theme::{ThemeInfo, ThemeSpec};
use elaris_ui::tok::space;
use elaris_ui::{El, col, el, row};
use elaris_ui_kit::{Button, ButtonVariant};

use super::super::row::{marked, setting};
use super::{THEME, THEME_FILE};
use crate::app::AppState;
use crate::ui::components::theme_tile::{self, Tile};
use crate::ui::internal::PageContext;
use crate::ui::theme;

/// Tiles in a row at the page's usual width, and when it is narrow.
const WIDE_COLUMNS: usize = 5;
const NARROW_COLUMNS: usize = 3;

pub(super) fn section(cx: &PageContext) -> El {
    let settings = &cx.state.settings;
    let themes = settings.themes.list();
    let columns = if cx.compact {
        NARROW_COLUMNS
    } else {
        WIDE_COLUMNS
    };
    let selected = settings.themes.default_id();
    let count = themes.len();
    let tiles: Vec<El> = themes
        .iter()
        .enumerate()
        .map(|(index, info)| {
            let spec = settings.themes.spec(&info.id).unwrap_or_default();
            tile(cx, info, &spec, selected == info.id, (index, count))
        })
        .collect();
    let mut grid = col()
        .key("theme-options")
        .role("radiogroup")
        .label("Theme")
        .focus_group()
        .w_full()
        .gap(theme::CUSTOMIZE_TILE_GAP);
    for chunk in tiles.chunks(columns) {
        let mut line = row().w_full().gap(theme::CUSTOMIZE_TILE_GAP);
        line = line.children(chunk.iter().cloned());
        // Short last rows keep their tiles the width of the rest.
        for _ in chunk.len()..columns {
            line = line.child(el().w(0.0).grow(1.0).padding(theme::SELECTED_BORDER));
        }
        grid = grid.child(line);
    }
    let chooser = col()
        .w_full()
        .gap(theme::PAGE_ROW_PADDING)
        .child(
            elaris_ui::text(THEME.description)
                .font(elaris_ui::tok::type_::BODY)
                .color(cx.theme.text_muted)
                .wrap(),
        )
        .child(grid);
    let open = Button::new("Edit")
        .variant(ButtonVariant::Neutral)
        .on_press(|state: &mut AppState| state.open_theme_file())
        .build(&cx.kit)
        .key("theme-file-open");
    let reload = Button::new("Reload")
        .variant(ButtonVariant::GhostMuted)
        .on_press(|state: &mut AppState| state.reload_configuration())
        .build(&cx.kit)
        .key("theme-file-reload");
    // Your own colours are the Custom theme, so the pickers appear with it and nowhere else.
    let mut rows = vec![marked(cx, THEME.key(), chooser)];
    if super::custom_theme(cx.state) {
        rows.extend(super::background::rows(cx));
    }
    rows.push(setting(
        cx,
        &THEME_FILE,
        row().gap(space::S2).child(open).child(reload),
    ));
    super::section("Theme", cx.theme, rows)
}

fn tile(
    cx: &PageContext,
    info: &ThemeInfo,
    spec: &ThemeSpec,
    selected: bool,
    position: (usize, usize),
) -> El {
    let mut tile_spec = Tile::of(info, spec, selected);
    tile_spec.position = position;
    let id = info.id.clone();
    theme_tile::tile(tile_spec, &cx.state.settings, cx.theme)
        .w(0.0)
        .grow(1.0)
        .on_press_tx(theme_tile::pick_default(id))
}
