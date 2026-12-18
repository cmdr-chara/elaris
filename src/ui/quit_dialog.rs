// SPDX-License-Identifier: GPL-3.0-only

//! The confirmation Linux asks before the last window closes with tabs open. macOS asks through
//! the native quit alert, so only Linux sets `quit_confirmation`; the view itself is shared so
//! every platform type-checks and can capture it.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, col, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Dialog};

use crate::app::AppState;
use crate::ui::theme::{self, Theme};

pub(super) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    if !state.quit_confirmation {
        return;
    }
    let count = state.browser.tabs().len();
    let label = if count == 1 {
        "1 tab".to_owned()
    } else {
        format!("{count} tabs")
    };
    let kit = theme.kit(theme.overlay_panel);
    Dialog::new("quit-confirmation", "Quit Elaris?")
        .open(true)
        .fit()
        .width(theme::PAGE_DIALOG_WIDTH)
        .click_outside(false)
        .on_close(|state: &mut AppState| state.quit_confirmation = false)
        .child(
            col()
                .w_full()
                .gap(space::S3)
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .child(
                    text(format!("You have {label} open."))
                        .font(type_::BODY)
                        .color(theme.text_muted)
                        .wrap(),
                )
                .child(
                    row()
                        .gap(space::S2)
                        .justify_end()
                        .child(
                            Button::new("Cancel")
                                .variant(ButtonVariant::Neutral)
                                .on_press(|state: &mut AppState| state.quit_confirmation = false)
                                .build(&kit)
                                .press_on_return(),
                        )
                        .child(
                            Button::new("Quit Elaris")
                                .variant(ButtonVariant::Danger)
                                .on_press_tx(AppState::confirm_window_close)
                                .build(&kit)
                                .autofocus()
                                .default_button(),
                        ),
                ),
        )
        .build(&kit, overlays);
}
