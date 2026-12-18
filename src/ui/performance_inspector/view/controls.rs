// SPDX-License-Identifier: GPL-3.0-only

//! Window selection and capture controls.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, col, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Kit, Select, SelectAppearance};

use crate::ui::performance_inspector::{self as inspector, State};
use crate::ui::theme::Theme;

pub(super) fn header(state: &State, theme: &Theme, kit: &Kit, overlays: &mut Vec<El>) -> El {
    let title = col()
        .gap(2.0)
        .child(
            text("Performance Inspector")
                .font(type_::TITLE)
                .color(theme.text),
        )
        .child(
            text(recorder_status(state))
                .font(type_::LABEL)
                .color(theme.text_muted),
        );
    let mut head = col()
        .key("performance-inspector-header")
        .w_full()
        .gap(space::S3)
        .padding(space::S6)
        .border_sides([0.0, 0.0, 0.5, 0.0], theme.separator)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .gap(space::S3)
                .child(title)
                .child(window_selector(state, kit, overlays)),
        )
        .child(recorder_controls(state, kit));
    if let Some(status) = &state.status {
        head = head.child(
            text(status)
                .font(type_::LABEL)
                .color(theme.text_muted)
                .role("status"),
        );
    }
    head
}

fn recorder_status(state: &State) -> &'static str {
    match state.selected_browser() {
        Some(browser) if browser.enabled && browser.paused => "Recording paused",
        Some(browser) if browser.enabled => "Recording",
        Some(_) => "Recording stopped",
        None => "No browser window available",
    }
}

fn window_selector(state: &State, kit: &Kit, overlays: &mut Vec<El>) -> El {
    let options = state
        .browsers
        .iter()
        .map(|browser| browser.label.as_str())
        .collect::<Vec<_>>();
    let current = state
        .selected_browser()
        .map(|browser| browser.label.as_str());
    Select::new("performance-window", &options)
        .label("Inspected browser window")
        .placeholder("No browser windows")
        .current(current)
        .appearance(SelectAppearance::Field)
        .width(190.0)
        .open(state.window_selector_open)
        .on_toggle(|state: &mut State| state.window_selector_open = !state.window_selector_open)
        .on_close(|state: &mut State| state.window_selector_open = false)
        .on_choose(|state: &mut State, value: &str, _| {
            state.select_browser(value);
            state.window_selector_open = false;
        })
        .build(kit, overlays)
}

fn recorder_controls(state: &State, kit: &Kit) -> El {
    let browser = state.selected_browser();
    let enabled = browser.is_some_and(|browser| browser.enabled);
    let paused = enabled && browser.is_some_and(|browser| browser.paused);
    let capture = if enabled {
        Button::new("Stop recording")
            .variant(ButtonVariant::Neutral)
            .on_press(inspector::stop_capture)
    } else {
        Button::new("Start recording")
            .variant(ButtonVariant::Submit)
            .disabled(browser.is_none())
            .on_press(inspector::start_capture)
    };
    let pause = if paused {
        Button::new("Resume capture").on_press(inspector::resume_capture)
    } else {
        Button::new("Pause capture")
            .disabled(!enabled)
            .on_press(inspector::pause_capture)
    }
    .variant(ButtonVariant::GhostMuted);
    let display = Button::new(if state.display_updates_paused {
        "Resume display"
    } else {
        "Pause display"
    })
    .variant(ButtonVariant::GhostMuted)
    .pressed(state.display_updates_paused)
    .on_press_tx(inspector::toggle_display_updates);
    let clear = Button::new("Clear")
        .variant(ButtonVariant::GhostMuted)
        .disabled(browser.is_none())
        .on_press(inspector::clear_capture);
    let export = Button::new("Export…")
        .variant(ButtonVariant::GhostMuted)
        .disabled(browser.is_none())
        .on_press_tx(inspector::export);

    row()
        .w_full()
        .center_y()
        .gap(space::S2)
        .children([capture, pause, display, clear, export].map(|button| button.build(kit)))
}
