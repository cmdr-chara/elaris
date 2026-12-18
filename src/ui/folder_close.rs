// SPDX-License-Identifier: GPL-3.0-only

//! The confirmation Delete Folder asks before it closes a folder's tabs.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, Tx, col, el, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Checkbox, Dialog};

use crate::app::AppState;
use crate::ui::theme::{self, Theme};

/// `count` of `noun`, as "1 tab" or "6 tabs".
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

pub(super) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    let Some(folder) = state.folder_close_prompt() else {
        return;
    };
    let Some(found) = state.browser.folder(folder) else {
        return;
    };
    let (tabs, folders) = state.folder_delete_counts(folder);
    let body = match folders {
        0 => format!("Its {} will be closed.", counted(tabs, "tab")),
        _ => format!(
            "Its {} and {} will be closed.",
            counted(tabs, "tab"),
            counted(folders, "subfolder")
        ),
    };
    let kit = theme.kit(theme.overlay_panel);
    Dialog::new(
        "folder-close-confirmation",
        format!("Delete \u{201c}{}\u{201d}?", found.name),
    )
    .open(true)
    .fit()
    .width(theme::PAGE_DIALOG_WIDTH)
    .click_outside(false)
    .on_close(AppState::cancel_folder_close)
    .child(
        col()
            .w_full()
            .gap(space::S3)
            .px(theme::DIALOG_INSET)
            .pb(theme::DIALOG_INSET)
            .child(text(body).font(type_::BODY).color(theme.text_muted).wrap())
            .child(
                row()
                    .gap(space::S2)
                    .center_y()
                    .child(
                        Checkbox::new(state.folder_close_dont_ask)
                            .label("Don\u{2019}t ask again")
                            .on_toggle(|state: &mut AppState| {
                                state.folder_close_dont_ask = !state.folder_close_dont_ask;
                            })
                            .build(&kit),
                    )
                    .child(el().grow(1.0))
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Neutral)
                            .on_press(AppState::cancel_folder_close)
                            .build(&kit)
                            .press_on_return(),
                    )
                    .child(
                        Button::new("Delete")
                            .variant(ButtonVariant::Danger)
                            .on_press_tx(move |state: &mut AppState, tx: &mut Tx| {
                                if state.folder_close_dont_ask {
                                    state.set_confirm_folder_delete(false);
                                }
                                state.close_folder(folder, tx);
                            })
                            .build(&kit)
                            .autofocus()
                            .default_button(),
                    ),
            ),
    )
    .build(&kit, overlays);
}
