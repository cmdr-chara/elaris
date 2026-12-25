// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::tok::space;
use elaris_ui::{Align, Cx, El, ScrollSpec, TextStyle, col, el, icon, row, text};
use elaris_ui_kit::{Button, ButtonVariant};

use super::fields;
use crate::app::AppState;
use crate::ui::components::{controls, widgets};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

pub(in crate::ui) fn view(state: &AppState, cx: &mut Cx<AppState>, theme: &Theme) -> Option<El> {
    let editor = state
        .spaces_ui
        .editor
        .as_ref()
        .filter(|_| state.making_space())?;
    let kit = theme.dialog_kit();
    let compact = cx.window_size().1 < 420.0;
    let size = if compact { 52.0 } else { 80.0 };
    let tint = |dark, light| {
        theme
            .overlay_panel
            .mix(theme.text, if theme.dark { dark } else { light })
    };
    let well = tint(0.012, 0.075);
    let mut emblem = el()
        .key("space-creator-card-1")
        .size(size, size)
        .radius(size / 2.0)
        .fill(tint(0.029, 0.13))
        .border(1.0, theme.overlay_border)
        .center()
        .child(icon(&icons::SPACE_PHOTOS, size / 2.0).color(theme.text.alpha(0.8)));
    if let Some(id) = state.browser.spaces().next_id() {
        emblem = emblem.matched(crate::ui::sidebar::spaces::creation_match(id));
    }
    let empty = editor.name.text.is_empty();
    let name = fields::name(theme, editor)
        .placeholder("Space Name...", theme.text_muted.alpha(0.65))
        .font(TextStyle::new(15.0, 400.0))
        .align(if empty { Align::Start } else { Align::Center })
        .align_y(Align::Center)
        .caret(theme.accent, theme.selection)
        .h(40.0)
        .pl(if empty { 84.0 } else { space::S3 })
        .pr(space::S3)
        .radius(20.0)
        .fill(well)
        .on_input_change(|state: &mut AppState, _| {
            if let Some(editor) = state.spaces_ui.editor.as_mut() {
                editor.error = None;
            }
        });
    let switch = controls::switch(
        state,
        cx,
        &kit,
        "space-separate-profile".into(),
        "Separate Profile",
        |state| {
            state
                .spaces_ui
                .editor
                .as_ref()
                .is_some_and(|editor| editor.separate_profile)
        },
        |state, separate, _| {
            if let Some(editor) = state.spaces_ui.editor.as_mut() {
                editor.separate_profile = separate;
                editor.error = None;
            }
        },
    );
    let profile = row()
        .w_full()
        .h(40.0)
        .pl(14.0)
        .pr(space::S2)
        .radius(20.0)
        .fill(well)
        .center_y()
        .child(
            text("Separate Profile")
                .font(TextStyle::new(13.0, 550.0))
                .color(theme.text),
        )
        .child(el().grow(1.0))
        .child(switch);
    let help = text("When on, this space opens in a new window with its own sign-ins and browsing history. Extensions stay in the default profile.")
        .w_full()
        .wrap()
        .px(14.0)
        .mt(space::S2)
        .font(TextStyle::new(11.5, 400.0).lh(16.0))
        .color(theme.text_muted.alpha(0.8));
    let body = col()
        .key("space-creator-sections")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .pt(if compact { 0.0 } else { 20.0 })
        .child(row().w_full().justify_center().child(emblem))
        .child(
            row()
                .w_full()
                .mt(if compact { space::S3 } else { 24.0 })
                .child(name),
        )
        .child(profile.mt(space::S3))
        .child(help)
        .children(editor.error.as_ref().map(|error| {
            text(error.clone())
                .role("alert")
                .wrap()
                .w_full()
                .px(14.0)
                .mt(space::S2)
                .color(theme.danger)
        }));
    let action = |button: Button, key| {
        button
            .build(&kit)
            .key(key)
            .w(0.0)
            .grow(1.0)
            .h(36.0)
            .radius(18.0)
    };
    let actions = row()
        .w_full()
        .gap(space::S2)
        .pt(space::S2)
        .child(action(
            Button::new("Discard").on_press(AppState::close_space_editor),
            "space-cancel",
        ))
        .child(action(
            Button::new("Create")
                .variant(ButtonVariant::Submit)
                .on_press_tx(AppState::save_space_editor),
            "space-save",
        ));
    let panel = widgets::block_pointer(col())
        .key("space-creator")
        .role("dialog")
        .label("Create a Space")
        .w_full()
        .max_w(304.0)
        .h(448.0)
        .shrink()
        .min_h(0.0)
        .padding(16.0)
        .radius(theme::DIALOG_RADIUS)
        .continuous_corners()
        .fill(theme.overlay_panel)
        .border(1.0, theme.overlay_border)
        .transition(theme::overlay_reveal(state.reduced_motion()))
        .modal(false, AppState::dismiss_space_editor)
        .child(body)
        .child(actions);
    Some(
        col()
            .key("space-creator-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(space::S3)
            .center()
            .fill(kit.c.scrim)
            .child(kit.elevate(panel, &kit.elevation.overlay)),
    )
}
