// SPDX-License-Identifier: GPL-3.0-only

//! Themes across the window and its spaces: which look the interface follows, how the choice is
//! saved to `theme.toml`, and when a Settings change takes the look back from a theme.

use super::*;
use elaris_core::theme::{Field, Mode, file};

fn with_theme_file(state: &mut AppState) -> std::path::PathBuf {
    let dir = tempfile::tempdir().unwrap().keep();
    state.config_file = Some(dir.join("config.toml"));
    file::path_beside(&dir.join("config.toml"))
}

#[test]
fn a_space_without_a_theme_follows_the_default_and_one_with_a_theme_replaces_it() {
    let mut state = AppState::new(Some("home.example"));
    with_theme_file(&mut state);
    state.set_default_theme("midnight");
    assert_eq!(state.look().mode, Mode::Dark);

    let first = state.browser.active_space();
    let reading = state.browser.create_space("Reading", None, None).unwrap();
    state.browser.set_space_theme(reading, Some("paper".into()));
    assert_eq!(
        state.look().mode,
        Mode::Dark,
        "the first space is on the default"
    );
    state.browser.focus_space(reading);
    assert_eq!(state.look().mode, Mode::Light);
    assert_eq!(state.active_look(), state.look());

    // A theme that has since gone leaves its space on the default, not broken.
    state
        .browser
        .set_space_theme(reading, Some("deleted".into()));
    assert_eq!(state.look().mode, Mode::Dark);
    state.browser.focus_space(first);
    assert_eq!(state.look().mode, Mode::Dark);
}

#[test]
fn mid_swipe_the_interface_follows_the_space_nearest_the_middle() {
    let mut state = AppState::new(Some("home.example"));
    with_theme_file(&mut state);
    let first = state.browser.active_space();
    let second = state.browser.create_space("Night", None, None).unwrap();
    state.browser.set_space_theme(first, Some("snow".into()));
    state
        .browser
        .set_space_theme(second, Some("graphite".into()));
    state.browser.focus_space(first);
    state.spaces_ui.set_position_for_capture(0.3);
    assert_eq!(state.look().mode, Mode::Light);
    state.spaces_ui.set_position_for_capture(0.7);
    assert_eq!(state.look().mode, Mode::Dark);
    assert_eq!(
        state.active_look().mode,
        Mode::Light,
        "the window material waits for the switch"
    );
}

#[test]
fn the_backdrop_layers_only_exist_when_spaces_differ() {
    let mut state = AppState::new(Some("home.example"));
    with_theme_file(&mut state);
    let first = state.browser.active_space();
    let second = state.browser.create_space("Night", None, None).unwrap();
    let layers = |state: &AppState| crate::ui::space_backdrop(state, false);
    assert!(
        layers(&state).is_empty(),
        "alike spaces share the window's own layer"
    );
    state
        .browser
        .set_space_theme(second, Some("midnight".into()));
    state.browser.focus_space(first);
    assert_eq!(layers(&state).len(), 2);
    // The default theme applied to every space is not a difference between them.
    state.browser.set_space_theme(second, None);
    state.set_default_theme("aurora");
    assert!(layers(&state).is_empty());
}

#[test]
fn picking_a_default_theme_writes_theme_toml_and_keeps_the_users_comments() {
    let mut state = AppState::new(Some("home.example"));
    let path = with_theme_file(&mut state);
    std::fs::write(
        &path,
        "# my notes\ndefault = \"elaris\"\n[themes.mine]\nmode = \"dark\"\n",
    )
    .unwrap();
    state.set_default_theme("mine");
    // Not known to this state's settings, so nothing changes.
    assert_eq!(state.settings.themes.default_id(), "elaris");
    let (book, _) = file::load_or_create(&path);
    state.settings.themes = book;
    state.set_default_theme("mine");
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(
        written.contains("# my notes") && written.contains("default = \"mine\""),
        "{written}"
    );
    assert_eq!(state.settings.themes.default_id(), "mine");
}

#[test]
fn changing_a_setting_the_theme_decides_hands_the_look_back_to_settings() {
    let mut state = AppState::new(Some("home.example"));
    let path = with_theme_file(&mut state);
    state.set_default_theme("midnight");
    assert!(state.settings.themes.effective(None).sets(Field::Tint));
    state.set_tint_opacity(77);
    assert_eq!(state.settings.themes.default_id(), "elaris");
    assert_eq!(state.look().tint_opacity, 77);
    assert_eq!(file::load_or_create(&path).0.default_id(), "elaris");

    // A setting the theme leaves alone doesn't cost the user their theme.
    state.set_default_theme("paper");
    assert!(
        !state
            .settings
            .themes
            .effective(None)
            .sets(Field::GlassStyle)
    );
    #[cfg(not(elaris_ui = "linux"))]
    {
        state.set_glass_style(elaris_core::appearance::GlassStyle::Liquid);
        assert_eq!(state.settings.themes.default_id(), "paper");
    }
}

#[test]
fn a_space_editor_saves_the_chosen_theme_and_a_new_space_gets_it_too() {
    let mut state = AppState::new(Some("home.example"));
    with_theme_file(&mut state);
    let first = state.browser.active_space();
    let mut ui = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (900.0, 700.0),
        elaris_ui::Env::new(true, 1.0),
    );
    ui.update(|state, tx| state.open_space_editor(Some(first), tx));
    ui.frame(0.016);
    ui.update(|state, _| state.pick_space_theme(Some("nord".into())));
    ui.update(|state, tx| state.save_space_editor(tx));
    assert_eq!(
        ui.state
            .browser
            .spaces()
            .get(first)
            .unwrap()
            .theme
            .as_deref(),
        Some("nord")
    );
    ui.update(|state, tx| state.open_space_editor(None, tx));
    ui.update(|state, _| {
        state.spaces_ui.editor.as_mut().unwrap().name = elaris_ui::TextEdit::new("Fresh");
        state.pick_space_theme(Some("rose".into()));
    });
    ui.update(|state, tx| state.save_space_editor(tx));
    let fresh = ui.state.browser.active_space();
    assert_ne!(fresh, first);
    assert_eq!(
        ui.state
            .browser
            .spaces()
            .get(fresh)
            .unwrap()
            .theme
            .as_deref(),
        Some("rose")
    );
}

#[test]
#[cfg(windows)]
fn acrylic_requires_an_active_backdrop_and_allows_reduced_transparency() {
    let mut state = AppState::new(Some("home.example"));
    state.settings.glass_enabled = true;
    let mut ui = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (900.0, 700.0),
        elaris_ui::Env::new(false, 1.0),
    );
    let solid = |ui: &elaris_ui::Runtime<AppState>| {
        ui.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("window-solid"))
            .unwrap()
            .opacity
    };
    ui.set_window_backdrop_supported(elaris_ui::WindowBackdrop::Acrylic, true);
    ui.frame(0.016);
    assert_eq!(solid(&ui), 1.0);
    ui.set_window_backdrop(elaris_ui::WindowBackdrop::Acrylic);
    for _ in 0..30 {
        ui.frame(0.016);
    }
    assert_eq!(solid(&ui), 0.0);
    ui.set_system_reduced_transparency(true);
    ui.frame(0.016);
    assert_eq!(solid(&ui), 1.0);
}

#[test]
fn toggling_glass_never_leaves_the_window_without_a_backing() {
    let mut state = AppState::new(Some("home.example"));
    state.settings.glass_enabled = true;
    let mut ui = elaris_ui::Runtime::new(
        state,
        crate::ui::view,
        (900.0, 700.0),
        elaris_ui::Env::new(true, 1.0),
    );
    // This exercises the glass transition on a compositor that supports blur.
    ui.set_window_backdrop_supported(elaris_ui::WindowBackdrop::Blur, true);
    let floor = |ui: &elaris_ui::Runtime<AppState>| {
        ui.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("window-solid"))
            .expect("the backing layer is always mounted")
            .opacity
    };
    for _ in 0..30 {
        ui.frame(0.016);
    }
    assert_eq!(
        floor(&ui),
        0.0,
        "glass shows the desktop through the window"
    );
    // Off: the material goes in this frame, so the backing must already be whole in it.
    ui.update(|state, tx| {
        state.set_glass_enabled(false);
        tx.animated();
    });
    ui.frame(0.016);
    assert!(floor(&ui) > 0.99, "{}", floor(&ui));
    // On: the backing leaves gradually, behind the arriving glass.
    ui.update(|state, tx| {
        state.set_glass_enabled(true);
        tx.animated();
    });
    ui.frame(0.016);
    let first = floor(&ui);
    assert!(first > 0.3 && first < 1.0, "{first}");
    for _ in 0..60 {
        ui.frame(0.016);
    }
    assert_eq!(floor(&ui), 0.0);
}
