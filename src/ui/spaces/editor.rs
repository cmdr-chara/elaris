// SPDX-License-Identifier: GPL-3.0-only

//! Edit an existing space in a window-centered dialog.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, ScrollSpec, col, el, row, text};
use elaris_ui_kit::{Button, ButtonVariant};

use super::fields;
use crate::app::AppState;
use crate::ui::components::{controls, widgets};
use crate::ui::theme::{self, Theme};

const KEY: &str = "space-editor";

pub(in crate::ui) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    let Some(editor) = &state.spaces_ui.editor else {
        return;
    };
    let reduced = state.reduced_motion();
    let spaces = state.browser.spaces();
    // New spaces use the dedicated sidebar page.
    let Some(space) = editor.target.and_then(|id| spaces.get(id)) else {
        return;
    };
    let kit = theme.kit(theme.overlay_panel);
    let ordinal = spaces.index_of(space.id).unwrap_or(0);
    let preview = fields::preview(editor, space.id);
    let field = widgets::field_frame(
        theme,
        fields::name(theme, editor).on_input_change(|state: &mut AppState, _| {
            if let Some(editor) = state.spaces_ui.editor.as_mut() {
                editor.error = None;
            }
        }),
    );
    let hero = row()
        .w_full()
        .center_y()
        .gap(space::S3)
        .child(super::badge(
            &preview,
            ordinal,
            true,
            reduced,
            theme::ICON_BUTTON * 1.5,
        ))
        .child(col().grow(1.0).min_w(0.0).child(field));
    let look = super::look_of(&preview, ordinal);
    let pickers = fields::appearance(&preview.name, &look, theme, reduced, None);
    let mut heading = row().w_full().center_y().gap(space::S1).child(
        text("Edit space")
            .role("heading")
            .font(theme::DIALOG_TITLE)
            .color(theme.text),
    );
    heading = heading.child(el().grow(1.0));
    if !editor.confirm_delete {
        if spaces.len() > 1 {
            heading = heading
                .child(mover(
                    theme,
                    space.id,
                    ordinal > 0,
                    -1,
                    &crate::ui::icons::BACK,
                    "Move earlier",
                ))
                .child(mover(
                    theme,
                    space.id,
                    ordinal + 1 < spaces.len(),
                    1,
                    &crate::ui::icons::FORWARD,
                    "Move later",
                ));
        }
        if spaces.can_create() {
            heading = heading.child(
                Button::new("New Space…")
                    .variant(ButtonVariant::Ghost)
                    .on_press_tx(|state: &mut AppState, tx| {
                        state.close_space_editor();
                        state.open_space_editor(None, tx);
                    })
                    .build(&kit)
                    .key("space-new"),
            );
        }
    }
    // Keep the dropdown and its dismissal layer inside the modal's focus scope.
    let mut menus = Vec::new();
    let mut body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .px(theme::DIALOG_INSET)
        .py(space::S1)
        .gap(space::S3)
        .child(hero)
        .child(pickers)
        .child(
            col()
                .w_full()
                .gap(space::S1)
                .child(text("Theme").font(type_::LABEL).color(theme.text_muted))
                .child(fields::theme_picker(state, theme)),
        )
        .child(
            col()
                .w_full()
                .gap(space::S1)
                .child(
                    text("Search engine")
                        .font(type_::LABEL)
                        .color(theme.text_muted),
                )
                .child(fields::engine_picker(
                    state,
                    theme,
                    theme::PAGE_DIALOG_WIDTH - 2.0 * theme::DIALOG_INSET,
                    crate::ui::components::menu::native_menus(),
                    &mut menus,
                )),
        );
    if let Some(error) = &editor.error {
        body = body.child(
            text(error.clone())
                .role("alert")
                .font(type_::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    let actions = if editor.confirm_delete {
        let moved = state.browser.space_tab_count(space.id);
        let heir = spaces
            .neighbour(space.id, -1)
            .or_else(|| spaces.neighbour(space.id, 1))
            .and_then(|id| spaces.get(id))
            .map_or("another space", |space| space.name.as_str());
        body = body.child(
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
        row()
            .w_full()
            .justify_end()
            .gap(space::S2)
            .child(
                Button::new("Keep")
                    .variant(ButtonVariant::Neutral)
                    .on_press(AppState::cancel_delete_space)
                    .build(&kit),
            )
            .child(
                Button::new("Delete")
                    .variant(ButtonVariant::Danger)
                    .on_press_tx(AppState::delete_space_confirmed)
                    .build(&kit)
                    .key("space-delete-confirm"),
            )
    } else {
        let mut actions = row().w_full().center_y().gap(space::S2);
        if spaces.len() > 1 {
            actions = actions.child(
                Button::new("Delete")
                    .variant(ButtonVariant::Ghost)
                    .on_press(AppState::ask_delete_space)
                    .build(&kit)
                    .key("space-delete"),
            );
        }
        actions
            .child(el().grow(1.0))
            .child(
                controls::editor_cancel()
                    .on_press(AppState::close_space_editor)
                    .build(&kit)
                    .key("space-cancel"),
            )
            .child(
                controls::editor_submit("Save")
                    .on_press_tx(AppState::save_space_editor)
                    .build(&kit)
                    .key("space-save"),
            )
    };
    let panel = widgets::block_pointer(col())
        .key(KEY)
        .w_full()
        .max_w(theme::PAGE_DIALOG_WIDTH)
        .shrink()
        .min_h(0.0)
        .radius(elaris_ui::tok::radius::LG)
        .continuous_corners()
        .border(1.0, theme.overlay_border)
        .fill(theme.overlay_panel)
        .token_motion(kit.motion.overlay)
        .transition(theme::overlay_reveal(reduced))
        .child(
            heading
                .px(theme::DIALOG_INSET)
                .pt(theme::DIALOG_INSET)
                .pb(space::S3),
        )
        .child(body)
        .child(
            actions
                .px(theme::DIALOG_INSET)
                .pt(space::S3)
                .pb(theme::DIALOG_INSET),
        );
    overlays.push(
        col()
            .key("space-editor-layer")
            .role("dialog")
            .label("Edit space")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .padding(space::S3)
            .modal(false, AppState::dismiss_space_editor)
            .child(
                el().key("space-editor-dismiss")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(kit.c.scrim)
                    .token_motion(kit.motion.overlay)
                    .a11y_hidden()
                    .on_press(AppState::close_space_editor),
            )
            .child(kit.elevate(panel, &kit.elevation.overlay))
            .children(menus),
    );
}

/// A button that moves a space one place earlier or later in the dock, dim at either end.
fn mover(
    theme: &Theme,
    id: elaris_session::spaces::SpaceId,
    possible: bool,
    step: isize,
    glyph: &'static elaris_ui::Icon,
    label: &'static str,
) -> El {
    el().key(format!("space-move-{step}"))
        .role("button")
        .label(label)
        .help(label)
        .focusable(possible)
        .disabled(!possible)
        .size(theme::ICON_BUTTON, theme::ICON_BUTTON)
        .radius(theme::ICON_BUTTON_RADIUS)
        .center()
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .hover(theme.hover)
        .press(theme.press)
        .on_press_tx(move |state: &mut AppState, tx| state.move_space(id, step, tx))
        .child(elaris_ui::icon(glyph, theme::ICON).color(theme.icon))
        .opacity(if possible {
            1.0
        } else {
            theme.disabled_opacity
        })
}
