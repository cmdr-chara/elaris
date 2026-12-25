// SPDX-License-Identifier: GPL-3.0-only

use elaris_core::bookmarks::{BookmarkId, Bookmarks};
use elaris_ui::tok::{space, type_};
use elaris_ui::{El, Key, KeyEvent, Tx, col, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit};

use crate::app::AppState;
use crate::app::bookmarks::SelectionDialog;
use crate::ui::components::menu::Dropdown;
use crate::ui::theme::{self, Theme};

pub(super) fn show_menu(state: &mut AppState, id: BookmarkId) {
    let page = &mut state.bookmarks.page;
    if !page.editing_multiple && !page.selected(id) {
        page.clear_selection();
    }
    state.bookmarks.row_menu = (state.bookmarks.row_menu != Some(id)).then_some(id);
}

pub(super) fn key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    let page = &mut state.bookmarks.page;
    if page.dialog().is_some() || state.bookmarks.row_menu.is_some() {
        return false;
    }
    let select_all = event.is_command('a')
        || (event.mods.ctrl
            && matches!(&event.key, Key::Text(text) if text.eq_ignore_ascii_case("a")));
    if select_all && !event.mods.shift && !event.mods.alt {
        page.select_all();
    } else if event.key == Key::Escape && (page.selected_count() > 0 || page.editing_multiple) {
        if page.selected_count() == 0 {
            page.editing_multiple = false;
        }
        page.clear_selection();
    } else if (event.key == Key::Delete
        || (event.key == Key::Backspace
            && (event.mods.logo || (cfg!(target_os = "macos") && event.mods.cmd))))
        && page.selected_count() > 0
    {
        if !tx.key_repeat() {
            state.delete_selected_bookmarks(tx);
        }
    } else {
        return false;
    }
    true
}

pub(super) fn actions(
    state: &AppState,
    bookmarks: &Bookmarks,
    count: usize,
    kit: &Kit,
    compact: bool,
) -> El {
    let selected = state.bookmarks.page.selected_count();
    let all = count > 0 && selected == count;
    let select = Checkbox::new(all)
        .label(format!("{selected} selected"))
        .indeterminate(selected > 0 && !all)
        .disabled(count == 0)
        .on_toggle(move |state: &mut AppState| {
            if all {
                state.bookmarks.page.clear_selection();
            } else {
                state.bookmarks.page.select_all();
            }
        })
        .build(kit)
        .label(format!("Select all bookmarks, {selected} selected"))
        .help("Select all")
        .key("bookmarks-select-all");
    let actions = row()
        .gap(space::S1)
        .center_y()
        .flex_wrap()
        .child(
            Button::new("Open in Tabs")
                .variant(ButtonVariant::Ghost)
                .disabled(!state.bookmarks.page.can_open_selection(bookmarks))
                .on_press(AppState::open_selected_bookmarks)
                .build(kit)
                .key("bookmarks-open-selected"),
        )
        .child(
            Button::new("Move…")
                .variant(ButtonVariant::Ghost)
                .disabled(selected == 0)
                .on_press(AppState::choose_bookmark_destination)
                .build(kit)
                .key("bookmarks-move-selected"),
        )
        .child(
            Button::new("Delete")
                .variant(ButtonVariant::Ghost)
                .disabled(selected == 0)
                .on_press_tx(AppState::delete_selected_bookmarks)
                .build(kit)
                .key("bookmarks-delete-selected"),
        );
    let done = Button::new("Done")
        .variant(ButtonVariant::Neutral)
        .on_press(|state: &mut AppState| {
            state.bookmarks.page.editing_multiple = false;
            state.bookmarks.page.clear_selection();
        })
        .build(kit)
        .key("bookmarks-done");
    let toolbar = if compact {
        col()
            .gap(space::S2)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .child(select)
                    .child(done),
            )
            .child(actions.w_full())
    } else {
        row()
            .gap(space::S2)
            .center_y()
            .child(select)
            .child(actions.grow(1.0).justify_end())
            .child(done)
    };
    toolbar
        .w_full()
        .key("bookmarks-selection")
        .role("group")
        .label("Selected items")
}

pub(super) fn dialog(
    state: &AppState,
    bookmarks: &Bookmarks,
    dialog: SelectionDialog,
    theme: &Theme,
    overlays: &mut Vec<El>,
) {
    let kit = theme.dialog_kit();
    let ids = state.bookmarks.page.selection();
    let count = ids.len();
    let mut layer = Vec::new();
    let (title, body, confirm) = match dialog {
        SelectionDialog::Move(folder) => {
            let mut path = Vec::new();
            let folders: Vec<_> = bookmarks
                .folders_except(&ids)
                .into_iter()
                .map(|(depth, item)| {
                    path.truncate(depth);
                    path.push(item.label());
                    (item.id, path.join(" › "))
                })
                .collect();
            let valid = folders.iter().any(|(id, _)| *id == folder);
            let picker = Dropdown::new("bookmarks-destination", "Move to folder")
                .options(folders)
                .current(folder)
                .on_choose(|state, id| {
                    state
                        .bookmarks
                        .page
                        .set_dialog(Some(SelectionDialog::Move(id)))
                })
                .build(state, theme, &mut layer);
            let title = if count == 1 {
                "Move 1 item".to_owned()
            } else {
                format!("Move {count} items")
            };
            (
                title,
                picker,
                Button::new("Move")
                    .variant(ButtonVariant::Submit)
                    .disabled(!valid)
                    .on_press(AppState::move_selected_bookmarks),
            )
        }
        SelectionDialog::Delete => {
            let detail = if bookmarks
                .folders()
                .iter()
                .any(|(_, item)| ids.contains(&item.id))
            {
                "Deleting a folder also deletes everything in it."
            } else {
                "These bookmarks will be removed from this device."
            };
            (
                format!("Delete {count} items?"),
                text(detail)
                    .font(type_::BODY)
                    .color(theme.text_muted)
                    .wrap(),
                Button::new("Delete")
                    .variant(ButtonVariant::Danger)
                    .on_press_tx(AppState::confirm_delete_bookmarks),
            )
        }
    };
    let close = |state: &mut AppState| state.bookmarks.page.set_dialog(None);
    let actions = row()
        .w_full()
        .gap(space::S2)
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .on_press(close)
                .build(&kit)
                .key("bookmarks-cancel")
                .autofocus(),
        )
        .child(confirm.build(&kit).key("bookmarks-confirm"));
    Dialog::new("bookmarks-action", title)
        .open(true)
        .fit()
        .width(theme::PAGE_DIALOG_WIDTH)
        .click_outside(false)
        .on_close(close)
        .child(
            col()
                .w_full()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_SECTION_GAP)
                .child(body)
                .child(actions),
        )
        .build(&kit, overlays);
    overlays.extend(layer);
}
