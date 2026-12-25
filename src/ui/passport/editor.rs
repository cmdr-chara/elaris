// SPDX-License-Identifier: GPL-3.0-only

//! The Passport editor: name and artwork, previewed live and saved together.

use elaris_core::passport::card::Card;
use elaris_core::passport::{Artwork, DEFAULT_NAME};
use elaris_ui::tok::space;
use elaris_ui::{col, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Dialog, SegmentedControl};

use super::card;
use crate::app::AppState;
use crate::ui::components::widgets;
use crate::ui::internal::PageContext;
use crate::ui::theme;

const PREVIEW_WIDTH: f32 = 216.0;
const DIALOG_WIDTH: f32 = 600.0;
const DIALOG_COMPACT_WIDTH: f32 = 380.0;

/// Name and artwork, previewed on the card as they change and saved together.
pub(super) fn dialog(cx: &mut PageContext, preview: &Card) {
    let theme = cx.theme;
    let kit = theme.dialog_kit();
    let Some(editor) = &cx.state.passport.editor else {
        return;
    };
    let label = |copy: &str| text(copy).font(theme::PAGE_ROW_TITLE).color(theme.text);
    let name = widgets::text_field(
        theme,
        &editor.name,
        "passport-name-field",
        "Display name",
        DEFAULT_NAME,
        AppState::passport_name_input,
        |state, _| state.save_passport_editor(),
    )
    .autofocus();
    let artwork = SegmentedControl::new(
        &Artwork::ALL.map(Artwork::label),
        Artwork::ALL
            .iter()
            .position(|artwork| *artwork == editor.appearance.artwork),
    )
    .label("Artwork")
    .width(None)
    .on_pick(|state: &mut AppState, index, _| {
        state.preview_passport_artwork(Artwork::ALL[index]);
    })
    .build(&kit);
    let fields = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S3 + space::S1)
        .child(
            col()
                .w_full()
                .gap(space::S2)
                .child(label("Name"))
                .child(name),
        )
        .child(col().gap(space::S2).child(label("Artwork")).child(artwork));
    let body = if cx.compact {
        col()
            .w_full()
            .gap(theme::PAGE_SECTION_GAP)
            .items_center()
            .child(card::card(preview, PREVIEW_WIDTH, &[]))
            .child(fields)
    } else {
        row()
            .w_full()
            .gap(theme::PAGE_SECTION_GAP)
            .child(card::card(preview, PREVIEW_WIDTH, &[]))
            .child(fields)
    };
    let actions = row()
        .w_full()
        .gap(space::S2)
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .on_press(AppState::cancel_passport_editor)
                .build(&kit),
        )
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Submit)
                .on_press(AppState::save_passport_editor)
                .build(&kit),
        );
    Dialog::new("passport-editor", "Edit Passport")
        .open(true)
        .fit()
        .width(if cx.compact {
            DIALOG_COMPACT_WIDTH
        } else {
            DIALOG_WIDTH
        })
        .click_outside(false)
        .on_close(AppState::cancel_passport_editor)
        .child(
            col()
                .w_full()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_SECTION_GAP)
                .child(body)
                .child(actions),
        )
        .build(&kit, cx.overlays);
}
