// SPDX-License-Identifier: GPL-3.0-only

//! Folder actions behind the sidebar's folder rows and tab menu.

use elaris_ui::{PointerPress, TextEdit, Tx};

use super::AppState;
use super::tabs::CloseAction;
use crate::browser::folders::{DEFAULT_FOLDER_NAME, FolderSort, Line};
use crate::tab::{FolderId, TabId, TabSection};
use crate::toast::Toast;
use crate::ui::icons;
use crate::ui::split_tabs;

/// The key of a folder's inline name field.
pub(crate) fn rename_key(folder: FolderId) -> String {
    format!("folder-name-{}", folder.raw())
}

impl AppState {
    /// The tabs that move with `tab`: its whole split when the split shares its section and
    /// folder.
    fn folder_unit(&self, tab: TabId) -> Vec<TabId> {
        self.browser
            .tab(tab)
            .and_then(|found| split_tabs::members(self, found.section(), tab))
            .unwrap_or_else(|| vec![tab])
    }

    /// Puts `tab`, with its split, in a new folder where it stands, then opens the folder's name
    /// field.
    pub(crate) fn new_folder_with_tab(&mut self, tab: TabId, tx: &mut Tx) {
        let unit = self.folder_unit(tab);
        if let Some(folder) = self.browser.create_folder(&unit, DEFAULT_FOLDER_NAME) {
            self.start_folder_rename(folder, tx);
        }
    }

    /// Opens `folder`'s inline name field with its name selected, keeping any rename in progress.
    pub(crate) fn start_folder_rename(&mut self, folder: FolderId, tx: &mut Tx) {
        self.commit_folder_rename();
        let Some(name) = self.browser.folder(folder).map(|found| found.name.clone()) else {
            return;
        };
        let mut input = TextEdit::new(name);
        input.anchor = 0;
        input.focus = input.text.len();
        self.folder_name_input = input;
        self.renaming_folder = Some(folder);
        tx.focus(rename_key(folder), true);
    }

    /// Names the folder being renamed from its field. An empty name falls back to the default.
    pub(crate) fn commit_folder_rename(&mut self) {
        if let Some(folder) = self.renaming_folder.take() {
            self.browser
                .rename_folder(folder, &self.folder_name_input.text);
            self.folder_name_input = TextEdit::default();
        }
    }

    pub(crate) fn cancel_folder_rename(&mut self) {
        self.renaming_folder = None;
        self.folder_name_input = TextEdit::default();
    }

    /// Shows or hides `folder`'s tabs, the one on screen included.
    pub(crate) fn toggle_folder(&mut self, folder: FolderId) {
        if let Some(collapsed) = self.browser.folder(folder).map(|found| found.collapsed) {
            self.browser.set_folder_collapsed(folder, !collapsed);
        }
    }

    /// Moves `tab`, with its split, to the end of `folder` in the same section.
    pub(crate) fn move_tab_into_folder(&mut self, tab: TabId, folder: FolderId) {
        let unit = self.folder_unit(tab);
        self.browser.move_into_folder(&unit, folder);
    }

    /// Takes `tab`, with its split, out of its folder to just past the folder's end.
    pub(crate) fn move_tab_out_of_folder(&mut self, tab: TabId) {
        let unit = self.folder_unit(tab);
        self.browser.move_out_of_folder(&unit);
    }

    /// Removes `folder`, keeping its tabs where they are.
    pub(crate) fn ungroup_folder(&mut self, folder: FolderId) {
        if self.renaming_folder == Some(folder) {
            self.cancel_folder_rename();
        }
        self.browser.ungroup_folder(folder);
    }

    /// Adds an empty folder at the end of `parent`, or of `section`'s root, and opens its name
    /// field.
    pub(crate) fn new_empty_folder(
        &mut self,
        section: TabSection,
        parent: Option<FolderId>,
        tx: &mut Tx,
    ) {
        if let Some(parent) = parent {
            self.browser.set_folder_collapsed(parent, false);
        }
        if let Some(folder) = self
            .browser
            .create_empty_folder(section, parent, DEFAULT_FOLDER_NAME)
        {
            self.start_folder_rename(folder, tx);
        }
    }

    /// Opens a New Tab at the end of `folder`, which opens if it was collapsed.
    pub(crate) fn new_tab_in_folder(&mut self, folder: FolderId, tx: &mut Tx) {
        if self.browser.folder_section(folder) != Some(TabSection::Regular) {
            return;
        }
        let before = self.browser.active_tab().map(|tab| tab.id());
        super::new_tab(self, tx);
        let Some(tab) = self.browser.active_tab().map(|tab| tab.id()) else {
            return;
        };
        if Some(tab) != before {
            self.browser.set_folder_collapsed(folder, false);
            self.browser.move_into_folder(&[tab], folder);
        }
    }

    /// Moves `folder` whole to the end of `parent`, or of its section's root.
    pub(crate) fn move_folder_into(&mut self, folder: FolderId, parent: Option<FolderId>) {
        self.browser.move_folder(folder, parent, usize::MAX);
    }

    pub(crate) fn sort_folder(&mut self, folder: FolderId, sort: FolderSort) {
        self.browser.sort_folder(folder, sort);
    }

    /// Copies `folder`, its subfolders and tabs just past it. The tab copies wait to load until
    /// shown, so nothing on screen changes. Says so when a tab could not be copied.
    pub(crate) fn duplicate_folder(&mut self, folder: FolderId, tx: &mut Tx) {
        if self.is_mini() {
            return;
        }
        let name = self.browser.folder(folder).map(|found| found.name.clone());
        let message = match (self.browser.duplicate_folder(folder), name) {
            (Some((_, 0)), _) | (_, None) => return,
            (Some((_, 1)), Some(name)) => {
                format!("Couldn\u{2019}t copy 1 tab from \u{201c}{name}\u{201d}")
            }
            (Some((_, left)), Some(name)) => {
                format!("Couldn\u{2019}t copy {left} tabs from \u{201c}{name}\u{201d}")
            }
            (None, Some(name)) => format!("Couldn\u{2019}t duplicate \u{201c}{name}\u{201d}"),
        };
        self.toasts.show(tx, message);
    }

    /// The addresses inside `folder` in sidebar order, one per line, or as a Markdown list of
    /// links named as the sidebar names the tabs. Tabs with no address to show, such as New
    /// Tab, are left out; `None` when that leaves nothing.
    pub(crate) fn folder_links(&self, folder: FolderId, markdown: bool) -> Option<String> {
        let links: Vec<String> = self
            .browser
            .folder_tabs(folder)
            .filter_map(|tab| {
                let url = tab.display_address()?;
                Some(if markdown {
                    markdown_link(tab.label(), url)
                } else {
                    url.to_owned()
                })
            })
            .collect();
        (!links.is_empty()).then(|| links.join("\n"))
    }

    /// Whether `folder` holds any address [`Self::folder_links`] would copy.
    pub(crate) fn has_folder_links(&self, folder: FolderId) -> bool {
        self.browser
            .folder_tabs(folder)
            .any(|tab| tab.display_address().is_some())
    }

    /// Copies [`Self::folder_links`]. A folder with no address leaves the clipboard alone.
    pub(crate) fn copy_folder_links(&mut self, folder: FolderId, markdown: bool, tx: &mut Tx) {
        let Some(text) = self.folder_links(folder, markdown) else {
            return;
        };
        let message = match text.lines().count() {
            1 => "Copied 1 link".to_owned(),
            count => format!("Copied {count} links"),
        };
        tx.copy(text);
        self.toasts.show(tx, Toast::new(message).icon(&icons::COPY));
    }

    /// Removes `folder` when no tab is left in it or in its subfolders.
    pub(crate) fn delete_empty_folder(&mut self, folder: FolderId) {
        if self
            .renaming_folder
            .is_some_and(|renaming| self.browser.folder_within(renaming, folder))
        {
            self.cancel_folder_rename();
        }
        self.browser.delete_empty_folder(folder);
    }

    /// The tabs Unload All Tabs puts to sleep: the awake web pages anywhere inside `folder`.
    pub(crate) fn folder_unload_targets(&self, folder: FolderId) -> Vec<TabId> {
        if !self.browser.supports_sleep() {
            return Vec::new();
        }
        self.browser
            .folder_tabs(folder)
            .filter(|tab| !tab.asleep && !tab.engine.sleep_requested && !tab.is_internal())
            .map(|tab| tab.id())
            .collect()
    }

    /// Unloads every awake tab inside `folder` once all their pages agree, as Zen's Unload All
    /// Tabs does, keeping the tabs, their pages and splits. Tabs already asleep stay as they are.
    pub(crate) fn unload_folder(&mut self, folder: FolderId) {
        if !self.browser.engine_ready() || self.browser.private || self.is_mini() {
            return;
        }
        let targets = self.folder_unload_targets(folder);
        if !targets.is_empty() {
            self.begin_close(targets, CloseAction::Unload { folder });
        }
    }

    /// Carries out an approved unload: moves off the targets once, onto an awake tab whose split
    /// holds none of them, else the blank page, then sleeps them and closes the folder.
    pub(super) fn finish_folder_unload(&mut self, folder: FolderId, targets: &[TabId]) {
        if self.folder_unload_targets(folder) != targets {
            return;
        }
        let visible = self.browser.visible_tabs();
        if targets.iter().any(|tab| visible.contains(&Some(*tab))) {
            let next = self
                .browser
                .active_tab()
                .map(|tab| tab.id())
                .and_then(|active| {
                    self.browser.neighbour_outside_split(active, |tab| {
                        !tab.asleep
                            && !tab.engine.sleep_requested
                            && !self
                                .browser
                                .split_members(tab.id())
                                .iter()
                                .chain([&tab.id()])
                                .any(|member| targets.contains(member))
                    })
                });
            self.browser.park_split();
            match next {
                Some(next) => self.activate(next),
                None => {
                    self.browser.show_no_tab();
                    self.sync_find_tab();
                    self.refresh_active_page();
                }
            }
        }
        for &tab in targets {
            self.force_sleep_off_screen(tab);
        }
        self.browser.set_folder_collapsed(folder, true);
    }

    /// `section`'s folder outline.
    pub(crate) fn folder_outline(&self, section: TabSection) -> Vec<Line> {
        self.browser.outline(section)
    }

    /// Gives the tab drag the current folder outlines, which drops land in.
    pub(crate) fn sync_folder_outline(&mut self) {
        self.tab_drag.set_collapsed_folders(self.browser.folders());
        for section in [TabSection::Pinned, TabSection::Regular] {
            let lines = self.folder_outline(section);
            self.tab_drag.set_outline(section, lines);
        }
    }

    /// Opens the menu for `folder`'s row.
    pub(crate) fn open_folder_menu(&mut self, folder: FolderId, point: PointerPress) {
        self.open_context_menu(None, point);
        self.context_folder = Some(folder);
    }

    /// The folder whose menu is open, if the sidebar menu belongs to one.
    pub(crate) fn context_folder(&self) -> Option<FolderId> {
        self.context_menu.and(self.context_folder)
    }

    /// Swaps the open folder menu for `folder`'s icon and colour picker, at the same place.
    pub(crate) fn customize_folder(&mut self, folder: FolderId) {
        if let Some((_, point)) = self.context_menu {
            self.dismiss_context_menu();
            self.folder_style_picker = Some((folder, point));
        }
    }

    /// The folder whose picker is open and where, while the folder still exists.
    pub(crate) fn folder_style_picker(&self) -> Option<(FolderId, PointerPress)> {
        self.folder_style_picker
            .filter(|(folder, _)| self.browser.folder(*folder).is_some())
    }

    pub(crate) fn close_folder_style_picker(&mut self) {
        self.folder_style_picker = None;
    }
}

/// A Markdown list item linking `label` to `url`, escaped so neither breaks the link.
fn markdown_link(label: &str, url: &str) -> String {
    let mut text = String::with_capacity(label.len() + url.len() + 6);
    text.push_str("- [");
    for c in label.chars() {
        match c {
            '\\' | '[' | ']' | '*' | '_' | '`' | '<' | '>' => {
                text.push('\\');
                text.push(c);
            }
            '\n' | '\r' => text.push(' '),
            c => text.push(c),
        }
    }
    text.push_str("](");
    for c in url.chars() {
        match c {
            ' ' => text.push_str("%20"),
            '(' => text.push_str("%28"),
            ')' => text.push_str("%29"),
            '<' => text.push_str("%3C"),
            '>' => text.push_str("%3E"),
            c => text.push(c),
        }
    }
    text.push(')');
    text
}
