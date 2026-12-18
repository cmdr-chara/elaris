// SPDX-License-Identifier: GPL-3.0-only

//! Delete Folder: an empty folder goes at once. One with tabs asks first, unless that is turned
//! off in Settings; then every page inside the folder is asked whether it may
//! unload, as closing tabs asks, and only when all agree does the folder close with its
//! subfolders and tabs. The toast that follows holds a snapshot of the folder, and its Undo
//! builds the folder again from new tabs, leaving out any tab Reopen Closed Tab already brought
//! back. Ungroup, by contrast, keeps the tabs.

use std::time::Instant;

use elaris_ui::Tx;

use super::tabs::CloseAction;
use std::rc::Rc;

use super::state::ClosedOverflow;
use super::{AppState, RECENTLY_CLOSED_LIMIT, RecentlyClosedTab};
use crate::browser::folders::FolderSnapshot;
use crate::omnibox;
use crate::tab::{FolderId, Tab, TabId};
use crate::toast::Toast;
use crate::ui::icons;

/// Shared by the transient Undo toast and the window's close history.
pub(super) struct ClosedFolder {
    snapshot: FolderSnapshot,
    pub(super) remembered: Vec<(TabId, RecentlyClosedTab)>,
    shown: Option<TabId>,
    restored: std::cell::Cell<bool>,
}

impl AppState {
    /// The tabs Delete Folder closes: every tab inside `folder`, in sidebar order.
    pub(crate) fn folder_close_targets(&self, folder: FolderId) -> Vec<TabId> {
        self.browser.folder_tabs(folder).map(Tab::id).collect()
    }

    /// Delete Folder: removes an empty `folder` at once, and asks before closing one with tabs
    /// while the setting says to.
    pub(crate) fn ask_delete_folder(&mut self, folder: FolderId, tx: &mut Tx) {
        if self.folder_close_targets(folder).is_empty() {
            self.delete_empty_folder(folder);
        } else if self.settings.confirm_folder_delete {
            self.folder_close_prompt = Some(folder);
            self.folder_close_dont_ask = false;
        } else {
            self.close_folder(folder, tx);
        }
    }

    /// The tabs and subfolders at any depth Delete Folder would close with `folder`.
    pub(crate) fn folder_delete_counts(&self, folder: FolderId) -> (usize, usize) {
        let tabs = self.folder_close_targets(folder).len();
        let folders = self.browser.folders_within(folder).len().saturating_sub(1);
        (tabs, folders)
    }

    /// The folder the close confirmation is asking about, while it still holds tabs.
    pub(crate) fn folder_close_prompt(&self) -> Option<FolderId> {
        self.folder_close_prompt
            .filter(|folder| self.browser.folder_tabs(*folder).next().is_some())
    }

    pub(crate) fn cancel_folder_close(&mut self) {
        self.folder_close_prompt = None;
    }

    /// The confirmed close: asks every page inside `folder` whether it may unload. Nothing
    /// closes unless all agree and the folder's tabs stay the same meanwhile.
    pub(crate) fn close_folder(&mut self, folder: FolderId, tx: &mut Tx) {
        self.folder_close_prompt = None;
        let targets = self.folder_close_targets(folder);
        if !targets.is_empty() {
            self.begin_close(targets, CloseAction::Folder { folder });
        }
        self.show_folder_closed_toasts(tx);
        tx.animated();
    }

    pub(super) fn show_folder_closed_toasts(&mut self, tx: &mut Tx) {
        for toast in std::mem::take(&mut self.folder_closed_toasts) {
            self.toasts.show(tx, toast);
        }
    }

    /// Carries out an approved close: moves off the active tab when it is closing, closes the
    /// tabs and the folder, and shows a toast whose Undo builds the folder again.
    pub(super) fn finish_folder_close(
        &mut self,
        folder: FolderId,
        targets: Vec<TabId>,
        started: Instant,
    ) {
        if self.folder_close_targets(folder) != targets {
            return;
        }
        let Some(snapshot) = self.browser.snapshot_folder(folder) else {
            return;
        };
        if let Some(active) = self
            .browser
            .active_tab()
            .map(Tab::id)
            .filter(|active| targets.contains(active))
        {
            let pane = self.browser.split.and_then(|split| {
                split
                    .panes()
                    .iter()
                    .flatten()
                    .copied()
                    .find(|tab| !targets.contains(tab))
            });
            let next = pane.or_else(|| {
                self.browser
                    .neighbour_outside_split(active, |tab| !targets.contains(&tab.id()))
            });
            if pane.is_none() {
                self.browser.park_split();
            }
            match next {
                Some(next) => self.activate(next),
                None => {
                    self.browser.show_no_tab();
                    self.refresh_active_page();
                }
            }
        }
        let shown = self.browser.active_tab().map(Tab::id);
        let kept = RECENTLY_CLOSED_LIMIT
            .saturating_sub(targets.len())
            .min(self.recently_closed.len());
        let overflow: ClosedOverflow = self.closed_overflow.upgrade().unwrap_or_default();
        self.closed_overflow = Rc::downgrade(&overflow);
        overflow
            .borrow_mut()
            .extend_from_slice(&self.recently_closed[kept..]);
        let remembered = self.close_approved(targets, started);
        self.delete_empty_folder(folder);
        self.sync_find_tab();
        if self.browser.tabs().is_empty() {
            self.open_omnibox(omnibox::Mode::New);
        }
        let message = match remembered.len() {
            1 => format!("Deleted \u{201c}{}\u{201d} and 1 tab", snapshot.name()),
            count => format!(
                "Deleted \u{201c}{}\u{201d} and {count} tabs",
                snapshot.name()
            ),
        };
        let closed = Rc::new(ClosedFolder {
            snapshot,
            remembered,
            shown,
            restored: Default::default(),
        });
        self.remember_layout(super::tab_rescue::ClosedLayout::Folder(Rc::clone(&closed)));
        let toast = Toast::new(message).icon(&icons::FOLDER).action(
            "Undo",
            move |state: &mut AppState, tx: &mut Tx| {
                state.undo_folder_close(&closed, &overflow, false, tx);
            },
        );
        self.folder_closed_toasts.push(toast);
    }

    /// Builds a closed folder again as new tabs that load once shown, and marks their reopen
    /// entries reopened so they cannot come back twice. Entries folder closes pushed out that
    /// nothing has reopened since take back their places, newest first.
    /// A tab already reopened stays where it is and is not built again. The tab that was active
    /// comes back on screen for the shortcut; a toast won't steal focus after moving on.
    pub(super) fn undo_folder_close(
        &mut self,
        closed: &ClosedFolder,
        overflow: &ClosedOverflow,
        via_shortcut: bool,
        tx: &mut Tx,
    ) -> bool {
        let ClosedFolder {
            snapshot,
            remembered,
            shown,
            restored,
        } = closed;
        let Some((_, first)) = remembered.first() else {
            return false;
        };
        if restored.get() || !self.enter_reopen_space(first.space, tx) {
            return false;
        }
        let reopened: Vec<TabId> = remembered
            .iter()
            .filter(|(_, entry)| entry.reopened.get())
            .map(|(tab, _)| *tab)
            .collect();
        let snapshot = snapshot.without(&reopened);
        let Some((_, copies)) = self.browser.build_folder(&snapshot) else {
            self.toasts.show(
                tx,
                format!("Couldn\u{2019}t reopen \u{201c}{}\u{201d}", snapshot.name()),
            );
            return false;
        };
        restored.set(true);
        self.closed_layouts.retain(|layout| !matches!(layout, super::tab_rescue::ClosedLayout::Folder(other) if std::ptr::eq(other.as_ref(), closed)));
        self.rebind_closed_tabs(&copies);
        // A tab that could not be built keeps its reopen entry.
        for (_, entry) in remembered
            .iter()
            .filter(|(tab, _)| copies.contains_key(tab))
        {
            self.recently_closed.retain(|closed| !closed.is(entry));
            entry.reopened.set(true);
        }
        let mut overflow = overflow.borrow_mut();
        let mut entries = std::mem::take(&mut self.recently_closed);
        entries.append(&mut overflow);
        entries.retain(|entry| !entry.reopened.get());
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.order));
        *overflow = entries.split_off(RECENTLY_CLOSED_LIMIT.min(entries.len()));
        drop(overflow);
        self.recently_closed = entries;
        // Activating would drop the copy into an open split picker.
        if let Some(active) = snapshot.active().and_then(|active| copies.get(&active))
            && (via_shortcut || self.browser.active_tab().map(Tab::id) == *shown)
            && !self.has_split_picker()
        {
            self.omnibox.close();
            self.activate(*active);
        }
        match snapshot.tab_count() - copies.len() {
            0 => {}
            1 => self.toasts.show(
                tx,
                format!(
                    "Couldn\u{2019}t reopen 1 tab from \u{201c}{}\u{201d}",
                    snapshot.name()
                ),
            ),
            left => self.toasts.show(
                tx,
                format!(
                    "Couldn\u{2019}t reopen {left} tabs from \u{201c}{}\u{201d}",
                    snapshot.name()
                ),
            ),
        }
        tx.animated();
        true
    }
}
