// SPDX-License-Identifier: GPL-3.0-only

//! Bookmarks in the window's chrome: the star in the address field with its editor, and the
//! toolbar's bookmarks menu.

mod editor;
mod menu;

pub(in crate::ui) use editor::{editor, star};
pub(in crate::ui) use menu::{mark, toolbar_button};

#[cfg(test)]
mod tests {
    use elaris_ui::{Env, Runtime};

    use super::editor::EDITOR_TITLE;
    use crate::app::AppState;
    use elaris_core::{bookmarks::BookmarkId, settings::ToolbarItem};

    fn runtime(bookmarked: bool) -> Runtime<AppState> {
        let mut state = AppState::new(Some("https://example.com/"));
        if bookmarked {
            state.bookmark_active_tab();
            state.close_bookmark_editor();
        }
        let mut runtime = Runtime::new(state, super::super::view, (1000.0, 640.0), Env::default());
        runtime.poll = Some(crate::app::poll);
        runtime.frame(0.0);
        runtime
    }

    #[test]
    fn the_star_opens_the_editor() {
        let mut runtime = runtime(false);
        // In the sidebar the address field's buttons show under the pointer.
        runtime.update(|state, _| state.sidebar.pointer_inside = true);
        runtime.frame(0.01);
        let ([x, y, w, h], _) = runtime
            .presented("bookmark-star")
            .expect("the star shows for a web page");
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.016);
        runtime.frame(0.5);
        assert!(runtime.state.bookmarks.editor.is_some());
        assert!(runtime.presented(EDITOR_TITLE).is_some());
    }

    #[test]
    fn the_bookmarks_page_lists_the_open_folder() {
        let mut runtime = runtime(true);
        let id = runtime.state.bookmarks().bar()[0].id;
        runtime.update(crate::app::open_bookmarks);
        runtime.frame(0.016);
        runtime.frame(0.5);
        assert!(
            runtime
                .presented(&format!("bookmarks-row-{}", id.get()))
                .is_some()
        );
        assert!(
            runtime
                .presented(&format!("bookmarks-folder-{}", BookmarkId::OTHER.get()))
                .is_some()
        );
    }

    fn with_sidebar_bookmarks(runtime: &mut Runtime<AppState>) {
        runtime.update(|state, _| {
            state.settings.toolbar.end.insert(1, ToolbarItem::Bookmarks);
        });
        runtime.frame(0.01);
    }

    fn menu_labels(runtime: &Runtime<AppState>) -> Vec<String> {
        runtime
            .elements()
            .into_iter()
            .filter(|element| {
                element.role == "menuitem"
                    && !element.exiting
                    && element
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("bookmarks-sidebar-menu"))
            })
            .filter_map(|element| element.label)
            .collect()
    }

    #[test]
    fn the_sidebar_star_lists_actions_then_bookmarks_and_opens_folders_within() {
        let mut runtime = runtime(true);
        assert!(runtime.presented("bookmarks-button").is_none());
        with_sidebar_bookmarks(&mut runtime);
        runtime.update(|state, _| {
            let mut bookmarks = state.bookmarks();
            let folder = bookmarks
                .add_folder(BookmarkId::OTHER, "Reading", 0)
                .unwrap();
            bookmarks
                .add_link(folder, "Docs", "https://docs.rs/", 0)
                .unwrap();
        });
        let ([x, y, w, h], _) = runtime
            .presented("bookmarks-button")
            .expect("the vertical sidebar has a bookmarks button");
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.016);
        runtime.frame(0.5);
        let labels = menu_labels(&runtime);
        let title = runtime.state.bookmarks().bar()[0].label().to_owned();
        assert_eq!(title, "example.com");
        assert_eq!(
            labels,
            [
                "Search Bookmarks",
                "Manage Bookmarks",
                "Add Bookmark",
                "Bookmark All Tabs…",
                title.as_str(),
                "Other Bookmarks"
            ]
        );

        runtime.update(|state, _| state.bookmarks.open_folders.push(BookmarkId::OTHER));
        runtime.frame(0.6);
        runtime.frame(1.2);
        assert_eq!(menu_labels(&runtime), ["Bookmarks", "Reading"]);
    }

    #[test]
    fn the_sidebar_menu_tracks_the_hovered_row() {
        let mut runtime = runtime(true);
        with_sidebar_bookmarks(&mut runtime);
        runtime.update(|state, _| state.bookmarks.sidebar_menu = true);
        runtime.frame(0.016);
        runtime.frame(0.5);
        let row = runtime
            .elements()
            .into_iter()
            .find(|element| {
                element.role == "menuitem"
                    && element
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("bookmarks-sidebar-menu-item"))
            })
            .and_then(|element| element.key)
            .unwrap();
        let ([x, y, w, h], _) = runtime.presented(&row).unwrap();
        runtime.pointer_move(x + w / 2.0, y + h / 2.0);
        runtime.frame(0.6);
        runtime.frame(0.7);
        assert_eq!(
            runtime.state.context_menu_highlight.as_deref(),
            Some(row.as_str())
        );
    }
}
