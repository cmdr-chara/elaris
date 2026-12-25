// SPDX-License-Identifier: GPL-3.0-only

//! The bookmarks page: the folder tree, search results and editing actions.

mod drag;
mod folders;
mod selection;

use elaris_ui::tok::{space, type_};
use std::rc::Rc;

use elaris_ui::{El, GrowthSpec, Key, KeyEvent, Tx, col, el, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit};

use crate::app::{AppState, BookmarkEditorOrigin};
use crate::shortcuts::Shortcut;
use crate::ui::components::controls;
use crate::ui::components::menu::{Menu, MenuItem};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};
use crate::ui::{BOOKMARKS_SCROLL, BOOKMARKS_SEARCH};
use elaris_core::bookmarks::{Bookmark, BookmarkId, Bookmarks};

use super::layout::PageLayout;
use super::widgets;
use super::{PageAction, PageContext};

const SEARCH_WIDTH: f32 = 420.0;

pub(super) const ACTIONS: &[PageAction] = &[
    PageAction {
        label: "Edit bookmarks.toml",
        enabled: AppState::can_edit_bookmark_file,
        run: |state, _| state.open_bookmark_file(),
    },
    PageAction {
        label: "Reload bookmarks.toml",
        enabled: AppState::can_edit_bookmark_file,
        run: AppState::reload_bookmark_file,
    },
];

pub(super) fn view(cx: &mut PageContext) -> PageLayout {
    let (state, theme) = (cx.state, cx.theme);
    let kit = &cx.kit;
    if state
        .bookmarks
        .editor
        .as_ref()
        .is_some_and(|editor| editor.origin == BookmarkEditorOrigin::Page)
    {
        edit_dialog(state, theme, cx.overlays);
    }
    let bookmarks = state.bookmarks();
    let page = &state.bookmarks.page;
    let revision = state.bookmarks_revision();
    let rows = page.rows(&bookmarks, revision);
    let open = rows.open_id();
    let query = page.search.text.trim();
    let count = rows.ids.len();
    if let Some(dialog) = page.dialog() {
        selection::dialog(state, &bookmarks, dialog, theme, cx.overlays);
    }
    let selecting = page.editing_multiple || page.selected_count() > 0;
    let actions = if selecting {
        selection::actions(state, &bookmarks, count, kit, cx.compact)
    } else {
        row()
            .w_full()
            .shrink()
            .justify_end()
            .gap(space::S2)
            .flex_wrap()
            .child(
                Button::new("New Folder")
                    .variant(ButtonVariant::Ghost)
                    .disabled(!state.bookmarks_ready())
                    .on_press_tx(move |state: &mut AppState, tx| {
                        state.add_bookmark_folder(open, tx)
                    })
                    .build(kit),
            )
            .child(
                Button::new("Select")
                    .variant(ButtonVariant::Ghost)
                    .disabled(count == 0)
                    .on_press_tx(|state: &mut AppState, tx| {
                        state.bookmarks.page.editing_multiple = true;
                        tx.focus("bookmarks-select-all", false);
                    })
                    .build(kit)
                    .key("bookmarks-select"),
            )
    };
    let toolbar = if cx.compact || selecting {
        col().gap(space::S2)
    } else {
        row().gap(theme::PAGE_GROUP_PADDING).center_y()
    }
    .key("bookmarks-header")
    .w_full()
    .on_key(selection::key)
    .child(search(state, theme, selecting))
    .child(actions);
    let mut content = col()
        .key("bookmarks-content")
        .w_full()
        .role("group")
        .label("Bookmark list")
        .on_key(selection::key)
        .on_press(|state: &mut AppState| {
            if !state.bookmarks.page.editing_multiple {
                state.bookmarks.page.clear_selection();
            }
        })
        .gap(theme::PAGE_SECTION_GAP);
    if let Some(error) = state
        .bookmarks
        .error
        .clone()
        .or_else(|| state.bookmark_file_error())
    {
        content = content.child(
            text(error)
                .font(type_::BODY)
                .color(theme.text)
                .wrap()
                .role("alert"),
        );
    }
    if count == 0 {
        content = content.child(if !state.bookmarks_ready() {
            widgets::list_message(
                &icons::STAR,
                "Loading bookmarks",
                "Your saved bookmarks are loading.",
                cx,
            )
        } else if query.is_empty() {
            let mut hint = String::from("Bookmark a page with the star in the address field");
            if let Some(binding) = Shortcut::BookmarkPage.hint() {
                hint.push_str(", or press ");
                hint.push_str(&binding);
            }
            hint.push('.');
            widgets::list_message(&icons::STAR, "No bookmarks here", &hint, cx)
        } else {
            widgets::list_message(
                &icons::SEARCH,
                "No matching bookmarks",
                "Try another search.",
                cx,
            )
        });
    } else {
        // The list builds only the rows near the viewport, which cannot push into the overlay
        // layer, so the open More menu is built here instead, anchored to its row's button.
        if let Some(open) = state.bookmarks.row_menu.and_then(|id| bookmarks.get(id)) {
            row_menu(state, &bookmarks, open, theme, cx.overlays);
        }
        let title = rows.title(&bookmarks);
        let keys = Rc::clone(&rows);
        let items = Rc::clone(&rows);
        let navigation = Rc::clone(&rows);
        let palette = theme.clone();
        let row_kit = kit.clone();
        let stacked = cx.compact;
        let height = if stacked {
            theme::PAGE_ROW_MIN_HEIGHT
        } else {
            theme::FIELD_HEIGHT
        };
        let list = col()
            .key("bookmarks-rows")
            .w_full()
            .px(space::S1)
            .py(space::S1)
            .gap(space::S1)
            .growth(GrowthSpec::default())
            .role("list")
            .label(title.clone())
            .on_key_any(move |event, tx| {
                navigate(event, tx, BOOKMARKS_SCROLL, "bookmarks-row-", count, |i| {
                    navigation.ids[i]
                })
            })
            .virtual_rows(
                count,
                height,
                move |_: &AppState, index| {
                    format!("bookmarks-row-{}", keys.ids[index].get()).into()
                },
                move |state: &AppState, index| {
                    let bookmarks = state.bookmarks();
                    items
                        .item(&bookmarks, index)
                        .map_or_else(el, |(item, path)| {
                            bookmark_row(state, &bookmarks, item, path, &palette, &row_kit, stacked)
                                .h(height)
                        })
                },
            )
            .virtual_rows_version((revision, open, query, stacked))
            // A bookmark that becomes the first shows while the list is at its top.
            .scroll_anchor()
            .virtual_overscan(theme::LIST_OVERSCAN, theme::LIST_REMOUNT_EDGE)
            .virtual_row_set_pos(move |index| Some((index + 1, Some(count))));
        content = content.child(widgets::section(
            "bookmarks-list",
            &title,
            theme,
            widgets::group(theme).child(list),
        ));
    }
    if query.is_empty() {
        content = drag::attach(
            content,
            state,
            rows.open_folder(&bookmarks),
            drag::Site::End,
            theme,
        );
    }
    PageLayout::new(BOOKMARKS_SCROLL, &icons::STAR, content)
        .description("Your saved pages, in folders.")
        .toolbar(toolbar)
        .nav(folders::view(rows, &bookmarks, revision, cx))
}

fn navigate(
    event: &KeyEvent,
    tx: &mut Tx,
    scope: &str,
    prefix: &str,
    count: usize,
    id: impl Fn(usize) -> BookmarkId,
) -> bool {
    let Some(step) = controls::list_step(event) else {
        return false;
    };
    let Some(current) = tx
        .focused()
        .and_then(|key| key.strip_prefix(prefix))
        .and_then(|raw| raw.parse::<u64>().ok())
    else {
        return false;
    };
    let Some(at) = (0..count).find(|&i| id(i).get() == current) else {
        return false;
    };
    let Some(next) = step.target(Some(at), count, false) else {
        return false;
    };
    let key = format!("{prefix}{}", id(next).get());
    tx.scroll_into_view_in(scope, &key);
    tx.focus_when_shown(key, true);
    true
}

fn select_folder(state: &mut AppState, id: BookmarkId, tx: &mut Tx) {
    state.bookmarks.page.open_folder(id);
    tx.scroll_to_instant(BOOKMARKS_SCROLL, 0.0, 0.0);
}

fn search(state: &AppState, theme: &Theme, selecting: bool) -> El {
    let page = &state.bookmarks.page;
    let field = widgets::search_editor(
        theme,
        &page.search,
        BOOKMARKS_SEARCH,
        "Search bookmarks",
        |state| &mut state.bookmarks.page.search,
    )
    .on_input_change(|_: &mut AppState, tx| tx.scroll_to_instant(BOOKMARKS_SCROLL, 0.0, 0.0))
    .on_input_key(|_: &mut AppState, event, tx| {
        if event.key == Key::Escape {
            tx.focus(crate::ui::VIEWPORT, false);
            true
        } else {
            false
        }
    });
    let search = widgets::search_field(
        theme,
        field,
        BOOKMARKS_SEARCH,
        "bookmarks-search-clear",
        !page.search.text.is_empty(),
        |state, tx| {
            state.bookmarks.page.search.clear();
            tx.scroll_to_instant(BOOKMARKS_SCROLL, 0.0, 0.0);
        },
    )
    .shrink();
    if selecting {
        search
    } else {
        search.max_w(SEARCH_WIDTH)
    }
}

/// One bookmark: a link opens on press, a folder opens in the list. Its menu edits, moves and
/// removes it.
fn bookmark_row(
    state: &AppState,
    bookmarks: &Bookmarks,
    bookmark: &Bookmark,
    path: Option<String>,
    theme: &Theme,
    kit: &Kit,
    stacked: bool,
) -> El {
    let id = bookmark.id;
    let searching = path.is_some();
    let detail = match (bookmark.url(), path) {
        (Some(url), Some(path)) => path + " · " + url,
        (Some(url), None) => url.to_owned(),
        (None, _) => {
            let count = bookmark.children().len();
            if count == 1 {
                "1 item".to_owned()
            } else {
                format!("{count} items")
            }
        }
    };
    let title = widgets::row_title(bookmark.label(), theme)
        .single_line()
        .truncate()
        .shrink();
    let copy = if stacked {
        widgets::stacked_copy(title, detail, theme)
    } else {
        row()
            .gap(theme::PAGE_ROW_GAP)
            .center_y()
            .child(title.w(0.0).grow(1.0).min_w(0.0))
            .child(
                text(detail)
                    .font(type_::BODY)
                    .color(theme.text_muted)
                    .single_line()
                    .truncate()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0),
            )
    };
    let name = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S2)
        .center_y()
        .child(crate::ui::bookmarks::mark(state, bookmark, theme))
        .child(copy.grow(1.0).min_w(0.0));
    let folder = bookmark.is_folder();
    let selected = state.bookmarks.page.selected(id);
    let mut row = row()
        .key(format!("bookmarks-row-{}", id.get()))
        .w_full()
        .center_y()
        .px(theme::PAGE_GROUP_PADDING - space::S1)
        .gap(space::S2)
        .radius(theme::ROW_RADIUS)
        .continuous_corners()
        .hover(theme.hover)
        .focusable(true)
        .focus_ring(theme::FOCUS_WIDTH, -1.0, theme.focus)
        .role("button")
        .label(bookmark.label())
        .checked(selected)
        .children(state.bookmarks.page.editing_multiple.then(|| {
            Checkbox::new(selected)
                .label(format!("Select {}", bookmark.label()))
                .hide_label()
                .on_toggle_tx(move |state: &mut AppState, tx| {
                    state.bookmarks.page.select_row(id, tx.mods());
                })
                .build(kit)
                .key(format!("bookmarks-select-{}", id.get()))
        }))
        .child(name)
        .child(row_menu(state, bookmarks, bookmark, theme, &mut Vec::new()))
        .on_secondary_press(move |state: &mut AppState, _, _| {
            selection::show_menu(state, id);
        })
        .on_press_tx(move |state: &mut AppState, tx| {
            if state.bookmarks.page.select_row(id, tx.mods()) {
                return;
            }
            if folder {
                select_folder(state, id, tx);
                tx.scroll_into_view(format!("bookmarks-folder-{}", id.get()));
                // The row goes with the list it was in, so the keyboard goes on from the folder's
                // first bookmark, or from the folder in the tree when nothing is in it.
                if tx.by_keys() {
                    let first = state
                        .bookmarks()
                        .get(id)
                        .and_then(|folder| folder.children().first())
                        .map(|bookmark| format!("bookmarks-row-{}", bookmark.id.get()));
                    let next = first.unwrap_or_else(|| format!("bookmarks-folder-{}", id.get()));
                    tx.focus_when_shown(next, true);
                }
            } else {
                state.open_bookmark(id, false, tx);
            }
        });
    row = controls::row_selection(row, theme, selected);
    if !folder {
        row =
            row.on_middle_press(move |state: &mut AppState, tx| state.open_bookmark(id, true, tx));
    }
    let site = if searching {
        drag::Site::Search
    } else {
        drag::Site::Row
    };
    drag::attach(row, state, bookmark, site, theme)
}

/// A row's More menu: open, edit, add to Favourites, move up or down, and delete.
fn row_menu(
    state: &AppState,
    bookmarks: &Bookmarks,
    bookmark: &Bookmark,
    theme: &Theme,
    overlays: &mut Vec<El>,
) -> El {
    let id = bookmark.id;
    let open = state.bookmarks.row_menu == Some(id);
    let trigger = controls::icon_button(
        &format!("bookmarks-more-{}", id.get()),
        &format!("More for {}", bookmark.label()),
        &icons::MORE,
        theme::CLOSE_BUTTON,
        theme,
    )
    .focusable(true)
    .on_press(move |state: &mut AppState| {
        selection::show_menu(state, id);
    });
    let mut menu = Menu::new(format!("bookmarks-menu-{}", id.get()))
        .trigger(trigger)
        .open(open)
        .on_close(|state: &mut AppState| state.bookmarks.row_menu = None);
    if !open {
        return menu.build(state, theme, overlays);
    }
    if state.bookmarks.page.selected(id) && state.bookmarks.page.selected_count() > 1 {
        let count = bookmarks
            .selected_urls(&state.bookmarks.page.selection())
            .count();
        if count > 0 {
            menu = menu
                .item(
                    MenuItem::new(format!("Open All in New Tabs ({count})"))
                        .on_select(AppState::open_selected_bookmarks),
                )
                .separator();
        }
        return menu
            .item(MenuItem::new("Move to Folder…").on_select(AppState::choose_bookmark_destination))
            .item(MenuItem::new("Delete").on_select_tx(AppState::delete_selected_bookmarks))
            .build(state, theme, overlays);
    }
    let close = |state: &mut AppState| state.bookmarks.row_menu = None;
    if bookmark.is_folder() {
        menu = menu.item(MenuItem::new("Open All in New Tabs").on_select(
            move |state: &mut AppState| {
                close(state);
                state.open_bookmark_folder(id);
            },
        ));
    } else {
        menu = menu.item(
            MenuItem::new("Open in New Tab")
                .icon(&icons::OPEN_TAB)
                .on_select_tx(move |state: &mut AppState, tx| {
                    close(state);
                    state.open_bookmark(id, true, tx);
                }),
        );
        // Private windows keep no favourites.
        if !state.browser.private {
            menu = menu.item(MenuItem::new("Add to Favourites").on_select(
                move |state: &mut AppState| {
                    close(state);
                    state.add_bookmark_to_favourites(id);
                },
            ));
        }
    }
    let (parent, index) = bookmarks.parent(id).unwrap_or((BookmarkId::BAR, 0));
    let (move_label, destination) = if parent == BookmarkId::BAR {
        ("Move to Other Bookmarks", BookmarkId::OTHER)
    } else {
        ("Move to Bookmarks Bar", BookmarkId::BAR)
    };
    let count = bookmarks
        .get(parent)
        .map_or(0, |folder| folder.children().len());
    menu = menu
        .separator()
        .item(
            MenuItem::new("Edit…").on_select(move |state: &mut AppState| {
                close(state);
                state.edit_bookmark(id, BookmarkEditorOrigin::Page);
            }),
        )
        .item(MenuItem::new(move_label).on_select(move |state| {
            close(state);
            state.move_bookmark(id, destination, usize::MAX);
        }))
        .item(MenuItem::new("Move Up").disabled(index == 0).on_select(
            move |state: &mut AppState| {
                close(state);
                state.move_bookmark(id, parent, index.saturating_sub(1));
            },
        ))
        .item(
            MenuItem::new("Move Down")
                .disabled(index + 1 >= count)
                .on_select(move |state: &mut AppState| {
                    close(state);
                    state.move_bookmark(id, parent, index + 1);
                }),
        )
        .separator()
        .item(MenuItem::new("Delete").icon(&icons::CLOSE).on_select_tx(
            move |state: &mut AppState, tx| {
                close(state);
                state.remove_bookmark_with_toast(id, tx);
            },
        ));
    menu.build(state, theme, overlays)
}

fn edit_dialog(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) {
    let kit = theme.dialog_kit();
    let mut body_layer = Vec::new();
    let body = crate::ui::bookmarks::editor(state, theme, &mut body_layer);
    Dialog::new("bookmarks-edit", "Edit Bookmark")
        .open(true)
        .fit()
        .on_close(|state: &mut AppState| state.close_bookmark_editor())
        .child(
            col()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .child(body),
        )
        .build(&kit, overlays);
    overlays.extend(body_layer);
}
