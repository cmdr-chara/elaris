// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::engine::{Command, Engine, FakeEngine, ViewCommand};
use elaris::engine_api::FormPicker;

#[test]
fn six_week_calendar_fits_during_the_transition_to_full_size_controls() {
    let (mut ui, _engine) = picker(
        FormPicker::Date {
            input_type: "date".into(),
            value: "2026-03-15".into(),
            minimum: String::new(),
            maximum: String::new(),
        },
        false,
    );
    for height in [360., 420., 436., 452., 464., 520.] {
        ui.set_viewport((theme::WINDOW_MIN_SIZE.0, height), 1.0);
        ui.frame(0.0);
        ui.frame(1.0);
        ui.frame(0.0);
        let days = ui
            .elements()
            .into_iter()
            .filter(|e| {
                e.role == "button"
                    && !e.exiting
                    && e.label
                        .as_deref()
                        .is_some_and(|s| s.starts_with("2026-03-"))
            })
            .collect::<Vec<_>>();
        assert_eq!(days.len(), 31);
        for day in days {
            inside(day.rect, day.visible);
        }
    }
}

#[test]
fn mini_color_picker_has_full_size_targets_and_applies_the_chosen_swatch() {
    let (mut ui, fake) = picker(
        FormPicker::Color {
            value: "#fe1234".into(),
        },
        true,
    );
    let mut labels = Vec::new();
    for swatch in ui
        .elements()
        .into_iter()
        .filter(|e| e.role == "button" && e.label.as_deref().is_some_and(|s| s.starts_with('#')))
    {
        assert!(
            swatch.visible[2] >= 24.0 && swatch.visible[3] >= 24.0,
            "{:?}",
            swatch.visible
        );
        labels.push(swatch.label.unwrap());
    }
    assert_eq!(labels.len(), 12);
    let last = &labels[11];
    click(&mut ui, last);
    click(&mut ui, "Apply");
    assert!(fake.commands.try_iter().any(|command| matches!(command,
        Command::View(_, ViewCommand::ReplyToPicker { request_id: 11, response: Some(bytes) }) if bytes == last.as_bytes()
    )));
}

fn picker(request: FormPicker, mini: bool) -> (Runtime<AppState>, FakeEngine) {
    let mut state = AppState::new(Some("https://one.example/"));
    state.mini = mini;
    state.sidebar.collapsed = mini;
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    let tab = state.browser.active_tab().unwrap().id();
    let mut polled = crate::browser::Polled::default();
    polled.form_pickers.push((tab, Some((11, request))));
    crate::ui::form_picker::poll(&mut state, &mut polled, &mut Tx::default());
    let size = if mini {
        theme::MINI_WINDOW_MIN_SIZE
    } else {
        theme::WINDOW_MIN_SIZE
    };
    (scene(state, size), fake)
}

fn click(ui: &mut Runtime<AppState>, name: &str) {
    let [x, y, w, h] = button(ui, name);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    ui.frame(0.0);
    ui.frame(1.0);
}

#[test]
fn the_last_week_of_a_six_week_calendar_can_be_selected_and_applied() {
    for mini in [false, true] {
        let (mut ui, fake) = picker(
            FormPicker::Date {
                input_type: "date".into(),
                value: "2026-03-15".into(),
                minimum: String::new(),
                maximum: String::new(),
            },
            mini,
        );
        let dialog = ui.presented("page-form-picker-dialog").unwrap().0;
        for name in ["Clear", "Cancel", "Apply", "Previous month", "Next month"] {
            inside(button(&ui, name), dialog);
        }
        let day = ui
            .elements()
            .into_iter()
            .find(|e| e.label.as_deref() == Some("2026-03-01"))
            .unwrap();
        inside(day.rect, day.visible);
        let [x, y, w, h] = dialog;
        ui.wheel(x + w / 2.0, y + h / 2.0, -1000.0);
        ui.frame(0.0);
        ui.frame(1.0);
        ui.frame(0.0);
        let last = button(&ui, "2026-03-31");
        inside(last, dialog);
        assert!(last[1] + last[3] <= button(&ui, "Apply")[1]);
        click(&mut ui, "2026-03-31");
        click(&mut ui, "Apply");
        assert!(fake.commands.try_iter().any(|command| matches!(command,
            Command::View(_, ViewCommand::ReplyToPicker { request_id: 11, response: Some(bytes) }) if bytes == b"2026-03-31"
        )));
    }
}

#[test]
fn mini_color_picker_keeps_apply_and_cancel_visible() {
    let (ui, _) = picker(
        FormPicker::Color {
            value: "#fe1234".into(),
        },
        true,
    );
    let dialog = ui.presented("page-form-picker-dialog").unwrap().0;
    for name in ["Cancel", "Apply"] {
        inside(button(&ui, name), dialog);
    }
    let swatches: Vec<_> = ui
        .elements()
        .into_iter()
        .filter(|e| e.role == "button" && e.label.as_deref().is_some_and(|s| s.starts_with('#')))
        .collect();
    assert_eq!(swatches.len(), 12);
    for swatch in swatches {
        inside(swatch.rect, swatch.visible);
    }
}

#[test]
fn a_press_on_apply_does_not_submit_a_replacement_picker() {
    let color = |value: &str| FormPicker::Color {
        value: value.into(),
    };
    let (mut ui, fake) = picker(color("#0080ff"), true);
    let tab = ui.state.browser.active_tab().unwrap().id();
    let [x, y, w, h] = button(&ui, "Apply");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.frame(0.0);
    ui.update(move |state, tx| {
        let mut polled = crate::browser::Polled::default();
        polled
            .form_pickers
            .extend([(tab, None), (tab, Some((12, color("#ff8000"))))]);
        crate::ui::form_picker::poll(state, &mut polled, tx);
    });
    ui.frame(0.0);
    ui.pointer_up(x, y);
    ui.frame(0.0);
    ui.frame(1.0);
    assert!(ui.state.form_picker.is_some());
    assert!(
        !fake
            .commands
            .try_iter()
            .any(|command| matches!(command, Command::View(_, ViewCommand::ReplyToPicker { .. })))
    );
    click(&mut ui, "Apply");
    assert!(fake.commands.try_iter().any(|command| matches!(command,
        Command::View(_, ViewCommand::ReplyToPicker { request_id: 12, response: Some(bytes) }) if bytes == b"#ff8000"
    )));
}

#[test]
fn an_upload_offers_every_type_the_page_accepts() {
    let accept = ["pdf", "image/*", "video/mp4"].map(str::to_owned).to_vec();
    let request = FormPicker::File {
        accept: accept.clone(),
        multiple: true,
    };
    let (mut ui, _) = picker(request, false);
    click(&mut ui, "Add file…");
    let (_, options) = ui.file_dialog().unwrap();
    assert_eq!(options.filters[0].1, accept);
}

#[test]
fn mini_file_picker_keeps_actions_in_reach_as_files_are_added() {
    let (mut ui, _) = picker(
        FormPicker::File {
            multiple: true,
            accept: Vec::new(),
        },
        true,
    );
    for i in 0..8 {
        let dialog = ui.presented("page-upload-files-dialog").unwrap().0;
        for name in ["Add file…", "Cancel", "Upload"] {
            inside(button(&ui, name), dialog);
        }
        click(&mut ui, "Add file…");
        ui.resolve_file_dialog(Some(format!("sample-{i}.txt").into()))
            .unwrap();
        ui.frame(0.0);
        ui.frame(1.0);
        ui.frame(0.0);
    }
    assert_eq!(
        ui.elements()
            .iter()
            .filter(|e| e.role == "button" && e.label.as_deref() == Some("Remove"))
            .count(),
        8
    );
    click(&mut ui, "Cancel");
    assert!(ui.state.form_picker.is_none());
}
