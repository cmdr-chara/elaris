// SPDX-License-Identifier: GPL-3.0-only

use elaris_session::spaces::Space;
use elaris_ui::tok::{space, type_};
use elaris_ui::{Align, Cx, El, ScrollSpec, TextStyle, col, el, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Kit};

use super::fields;
use crate::app::AppState;
use crate::ui::components::{controls, widgets};
use crate::ui::theme::{self, Theme};

pub(in crate::ui) fn view(state: &AppState, cx: &mut Cx<AppState>, theme: &Theme) -> Option<El> {
    let editor = state.spaces_ui.editor.as_ref()?;
    let spaces = state.browser.spaces();
    let creating = state.making_space();
    let mut menus = Vec::new();
    let title = if editor.confirm_delete {
        "Delete Space?"
    } else if creating {
        "New Space"
    } else {
        "Edit Space"
    };
    let kit = theme.dialog_kit();
    let well = theme.dialog_well();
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
    let mut name_row = row().key("space-name-row").w_full().child(name);
    if creating && let Some(id) = spaces.next_id() {
        name_row = name_row.matched(crate::ui::sidebar::spaces::creation_match(id));
    }
    let mut body = col()
        .key("space-sections")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(space::S3)
        .pt(space::S2)
        .child(
            text(title)
                .role("heading")
                .font(theme::DIALOG_TITLE)
                .align(Align::Center)
                .color(theme.text)
                .w_full(),
        );
    if !editor.confirm_delete {
        body = body.child(name_row);
    }
    if let Some(id) = editor.target {
        body = body.child(edit_options(
            state,
            theme,
            spaces.get(id)?,
            &kit,
            &mut menus,
        ));
    } else {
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
        body = body.child(col().w_full().child(profile).child(help));
    }
    body = body.children(editor.error.as_ref().map(|error| {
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
    let (cancel, submit, key) = if editor.confirm_delete {
        (
            Button::new("Keep").on_press(AppState::cancel_delete_space),
            Button::new("Delete")
                .variant(ButtonVariant::Danger)
                .on_press_tx(AppState::delete_space_confirmed),
            "space-delete-confirm",
        )
    } else {
        (
            Button::new("Discard").on_press(AppState::close_space_editor),
            Button::new(if creating { "Create" } else { "Save" })
                .variant(ButtonVariant::Submit)
                .on_press_tx(AppState::save_space_editor),
            "space-save",
        )
    };
    let actions = row()
        .w_full()
        .gap(space::S2)
        .pt(space::S2)
        .child(action(cancel, "space-cancel"))
        .child(action(submit, key));
    let panel = widgets::block_pointer(col())
        .key(if creating {
            "space-creator"
        } else {
            "space-editor"
        })
        .w_full()
        .max_w(304.0)
        .h(if editor.confirm_delete { 208.0 } else { 324.0 })
        .shrink()
        .min_h(0.0)
        .padding(16.0)
        .radius(theme::DIALOG_RADIUS)
        .continuous_corners()
        .fill(theme.overlay_panel)
        .border(1.0, theme.overlay_border)
        .transition(theme::overlay_reveal(state.reduced_motion()))
        .child(body)
        .child(actions);
    Some(
        col()
            .key("space-editor-layer")
            .role("dialog")
            .label(title)
            .modal(false, AppState::dismiss_space_editor)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(space::S3)
            .center()
            .child(
                el().key("space-editor-dismiss")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(kit.c.scrim)
                    .a11y_hidden()
                    .on_press(AppState::close_space_editor),
            )
            .child(kit.elevate(panel, &kit.elevation.overlay))
            .children(menus),
    )
}

fn edit_options(
    state: &AppState,
    theme: &Theme,
    space: &Space,
    kit: &Kit,
    menus: &mut Vec<El>,
) -> El {
    let spaces = state.browser.spaces();
    if state
        .spaces_ui
        .editor
        .as_ref()
        .is_some_and(|editor| editor.confirm_delete)
    {
        let moved = state.browser.space_tab_count(space.id);
        let heir = spaces
            .neighbour(space.id, -1)
            .or_else(|| spaces.neighbour(space.id, 1))
            .and_then(|id| spaces.get(id))
            .map_or("another space", |space| space.name.as_str());
        return col().w_full().px(14.0).child(
            text(match moved {
                0 => format!("Delete \u{201c}{}\u{201d}?", space.name),
                1 => format!(
                    "Delete \u{201c}{}\u{201d}? Its tab moves to \u{201c}{heir}\u{201d}.",
                    space.name
                ),
                n => format!(
                    "Delete \u{201c}{}\u{201d}? Its {n} tabs move to \u{201c}{heir}\u{201d}.",
                    space.name
                ),
            })
            .font(type_::BODY)
            .color(theme.text)
            .wrap()
            .w_full(),
        );
    }
    let mut options = col().w_full().gap(space::S2).child(fields::engine_picker(
        state,
        theme,
        272.0,
        crate::ui::components::menu::native_menus(),
        menus,
    ));
    let mut manage = row().w_full().gap(space::S2);
    if state.can_add_space() {
        manage = manage.child(
            Button::new("New Space…")
                .on_press_tx(|state: &mut AppState, tx| state.open_space_editor(None, tx))
                .build(kit)
                .key("space-new")
                .w(0.0)
                .grow(1.0),
        );
    }
    if spaces.len() > 1 {
        let id = space.id;
        let mover = |label, step| {
            Button::new(label)
                .disabled(spaces.neighbour(id, step).is_none())
                .on_press_tx(move |state: &mut AppState, tx| state.move_space(id, step, tx))
                .build(kit)
                .key(format!("space-move-{step}"))
                .w(0.0)
                .grow(1.0)
        };
        options = options.child(
            row()
                .w_full()
                .gap(space::S2)
                .child(mover("Move earlier", -1))
                .child(mover("Move later", 1)),
        );
        manage = manage.child(
            Button::new("Delete")
                .variant(ButtonVariant::Danger)
                .on_press(AppState::ask_delete_space)
                .build(kit)
                .key("space-delete")
                .w(0.0)
                .grow(1.0),
        );
    }
    options.child(manage)
}
