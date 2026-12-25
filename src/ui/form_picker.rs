// SPDX-License-Identifier: GPL-3.0-only

mod datalist;
mod date;

use std::path::PathBuf;

use crate::ui::components::menu::{MenuItem, context_menu};
use crate::ui::components::widgets;
use elaris::engine_api::{FormPicker, SelectRow};
use elaris_ui::tok::{radius, space};
use elaris_ui::{El, FileDialogOptions, TextEdit, Tx, col, el, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::app::AppState;
use crate::browser::Polled;
use crate::engine::ViewCommand;
use crate::tab::TabId;
use crate::ui::{
    theme::{self, Theme},
    viewport,
};

pub(crate) struct ActivePicker {
    tab: TabId,
    request_id: u64,
    picker: FormPicker,
    input: TextEdit,
    calendar_month: Option<(u32, u32)>,
    files: Vec<PathBuf>,
}

pub(super) fn datalist_open(state: &AppState) -> bool {
    state.form_picker.as_ref().is_some_and(|active| {
        matches!(active.picker, FormPicker::Datalist { .. })
            && Some(active.tab) == state.browser.input_page()
    })
}

pub(crate) fn poll(state: &mut AppState, polled: &mut Polled, tx: &mut Tx) {
    let active = state.browser.input_page();
    if let Some(picker) = &state.form_picker
        && (Some(picker.tab) != active
            || (matches!(picker.picker, FormPicker::Datalist { .. })
                && !state.browser.page_focused())
            || state
                .browser
                .page(picker.tab)
                .is_none_or(|tab| tab.error.is_some()))
    {
        reply(state, picker.tab, picker.request_id, None);
        polled.changed = true;
    }
    for (tab, request) in polled.form_pickers.drain(..) {
        let Some((request_id, picker)) = request else {
            if state
                .form_picker
                .as_ref()
                .is_some_and(|picker| picker.tab == tab)
            {
                state.form_picker = None;
            }
            continue;
        };
        let datalist = matches!(picker, FormPicker::Datalist { .. });
        if Some(tab) != active
            || (datalist && !state.browser.page_focused())
            || (state.form_picker.is_some() && !(datalist && datalist_open(state)))
        {
            state.browser.send(
                tab,
                ViewCommand::ReplyToPicker {
                    request_id,
                    response: None,
                },
            );
            continue;
        }
        let mut input = TextEdit::default();
        match &picker {
            FormPicker::Color { value } | FormPicker::Date { value, .. } => {
                input.replace_text(value.clone())
            }
            FormPicker::File {
                accept,
                multiple: false,
            } => {
                choose_file(tx, tab, request_id, accept.clone(), false);
            }
            FormPicker::File { multiple: true, .. } => {}
            FormPicker::Select { .. } | FormPicker::Datalist { .. } => {}
        }
        state.form_picker = Some(ActivePicker {
            tab,
            request_id,
            picker,
            input,
            calendar_month: None,
            files: Vec::new(),
        });
    }
}

fn choose_file(tx: &mut Tx, tab: TabId, request_id: u64, accept: Vec<String>, multiple: bool) {
    let mut options = FileDialogOptions {
        title: "Choose a file to upload".into(),
        ..Default::default()
    };
    if !accept.is_empty() {
        options.filters.push(("Accepted files".into(), accept));
    }
    tx.open_file(options, move |state: &mut AppState, result, tx| {
        let path = match result {
            Ok(path) => path,
            Err(error) => {
                elaris_core::log::warn!("ui", "file picker failed: {error}");
                None
            }
        };
        if multiple {
            if let Some(active) = state.form_picker.as_mut()
                && active.tab == tab
                && active.request_id == request_id
                && let Some(path) = path
                && !active.files.contains(&path)
            {
                active.files.push(path);
            }
        } else {
            let response = path.map(|path| path.as_os_str().as_encoded_bytes().to_vec());
            if reply(state, tab, request_id, response) {
                tx.focus(viewport::focus_key(&state.browser), false);
            }
        }
    });
}

fn reply(state: &mut AppState, tab: TabId, request_id: u64, response: Option<Vec<u8>>) -> bool {
    if state
        .form_picker
        .as_ref()
        .is_none_or(|picker| picker.tab != tab || picker.request_id != request_id)
    {
        return false;
    }
    state.form_picker = None;
    state.browser.send(
        tab,
        ViewCommand::ReplyToPicker {
            request_id,
            response,
        },
    );
    true
}

fn page_point(state: &AppState, x: i32, y: i32, reduced_motion: bool) -> [f32; 2] {
    let point = [x, y].map(|v| v as f32 / state.browser.scale());
    if let Some(panel) = &state.browser.extension_sidebar
        && state.browser.input_page() == Some(panel.page.id())
        && let Some([left, top, _, _]) = panel.bounds
    {
        return [left + point[0], top + point[1]];
    }
    super::peek::page_point(state, point, reduced_motion).unwrap_or_else(|| {
        let [left, top] = viewport::page_origin(state);
        [left + point[0], top + point[1]]
    })
}

pub(super) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>, reduced_motion: bool) {
    let Some(active) = &state.form_picker else {
        return;
    };
    if let FormPicker::Datalist {
        x,
        y,
        minimum_width,
        height,
        rows,
    } = &active.picker
    {
        let [left, top] = page_point(state, *x, *y, reduced_motion);
        let [right, bottom] = page_point(
            state,
            x.saturating_add(*minimum_width),
            y.saturating_add(*height),
            reduced_motion,
        );
        datalist::view(
            state,
            active,
            rows,
            [left, top, right - left, bottom - top],
            theme,
            overlays,
        );
        return;
    }
    let window_height = super::window::size(state)[1];
    let tab = active.tab;
    let request_id = active.request_id;
    let cancel = move |state: &mut AppState| {
        reply(state, tab, request_id, None);
    };
    if let FormPicker::Select {
        x,
        y,
        minimum_width,
        rows,
    } = &active.picker
    {
        let [anchor_x, anchor_y] = page_point(state, *x, *y, reduced_motion);
        let key = format!("page-select-{}-{request_id}", tab.raw());
        let mut menu = context_menu(key, el(), None, window_height)
            .at(anchor_x, anchor_y)
            .min_width((*minimum_width as f32 / state.browser.scale()).clamp(120.0, 480.0))
            .open(true)
            .on_close(cancel);
        for item in rows {
            menu = match item {
                SelectRow::Option {
                    id,
                    label,
                    disabled,
                    selected,
                } => {
                    let id = *id;
                    menu.item(
                        MenuItem::new(label.clone())
                            .disabled(*disabled)
                            .checked(*selected)
                            .on_select_tx(move |state: &mut AppState, tx| {
                                if reply(state, tab, request_id, Some(id.to_string().into_bytes()))
                                {
                                    tx.focus(viewport::focus_key(&state.browser), false);
                                }
                            }),
                    )
                }
                SelectRow::Group { label } => menu.group_label(label.clone()),
                SelectRow::Separator => menu.separator(),
            };
        }
        menu.build(state, theme, overlays);
        return;
    }
    const FULL_PICKER_HEIGHT: f32 = 464.0;
    let compact = window_height < FULL_PICKER_HEIGHT;
    let kit = widgets::dialog_kit(theme, compact);
    if let FormPicker::File {
        accept,
        multiple: true,
    } = &active.picker
    {
        multiple_files(active, accept, theme, &kit, overlays);
        return;
    }
    let (title, placeholder) = match &active.picker {
        FormPicker::Color { .. } => ("Choose a color", "#RRGGBB"),
        FormPicker::Date { input_type, .. } => match input_type.as_str() {
            "time" => ("Choose a time", "HH:MM"),
            "month" => ("Choose a month", "YYYY-MM"),
            "week" => ("Choose a week", "YYYY-Www"),
            "datetime-local" => ("Choose a date and time", "YYYY-MM-DDTHH:MM"),
            _ => ("Choose a date", "YYYY-MM-DD"),
        },
        _ => return,
    };
    let input = widgets::editor(
        theme,
        &active.input,
        "page-picker-value",
        title,
        placeholder,
        |state| {
            &mut state
                .form_picker
                .as_mut()
                .expect("picker input is mounted only for an active picker")
                .input
        },
    )
    .autofocus();
    let mut body = col()
        .w_full()
        .gap(if compact { space::S1 / 2.0 } else { space::S3 })
        .child(widgets::field_frame(theme, input).h(theme::TOOLBAR_FIELD_HEIGHT));
    match &active.picker {
        FormPicker::Color { .. } => {
            body = body.child(color_palette(&active.input.text, theme));
        }
        FormPicker::Date {
            input_type,
            minimum,
            maximum,
            ..
        } if input_type == "date" => {
            body = body.child(date::calendar(
                active, minimum, maximum, theme, &kit, compact,
            ));
        }
        _ => {}
    }
    let confirm = move |state: &mut AppState| {
        if let Some(active) = &state.form_picker
            && valid(active)
        {
            let value = active.input.text.trim().as_bytes().to_vec();
            reply(state, tab, request_id, Some(value));
        }
    };
    let mut actions = widgets::dialog_footer(&kit);
    if matches!(active.picker, FormPicker::Date { .. }) && !active.input.text.is_empty() {
        actions = actions.child(
            Button::new("Clear")
                .on_press(move |state: &mut AppState| {
                    reply(state, tab, request_id, Some(Vec::new()));
                })
                .build(&kit),
        );
    }
    let actions = actions
        .child(Button::new("Cancel").on_press(cancel).build(&kit))
        .child(
            Button::new("Apply")
                .variant(ButtonVariant::Submit)
                .disabled(!valid(active))
                .on_press(confirm)
                .build(&kit),
        );
    Dialog::new("page-form-picker", title)
        .instance(format_args!("{}-{request_id}", tab.raw()))
        .open(true)
        .fit()
        .width(360.0)
        .click_outside(false)
        .on_close(cancel)
        .child(widgets::dialog_fields("page-picker-fields", body, &kit))
        .child(actions)
        .build(&kit, overlays);
}

fn multiple_files(
    active: &ActivePicker,
    accept: &[String],
    theme: &Theme,
    kit: &Kit,
    overlays: &mut Vec<El>,
) {
    let tab = active.tab;
    let request_id = active.request_id;
    let accept = accept.to_vec();
    let mut files = col().w_full().gap(space::S1);
    for (index, file) in active.files.iter().enumerate() {
        let name = file
            .file_name()
            .unwrap_or(file.as_os_str())
            .to_string_lossy();
        files = files.child(
            row()
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    text(&*name)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_middle()
                        .help_when_truncated(&*name)
                        .color(theme.text),
                )
                .child(
                    Button::new("Remove")
                        .on_press(move |state: &mut AppState| {
                            if let Some(active) = state.form_picker.as_mut()
                                && index < active.files.len()
                            {
                                active.files.remove(index);
                            }
                        })
                        .build(kit),
                ),
        );
    }
    let cancel = move |state: &mut AppState| {
        reply(state, tab, request_id, None);
    };
    let actions = widgets::dialog_footer(kit)
        .child(
            Button::new("Add file…")
                .on_press_tx(move |_: &mut AppState, tx| {
                    choose_file(tx, tab, request_id, accept.clone(), true);
                })
                .build(kit)
                .autofocus(),
        )
        .child(Button::new("Cancel").on_press(cancel).build(kit))
        .child(
            Button::new("Upload")
                .variant(ButtonVariant::Submit)
                .disabled(active.files.is_empty())
                .on_press(move |state: &mut AppState| {
                    if let Some(active) = &state.form_picker
                        && !active.files.is_empty()
                    {
                        let files: Vec<_> = active
                            .files
                            .iter()
                            .map(|path| path.as_os_str().as_encoded_bytes())
                            .collect();
                        reply(state, tab, request_id, Some(files.join(&0)));
                    }
                })
                .build(kit),
        );
    Dialog::new("page-upload-files", "Choose files to upload")
        .instance(format_args!("{}-{request_id}", tab.raw()))
        .open(true)
        .fit()
        .width(360.0)
        .click_outside(false)
        .on_close(cancel)
        .child(widgets::dialog_fields("page-upload-list", files, kit).max_h(180.0))
        .child(actions)
        .build(kit, overlays);
}

fn color_palette(value: &str, theme: &Theme) -> El {
    let color = elaris_ui::color::hex(value.trim()).unwrap_or(theme.overlay_panel);
    let side = space::S6 * 2.0 + space::S1;
    let preview = el()
        .key("page-picker-swatch")
        .size(side, side)
        .radius(radius::SM)
        .border(1.0, theme.overlay_border)
        .fill(color)
        .a11y_hidden();
    let swatch = |hue: usize| {
        let color = elaris_ui::oklch(0.68, 0.18, hue as f32);
        let hex = color.hex()[..7].to_owned();
        el().w(0.0)
            .grow(1.0)
            .h(space::S6)
            .radius(radius::SM)
            .fill(color)
            .role("button")
            .label(hex.clone())
            .focusable(true)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .on_press(move |state: &mut AppState| {
                if let Some(active) = state.form_picker.as_mut() {
                    active.input.replace_text(hex.clone());
                }
            })
    };
    let choices = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S1)
        .children([0, 180].map(|start| {
            row()
                .w_full()
                .gap(space::S1)
                .children((start..start + 180).step_by(30).map(swatch))
        }));
    row().w_full().gap(space::S2).child(preview).child(choices)
}

fn valid(active: &ActivePicker) -> bool {
    let value = active.input.text.trim();
    match &active.picker {
        FormPicker::Color { .. } => value
            .strip_prefix('#')
            .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())),
        FormPicker::Date {
            input_type,
            minimum,
            maximum,
            ..
        } => {
            date::valid_value(input_type, value)
                && date::within_bounds(input_type, value, minimum, maximum)
        }
        _ => false,
    }
}

/// Escape cancels the open picker, as its Cancel button does.
pub(crate) fn cancel(state: &mut AppState) -> bool {
    let Some(active) = state.form_picker.as_ref() else {
        return false;
    };
    let (tab, request_id) = (active.tab, active.request_id);
    reply(state, tab, request_id, None);
    true
}
