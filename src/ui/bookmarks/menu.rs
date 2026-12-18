// SPDX-License-Identifier: GPL-3.0-only

//! The toolbar's bookmarks button and its menu.

use elaris_ui::{Align, El, Side, el, icon};

use crate::app::AppState;
use crate::shortcuts::Shortcut;
use crate::ui::components::controls;
use crate::ui::components::menu::{Menu, MenuItem};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};
use elaris_core::bookmarks::Bookmark;

use super::editor::EDITOR_TITLE;

fn glyph(glyph: &'static elaris_ui::Icon, theme: &Theme) -> El {
    icon(glyph, theme::ICON).color(theme.icon).a11y_hidden()
}

/// A bookmark's mark: its saved icon, the favicon of an open tab at its address, a page, or a
/// folder.
pub(in crate::ui) fn mark(state: &AppState, bookmark: &Bookmark, theme: &Theme) -> El {
    if bookmark.is_folder() {
        return glyph(&icons::FOLDER, theme);
    }
    if let Some(pixels) = state.bookmark_icon(bookmark) {
        return el()
            .size(theme::ICON, theme::ICON)
            .pixels(&pixels)
            .a11y_hidden();
    }
    let favicon = state
        .browser
        .tabs()
        .iter()
        .find(|tab| Some(tab.url.as_str()) == bookmark.url())
        .and_then(|tab| tab.favicon.as_ref());
    match favicon {
        Some(pixels) => el()
            .size(theme::ICON, theme::ICON)
            .pixels(pixels)
            .a11y_hidden(),
        None => glyph(&icons::PAGE, theme),
    }
}

/// A folder's links and subfolders as menu rows: a subfolder opens in the same menu, and `back`
/// names the folder a leading row returns to. Open All follows when the folder holds links.
fn folder_items(
    mut menu: Menu,
    state: &AppState,
    folder: &Bookmark,
    back: Option<String>,
    theme: &Theme,
) -> Menu {
    let id = folder.id;
    if let Some(back) = back {
        menu = menu
            .item(
                MenuItem::new(back)
                    .icon(&icons::BACK)
                    .on_select(|state: &mut AppState| {
                        state.bookmarks.open_folders.pop();
                    }),
            )
            .separator();
    }
    if folder.children().is_empty() {
        menu = menu.item(MenuItem::new("Empty").disabled(true));
    }
    for child in folder.children() {
        menu = menu.item(entry(state, child, theme));
    }
    if folder.children().iter().any(|child| !child.is_folder()) {
        menu = menu.separator().item(
            MenuItem::new("Open All in New Tabs")
                .on_select(move |state: &mut AppState| state.open_bookmark_folder(id)),
        );
    }
    menu
}

/// One bookmark as a menu row: a link opens, a folder opens within the menu.
fn entry(state: &AppState, bookmark: &Bookmark, theme: &Theme) -> MenuItem {
    let id = bookmark.id;
    let item = MenuItem::new(bookmark.label().to_owned()).lead(mark(state, bookmark, theme));
    if bookmark.is_folder() {
        item.on_select(move |state: &mut AppState| state.bookmarks.open_folders.push(id))
    } else {
        item.on_select_tx(move |state: &mut AppState, tx| state.open_bookmark(id, false, tx))
    }
}

/// The toolbar's bookmarks button. Its menu manages and adds bookmarks, and lists the Bookmarks
/// Bar with Other Bookmarks, whose folders open within it. `up` opens the menu above the button.
pub(in crate::ui) fn toolbar_button(
    state: &AppState,
    theme: &Theme,
    layer: &mut Vec<El>,
    up: bool,
) -> El {
    let open = state.bookmarks.sidebar_menu;
    let trigger = crate::ui::components::hover_highlight::attach(controls::icon_button_style(
        "bookmarks-button",
        "Bookmarks",
        &icons::STAR,
        theme::ICON_BUTTON,
        theme,
    ))
    .help("Bookmarks")
    .on_press(|state: &mut AppState| {
        state.bookmarks.sidebar_menu = !state.bookmarks.sidebar_menu;
        state.bookmarks.open_folders.clear();
    });
    let mut menu = Menu::new("bookmarks-sidebar-menu")
        .trigger(trigger)
        .open(open)
        .placement(if up { Side::Top } else { Side::Bottom }, Align::Start)
        .min_width(theme::BOOKMARKS_MENU_WIDTH)
        .on_close(|state: &mut AppState| {
            state.bookmarks.sidebar_menu = false;
            state.bookmarks.open_folders.clear();
        });
    if !open {
        return menu.build(state, theme, layer);
    }
    let stack = &state.bookmarks.open_folders;
    if let Some(folder) = stack
        .last()
        .and_then(|id| state.bookmarks().get(*id).cloned())
    {
        let back = if stack.len() > 1 {
            state
                .bookmarks()
                .get(stack[stack.len() - 2])
                .map_or_else(String::new, |above| above.label().to_owned())
        } else {
            "Bookmarks".to_owned()
        };
        return folder_items(menu, state, &folder, Some(back), theme).build(state, theme, layer);
    }
    let has_page = state
        .browser
        .active_tab()
        .is_some_and(|tab| !tab.is_internal() && !tab.url.is_empty() && tab.url != "about:blank");
    let close = |state: &mut AppState| state.bookmarks.sidebar_menu = false;
    menu = menu
        .item(
            MenuItem::new("Search Bookmarks")
                .shortcut_of(Shortcut::SearchBookmarks)
                .on_select_tx(move |state: &mut AppState, tx| {
                    close(state);
                    crate::app::search_bookmarks(state, tx);
                }),
        )
        .item(
            MenuItem::new("Manage Bookmarks")
                .shortcut_of(Shortcut::OpenBookmarks)
                .on_select_tx(move |state: &mut AppState, tx| {
                    close(state);
                    crate::app::open_bookmarks(state, tx);
                }),
        )
        .separator()
        .item(
            MenuItem::new("Add Bookmark")
                .shortcut_of(Shortcut::BookmarkPage)
                .disabled(!has_page)
                .on_select_tx(move |state: &mut AppState, tx| {
                    close(state);
                    state.bookmark_active_tab_with_toast(tx);
                    tx.focus(EDITOR_TITLE, false);
                }),
        )
        .item(
            MenuItem::new("Bookmark All Tabs…")
                .shortcut_of(Shortcut::BookmarkAllTabs)
                .on_select_tx(move |state: &mut AppState, tx| {
                    close(state);
                    state.bookmark_all_tabs(tx);
                }),
        );
    let bookmarks = state.bookmarks();
    let [bar, other] = bookmarks.roots();
    if !bar.children().is_empty() || !other.children().is_empty() {
        menu = menu.separator();
    }
    for item in bar.children() {
        menu = menu.item(entry(state, item, theme));
    }
    if !other.children().is_empty() {
        menu = menu.item(entry(state, other, theme));
    }
    drop(bookmarks);
    menu.build(state, theme, layer)
}
