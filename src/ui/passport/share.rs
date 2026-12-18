// SPDX-License-Identifier: GPL-3.0-only

//! The share dialog: a larger card with the two image destinations.

use elaris_core::passport::card::Card;
use elaris_ui::col;
use elaris_ui::row;
use elaris_ui::tok::space;
use elaris_ui_kit::{Button, ButtonVariant, Dialog};

use super::{MATCHED_CARD, card};
use crate::app::AppState;
use crate::ui::internal::PageContext;
use crate::ui::theme;

const CARD_WIDTH: f32 = 320.0;
const CARD_COMPACT_WIDTH: f32 = 248.0;
const DIALOG_WIDTH: f32 = 416.0;
const DIALOG_COMPACT_WIDTH: f32 = 380.0;

/// A larger presentation of the same card with the two image destinations.
pub(super) fn dialog(cx: &mut PageContext, card: &Card, fresh: &[&'static str]) {
    let theme = cx.theme;
    let kit = theme.kit(theme.overlay_panel);
    let width = if cx.compact {
        CARD_COMPACT_WIDTH
    } else {
        CARD_WIDTH
    };
    let big = card::card(card, width, fresh);
    let big = if cx.reduced_motion {
        big
    } else {
        big.matched(MATCHED_CARD)
    };
    let exporting = cx.state.passport.exporting();
    let actions = row()
        .w_full()
        .gap(space::S2)
        .justify_end()
        .child(
            Button::new("Copy Image")
                .variant(ButtonVariant::Neutral)
                .disabled(exporting)
                .on_press(AppState::copy_passport_image)
                .build(&kit)
                .key("passport-copy"),
        )
        .child(
            Button::new("Save Image…")
                .variant(ButtonVariant::Submit)
                .disabled(exporting)
                .on_press_tx(AppState::save_passport_image)
                .build(&kit)
                .key("passport-save"),
        );
    Dialog::new("passport-share-dialog", "Share Passport")
        .open(true)
        .fit()
        .width(if cx.compact {
            DIALOG_COMPACT_WIDTH
        } else {
            DIALOG_WIDTH
        })
        .on_close(AppState::close_passport_share)
        .child(
            col()
                .w_full()
                .items_center()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_SECTION_GAP)
                .child(big)
                .child(actions),
        )
        .build(&kit, cx.overlays);
}
