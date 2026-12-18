// SPDX-License-Identifier: GPL-3.0-only

//! Shared draft fields for the sidebar creator and the modal editor. The
//! caller chooses the menu host and the surrounding focus and error policy.

use crate::app::{AppState, space_actions::SpaceEditor};
use crate::ui::components::theme_tile::{self, Tile};
use crate::ui::components::{identity, menu::Dropdown, widgets};
use crate::ui::theme::Theme;
use elaris_core::address::SearchEngine;
use elaris_core::theme::{ThemeInfo, ThemeSpec};
use elaris_session::spaces::{Space, SpaceId};
use elaris_ui::El;

pub(super) fn preview(editor: &SpaceEditor, id: SpaceId) -> Space {
    let name = editor.name.text.trim();
    Space {
        id,
        name: if name.is_empty() {
            "New Space".into()
        } else {
            name.into()
        },
        color: editor.color.clone(),
        icon: editor.icon.clone(),
        search_engine: None,
        theme: editor.theme.clone(),
    }
}

pub(super) fn name(theme: &Theme, editor: &SpaceEditor) -> El {
    widgets::search_editor(theme, &editor.name, "space-name", "Space name", |state| {
        &mut state
            .spaces_ui
            .editor
            .as_mut()
            .expect("the field is only built while the editor is open")
            .name
    })
    .on_submit(|state: &mut AppState, tx| state.save_space_editor(tx))
    .autofocus()
}

pub(super) fn appearance(
    label: &str,
    look: &identity::Resolved,
    theme: &Theme,
    reduced: bool,
    room: Option<f32>,
) -> El {
    identity::pickers(
        identity::Subject {
            prefix: "space-look",
            label,
            accent: look.accent,
            icon: look.icon,
            room,
        },
        theme,
        reduced,
        |state, token| {
            if let Some(editor) = state.spaces_ui.editor.as_mut() {
                editor.color = Some(token.into());
            }
        },
        |state, token| {
            if let Some(editor) = state.spaces_ui.editor.as_mut() {
                editor.icon = Some(token.into());
            }
        },
    )
}

/// How wide a theme tile is in the space editor, and the height of its preview.
const THEME_TILE_WIDTH: f32 = 76.0;
const THEME_TILE_PREVIEW: f32 = 34.0;

/// Tiles for the themes a space can be drawn in, led by "Default" for following the window's
/// default theme. Each shows the colours the space would have.
pub(super) fn theme_picker(state: &AppState, theme: &Theme) -> El {
    let settings = &state.settings;
    let chosen = state
        .spaces_ui
        .editor
        .as_ref()
        .and_then(|editor| editor.theme.clone())
        .filter(|id| settings.themes.contains(id));
    let themes = settings.themes.list();
    let count = themes.len() + 1;
    let default = ThemeInfo {
        id: "default".into(),
        name: "Default".into(),
        description: "Follows the window\u{2019}s theme.".into(),
        builtin: true,
    };
    let default_spec = settings.themes.effective(None);
    let tile = |position: usize, info: &ThemeInfo, spec: &ThemeSpec, id: Option<String>| {
        let mut tile = Tile::of(info, spec, chosen == id);
        tile.key = format!("space-theme-{}", info.id);
        tile.position = (position, count);
        tile.height = THEME_TILE_PREVIEW;
        theme_tile::tile(tile, settings, theme)
            .w(THEME_TILE_WIDTH)
            .on_press(move |state: &mut AppState| state.pick_space_theme(id.clone()))
    };
    let mut tiles = vec![tile(0, &default, &default_spec, None)];
    tiles.extend(themes.iter().enumerate().map(|(index, info)| {
        let spec = settings.themes.spec(&info.id).unwrap_or_default();
        tile(index + 1, info, &spec, Some(info.id.clone()))
    }));
    elaris_ui::row()
        .key("space-theme-options")
        .role("radiogroup")
        .label("Space theme")
        .focus_group()
        .w_full()
        .flex_wrap()
        .gap(elaris_ui::tok::space::S1)
        .children(tiles)
}

/// The dropdown of providers, led by "Default" for following the browser's own choice.
pub(super) fn engine_picker(
    state: &AppState,
    theme: &Theme,
    width: f32,
    platform_popup: bool,
    overlays: &mut Vec<El>,
) -> El {
    let settings = &state.settings;
    let custom = &settings.custom_search_engines;
    let current = state
        .spaces_ui
        .editor
        .as_ref()
        .and_then(|editor| editor.engine.clone());
    let mut options = vec![(
        None,
        format!(
            "Default ({})",
            settings.search_engine_label(settings.search_engine)
        ),
    )];
    options.extend(SearchEngine::all(custom).map(|engine| {
        (
            Some(engine.config_key(custom).to_owned()),
            settings.search_engine_label(engine).to_owned(),
        )
    }));
    let picker = Dropdown::new(AppState::SPACE_SEARCH_ENGINE_PICKER, "Search engine")
        .width(width)
        .options(options)
        .current(current)
        .on_choose(AppState::pick_space_engine);
    if platform_popup {
        picker.build_platform_popup(state, theme)
    } else {
        picker.build(state, theme, overlays)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;
    use elaris_ui::{Cx, Env, PopupEntry, Runtime, el};

    fn platform_picker(state: &AppState, _: &mut Cx<AppState>) -> El {
        if state.spaces_ui.editor.is_none() {
            return el();
        }
        engine_picker(
            state,
            &theme::for_settings(&state.settings, false),
            250.0,
            true,
            &mut Vec::new(),
        )
    }

    #[test]
    fn the_platform_engine_picker_queues_at_the_field_and_ignores_results_after_close() {
        let state = AppState::new(Some("elaris://newtab"));
        let mut window = Runtime::new(state, platform_picker, (400.0, 300.0), Env::default());
        let first = window.state.browser.active_space();
        window.update(|state, tx| state.open_space_editor(Some(first), tx));
        window.frame(0.0);
        let open = |window: &mut Runtime<AppState>| {
            let (x, y) = window.find("space-search-engine-field").unwrap();
            window.pointer_down(x, y);
            window.pointer_up(x, y);
            window.frame(0.016);
            let menu = window
                .popup_menu()
                .expect("AppKit receives a platform popup request");
            assert!(matches!(&menu.entries()[0], PopupEntry::Item(item) if item.is_checked()));
            assert_eq!(
                window.state.open_dropdown,
                Some(AppState::SPACE_SEARCH_ENGINE_PICKER)
            );
            assert!(window.presented("space-search-engine-menu").is_none());
        };
        open(&mut window);
        window.resolve_popup(None).unwrap();
        window.frame(0.016);
        assert!(window.state.open_dropdown.is_none());
        assert!(window.state.spaces_ui.editor.is_some());

        open(&mut window);
        window.resolve_popup(Some("1")).unwrap();
        window.frame(0.016);
        assert!(
            window
                .state
                .spaces_ui
                .editor
                .as_ref()
                .unwrap()
                .engine
                .is_some()
        );

        // Restore the default to open once more, then replace the editor before the host replies.
        window.update(|state, _| state.pick_space_engine(None));
        window.frame(0.016);
        open(&mut window);
        window.update(|state, tx| {
            state.close_space_editor();
            state.open_space_editor(Some(first), tx);
            // New owner, same stable key, before the first platform answer is processed.
            state.open_keyed_dropdown(AppState::SPACE_SEARCH_ENGINE_PICKER);
        });
        window.resolve_popup(Some("1")).unwrap();
        window.frame(0.016);
        assert!(
            window
                .state
                .spaces_ui
                .editor
                .as_ref()
                .unwrap()
                .engine
                .is_none()
        );
        assert_eq!(
            window.state.open_dropdown,
            Some(AppState::SPACE_SEARCH_ENGINE_PICKER)
        );
    }
}
