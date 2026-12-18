// SPDX-License-Identifier: GPL-3.0-only

use elaris_core::appearance::AccentColor;
use elaris_ui::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::AppState;

fn appearance(width: f32, dark: bool) -> Runtime<AppState> {
    let state = AppState::new_in(
        &crate::profiles::ProfileShared::detached(),
        Some("elaris://settings/appearance"),
    );
    let mut ui = Runtime::new(state, crate::ui::view, (width, 1200.0), Env::new(dark, 1.0));
    ui.set_system_reduced_motion(true);
    for _ in 0..5 {
        ui.frame(0.016);
    }
    ui
}

fn rect(ui: &Runtime<AppState>, key: &str) -> [f32; 4] {
    ui.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
        .rect
}

fn click(ui: &mut Runtime<AppState>, key: &str) {
    let [x, y, w, h] = rect(ui, key);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    ui.frame(0.016);
    ui.frame(0.016);
}

fn press(ui: &mut Runtime<AppState>, key: Key) {
    ui.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    ui.frame(0.016);
}

#[test]
fn the_picker_shares_customize_state_but_not_the_accent() {
    let mut ui = appearance(1280.0, false);
    let opacity = ui.state.settings.background_opacity;
    click(&mut ui, "customize-square");
    let mixed = ui.state.settings.background_color.unwrap().hex();
    assert_eq!(ui.state.customize_color_input.text, mixed);
    click(&mut ui, "accent-colour-purple");
    press(&mut ui, Key::Right);
    assert_eq!(ui.state.settings.accent_color, AccentColor::Pink);
    click(&mut ui, "background-reset");
    assert!(ui.state.settings.background_color.is_none());
    assert!(ui.state.customize_color_input.text.is_empty());
    assert_eq!(ui.state.settings.accent_color, AccentColor::Pink);
    assert_eq!(ui.state.settings.background_opacity, opacity);
}

#[test]
fn narrow_picker_stacks_without_overflow_and_accepts_rgb() {
    let mut ui = appearance(640.0, true);
    let [left, _, width, _] = rect(&ui, "setting-window-colour");
    let [_, top, _, height] = rect(&ui, "customize-square");
    assert!(rect(&ui, "customize-hue")[1] >= top + height);
    for key in ["customize-square", "customize-hue", "customize-color-code"] {
        let [x, _, w, _] = rect(&ui, key);
        assert!(
            w > 0.0 && x >= left - 1.0 && x + w <= left + width + 1.0,
            "{key}"
        );
    }
    click(&mut ui, "settings-background-color-input");
    ui.paste("rgb(9, 80, 255)");
    ui.frame(0.016);
    assert_eq!(ui.state.settings.background_color.unwrap().hex(), "#0950ff");
    assert_eq!(ui.state.customize_color_input.text, "rgb(9, 80, 255)");
}

#[test]
fn material_slider_endpoints_preserve_the_inverse_tint() {
    let mut ui = appearance(1280.0, false);
    ui.update(|state, _| state.settings.glass_enabled = true);
    ui.frame(0.016);
    click(&mut ui, "transparency-slider");
    press(&mut ui, Key::End);
    assert_eq!(ui.state.settings.tint_opacity, 0);
    press(&mut ui, Key::Home);
    assert_eq!(ui.state.settings.tint_opacity, 100);
}

#[test]
fn the_colour_pickers_belong_to_the_custom_theme_and_other_themes_hide_them() {
    let mut ui = appearance(1280.0, false);
    assert!(ui.find("customize-square").is_some());
    click(&mut ui, "theme-midnight");
    assert_eq!(ui.state.settings.themes.default_id(), "midnight");
    assert!(ui.find("customize-square").is_none());
    assert!(ui.find("accent-colour-purple").is_none());
    click(&mut ui, "theme-elaris");
    assert!(ui.find("customize-square").is_some());
}
