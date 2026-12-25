// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;
use std::time::{Duration, Instant};

use elaris_ui::{PointerPress, Tx};

use super::{RECENTLY_CLOSED_LIMIT, RecentlyClosedTab};
use crate::browser::{Browser, split::Split};
use crate::omnibox;
use crate::shortcuts::Shortcut;
use crate::tab::{FolderId, Tab, TabId, TabSection};
use crate::ui::viewport::{focus_key, page_focus_key};
use elaris_core::settings::PinnedClose;

/// How long a page may take to answer an unload check before it is closed anyway, so a hung or
/// crash-looping page can never keep its tab or window open.
const CLOSE_DECISION_TIMEOUT: Duration = Duration::from_secs(2);

pub(super) enum CloseAction {
    SwitchProfile(elaris_core::context::ProfileId),
    Archive,
    Tabs {
        keep: Option<TabId>,
    },
    /// Puts a favourite or pinned tab back on its pinned page, asleep or loading it, and with
    /// `switch` shows another tab in its place.
    Reset {
        sleep: bool,
        switch: bool,
    },
    /// Puts a tab to sleep on the page it is on, as the user asked, and with `switch` shows the
    /// next tab in its place, even one that is asleep.
    Sleep {
        switch: bool,
    },
    /// Puts every awake tab in a folder, its subfolders included, to sleep, then closes it.
    /// Cancelled when the folder's awake tabs change while pages decide.
    Unload {
        folder: FolderId,
    },
    /// Closes a folder, its subfolders and every tab inside for good, offering Undo. Cancelled
    /// when the folder's tabs change while pages decide.
    Folder {
        folder: FolderId,
    },
    /// Closes the window, or approves this window's part of an app quit.
    Window {
        #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
        quit: bool,
    },
}

/// Targets stay open until the entire close request has been approved.
pub(super) struct ClosingTabs {
    targets: Vec<TabId>,
    action: CloseAction,
    checking: usize,
    cancelled: bool,
    started: Instant,
    /// When the page being checked was asked whether it may unload.
    pub(super) asked: Instant,
}

impl ClosingTabs {
    /// Whether a new request on `tab` must wait for this one: this one is checking or closing
    /// the tab, or keeps it and the new request would close it.
    fn blocks(&self, tab: TabId, closes: bool) -> bool {
        self.targets.contains(&tab)
            || closes
                && matches!(self.action, CloseAction::Tabs { keep: Some(keep) } if keep == tab)
    }

    fn checking(&self) -> TabId {
        self.targets[self.checking]
    }
}

impl super::AppState {
    /// Runs `operation` on the active tab, if there is one.
    pub(crate) fn with_active_tab(&mut self, operation: impl FnOnce(&mut Browser, TabId)) {
        if let Some(tab) = self.browser.active_tab().map(|tab| tab.id()) {
            operation(&mut self.browser, tab);
        }
    }

    /// Why the address or active page failed.
    pub(crate) fn status(&self) -> Option<&str> {
        self.address_error
            .as_deref()
            .or_else(|| self.browser.active_tab()?.error.as_deref())
    }

    #[cfg(target_os = "macos")]
    #[cfg_attr(elaris_ui = "linux", allow(dead_code))]
    pub(crate) fn can_reopen_closed_tab(&self) -> bool {
        !self.recently_closed.is_empty()
    }

    pub(crate) fn activate(&mut self, tab: TabId) {
        self.sync_omnibox_tab();
        crate::ui::dismiss_tab_preview(self);
        self.cancel_tab_drag();
        self.tab_selection.clear();
        self.browser.activate_tab(tab);
        self.sync_omnibox_tab();
        self.sync_downloads_filter();
        self.refresh_active_page();
    }

    /// Activates an Elaris page and requests motion when a native menu updates state off-frame.
    pub(crate) fn activate_internal_tab(&mut self, tab: TabId, tx: &mut Tx) {
        self.activate(tab);
        tx.animated();
    }

    pub(crate) fn choose_open_tab(&mut self, tab: TabId) {
        if let Some(split) = self.browser.displayed_split()
            && split.contains(tab)
            && let Some(side) = self.split_picker_side()
        {
            self.browser.cancel_split_picker(side);
        }
        self.activate(tab);
    }

    /// A click on a tab: Ctrl (Cmd on macOS) adds it to or drops it from the selection, which
    /// starts with the active tab; a plain click shows it.
    pub(crate) fn press_tab(&mut self, tab: TabId, tx: &mut Tx) {
        if tx.mods().cmd {
            if self.tab_selection.is_empty() {
                self.tab_selection
                    .extend(self.browser.active_tab().map(Tab::id));
            }
            if let Some(index) = self.tab_selection.iter().position(|id| *id == tab) {
                self.tab_selection.remove(index);
            } else {
                self.tab_selection.push(tab);
            }
            return;
        }
        self.choose_open_tab(tab);
        // The release that opened this tab's name field also presses the tab; keep the field.
        if self.renaming_tab != Some(tab) {
            tx.focus(focus_key(&self.browser), false);
        }
    }

    pub(crate) fn tab_selected(&self, tab: TabId) -> bool {
        self.tab_selection.contains(&tab)
    }

    /// The selected tabs in tab order, when there are at least two and the split view fits them.
    pub(crate) fn splittable_selection(&self) -> Option<Vec<TabId>> {
        let tabs: Vec<_> = self
            .browser
            .space_tabs()
            .map(Tab::id)
            .filter(|id| self.tab_selected(*id))
            .collect();
        let limit = self
            .browser
            .split_view_limit
            .min(crate::browser::split::MAX_PANES);
        (2..=limit).contains(&tabs.len()).then_some(tabs)
    }

    pub(crate) fn split_selected_tabs(&mut self) {
        let Some(tabs) = self.splittable_selection() else {
            return;
        };
        self.tab_selection.clear();
        self.cancel_tab_drag();
        self.dismiss_find();
        self.browser.begin_split(tabs[0], 0);
        for (side, tab) in tabs.iter().enumerate().skip(1) {
            self.browser.place_split(*tab, side);
        }
        self.browser.activate_tab(tabs[0]);
        self.refresh_active_page();
    }

    pub(crate) fn place_split_tab(&mut self, tab: TabId, side: usize) {
        self.browser.place_split(tab, side);
        self.refresh_active_page();
    }

    /// Split Left or Split Right with every pane in use: see [`crate::browser::Browser::split_to_edge`].
    pub(crate) fn split_tab_to_edge(&mut self, tab: TabId, left: bool) {
        self.browser.split_to_edge(tab, left);
        self.refresh_active_page();
    }

    /// Split Left and Split Right from a menu: moves `tab` to that edge of a full split on
    /// screen, or opens the split picker on the other side. True when the picker opened.
    pub(crate) fn split_to_side(&mut self, tab: TabId, left: bool) -> bool {
        let full = self
            .browser
            .displayed_split()
            .is_some_and(|split| split.panes().iter().all(Option::is_some));
        if full {
            self.split_tab_to_edge(tab, left);
        } else {
            self.begin_split_picker(tab, usize::from(!left));
        }
        !full
    }

    /// Remove Pane: see [`crate::browser::Browser::remove_from_split`]. A toast offers Undo.
    pub(crate) fn remove_split_pane(&mut self, tab: TabId, tx: &mut Tx) {
        self.change_split(tab, "Removed from split", tx, |browser| {
            browser.remove_from_split(tab)
        });
    }

    /// Exit Split View on the split holding `tab`, shown or not. A toast offers Undo.
    pub(crate) fn exit_split_of(&mut self, tab: TabId, tx: &mut Tx) {
        self.change_split(tab, "Split view closed", tx, |browser| {
            browser.exit_split_of(tab)
        });
    }

    /// Runs `edit` on the split holding `tab` and shows `message` with an Undo that puts the split
    /// back. Undo is separate from Reopen Closed Tab, and does nothing once the tabs moved on.
    fn change_split(
        &mut self,
        tab: TabId,
        message: &'static str,
        tx: &mut Tx,
        edit: impl FnOnce(&mut crate::browser::Browser),
    ) {
        let undo = self.browser.split_change(tab, edit);
        self.refresh_active_page();
        let Some(undo) = undo else {
            return;
        };
        let toast = crate::toast::Toast::new(message)
            .icon(&crate::ui::icons::SPLIT_VIEW)
            .action("Undo", move |state: &mut Self, tx| {
                if state.browser.undo_split_change(undo) {
                    state.refresh_active_page();
                    let key = if state.has_split_picker() {
                        crate::ui::viewport::PICKER
                    } else {
                        crate::ui::viewport::page_focus_key(&state.browser)
                    };
                    tx.focus(key, false);
                } else {
                    state
                        .toasts
                        .show(tx, "Split changed since, nothing to undo");
                }
            });
        self.toasts.show(tx, toast);
    }

    /// Opens the link a page menu was opened on in tab `source` beside it in split view.
    pub(crate) fn split_context_link(&mut self, source: TabId, url: String, request: u64) {
        if self
            .browser
            .split_context_link(source, url, request)
            .is_some()
        {
            self.refresh_active_page();
        }
    }

    pub(crate) fn split_candidates(&self) -> impl Iterator<Item = &Tab> {
        let split = self.browser.displayed_split();
        self.browser.space_tabs().filter(move |tab| {
            split
                .as_ref()
                .is_some_and(|split| !split.panes().contains(&Some(tab.id())))
        })
    }

    pub(crate) fn begin_split_picker(&mut self, tab: TabId, side: usize) {
        self.cancel_tab_drag();
        self.dismiss_find();
        self.browser.begin_split(tab, side);
        self.refresh_active_page();
        let first = self.split_candidates().next().map(Tab::id);
        self.split_selection = first;
    }

    /// Add Pane and Add Pane Below: an empty pane waits for a tab in the split on screen, at the
    /// end of the last row or in a new row. Without a split, the active tab starts one. Web
    /// fullscreen hides the split, so neither runs then.
    pub(crate) fn add_split_pane(&mut self, below: bool, tx: &mut Tx) {
        if self.browser.fullscreen_tab().is_some() {
            return;
        }
        if self.browser.displayed_split().is_some() {
            if !self.browser.add_split_pane(below) {
                return;
            }
            let first = self.split_candidates().next().map(Tab::id);
            self.split_selection = first;
        } else if let Some(tab) = self.browser.active_tab().map(Tab::id) {
            self.begin_split_picker(tab, 0);
            if below && let Some(split) = &mut self.browser.split {
                *split = Split {
                    pane_count: 1,
                    ..*split
                }
                .grown_below();
            }
        } else {
            return;
        }
        tx.focus(crate::ui::viewport::PICKER, false);
        tx.animated();
    }

    /// Focuses the pane `step` places from the active one in the split on screen.
    pub(crate) fn focus_pane(&mut self, step: isize, tx: &mut Tx) {
        if let Some(tab) = self.browser.pane_tab_after(step) {
            self.activate(tab);
            tx.focus(page_focus_key(&self.browser), false);
            tx.animated();
        }
    }

    /// Swaps the active pane with the one `step` places from it, keeping it focused.
    pub(crate) fn move_active_pane(&mut self, step: isize, tx: &mut Tx) {
        if self.browser.move_active_pane(step) {
            tx.focus(page_focus_key(&self.browser), false);
            tx.animated();
        }
    }

    pub(crate) fn promote_peek(
        &mut self,
        destination: crate::browser::peek::Destination,
        tx: &mut Tx,
    ) {
        if self.browser.promote_peek(destination).is_some() {
            self.refresh_active_page();
            tx.focus(focus_key(&self.browser), false);
            tx.animated();
        }
    }

    /// Closes what belongs to the page that was on screen, once another tab has become active
    /// without `refresh_active_page`: the engine opened or closed one, say, or its space was
    /// deleted. Whether it closed anything.
    pub(crate) fn sync_page_ui(&mut self) -> bool {
        // A pane's handle, which its menu hangs from, goes when the pane closes, when the rest of
        // its split does, and while an empty pane waits for a tab.
        let orphaned = self.pane_menu.is_some_and(|tab| {
            !self.browser.displayed_split().is_some_and(|split| {
                split.contains(tab) && split.panes().iter().all(Option::is_some)
            })
        });
        if orphaned {
            self.pane_menu = None;
        }
        let active = self.browser.active_tab().map(Tab::id);
        let Some(last) = self.page_ui_tab else {
            // Nothing came before the window's first page, and an error opening it has to show.
            self.page_ui_tab = Some(active);
            return orphaned;
        };
        if last == active {
            return orphaned;
        }
        self.refresh_active_page();
        true
    }

    pub(crate) fn refresh_active_page(&mut self) {
        self.page_ui_tab = Some(self.browser.active_tab().map(Tab::id));
        self.close_page_ui();
        self.sync_find_tab();
        self.address_error = None;
    }

    /// Closes the site controls and every menu of the page on screen.
    fn close_page_ui(&mut self) {
        self.cancel_shields_picker();
        self.site_permissions_open = false;
        self.dismiss_page_menu();
        self.dismiss_navigation_menu();
        self.reload_menu = None;
        self.zoom_menu = None;
        self.translate_menu = None;
        self.pane_menu = None;
    }

    /// Closes the tab and opens the omnibox when the window becomes empty. Favourites and pinned
    /// tabs follow the pinned close setting instead: by default they move to a neighbour and go
    /// back to their pinned page, asleep.
    pub(crate) fn close(&mut self, tab: TabId) {
        let Some(section) = self.browser.tab(tab).map(Tab::section) else {
            return;
        };
        let behaviour = self.settings.pinned_close;
        if section == TabSection::Regular || behaviour == PinnedClose::Close {
            self.close_now(tab);
            return;
        }
        // Reset and sleep move off the tab once its page agrees to unload, so a cancelled prompt
        // leaves the window, split included, as it was.
        if behaviour == PinnedClose::Switch {
            // Like every other close, it waits while an earlier action on the tab is asking.
            if !self
                .closing_tabs
                .iter()
                .any(|close| close.targets.contains(&tab))
            {
                self.switch_away_from(tab);
            }
        } else if behaviour.resets() {
            self.reset_pinned_page(tab, behaviour.sleeps(), behaviour.switches());
        } else if behaviour.sleeps() {
            self.begin_close(vec![tab], CloseAction::Sleep { switch: true });
        }
    }

    /// Closes the tab for good, whatever the pinned close setting says. The only tab of a
    /// horizontal window takes the window with it, unless the settings ask for a New Tab.
    pub(crate) fn close_now(&mut self, tab: TabId) {
        if self.closes_window_with(tab) {
            #[cfg(target_os = "linux")]
            if self.holds_close_for_quit_dialog(crate::app::open_window_count()) {
                return;
            }
            self.last_tab_closed |=
                self.begin_close(vec![tab], CloseAction::Window { quit: false });
            return;
        }
        self.begin_close(vec![tab], CloseAction::Tabs { keep: None });
    }

    /// Tabs in other spaces count too, so closing one space's last tab never drops theirs.
    fn closes_window_with(&self, tab: TabId) -> bool {
        self.horizontal_tabs()
            && self.settings.close_window_with_last_tab
            && matches!(self.browser.tabs(), [only] if only.id() == tab)
    }

    pub(super) fn return_to_link_source(&mut self) -> bool {
        let Some((tab, source)) = self.browser.take_link_back() else {
            return false;
        };
        self.begin_close(vec![tab], CloseAction::Tabs { keep: Some(source) });
        true
    }

    /// Puts a favourite or pinned tab back on its pinned page, which loads at once, as the back
    /// arrow and the tab's menu do. A split it is in on screen is put away, as closing does.
    pub(crate) fn reset_pinned(&mut self, tab: TabId) {
        let split = self.browser.split_members(tab).len() > 1;
        self.reset_pinned_page(tab, false, split);
    }

    /// Resets the tab once the page agrees to unload, as closing a tab asks, so unsaved work isn't
    /// thrown away without a prompt. With `sleep` the pinned page waits until the tab is shown.
    fn reset_pinned_page(&mut self, tab: TabId, sleep: bool, switch: bool) {
        self.begin_close(vec![tab], CloseAction::Reset { sleep, switch });
    }

    /// Whether the close shortcut should close `tab` now. A pinned tab or favourite asks first when
    /// the press would lose something: it closes for good, or it resets a tab away from its pinned
    /// page. The first press shows a toast, and a second press while it is up goes ahead.
    pub(crate) fn confirm_close(&mut self, tab: TabId, key_repeat: bool, tx: &mut Tx) -> bool {
        let Some(tab_ref) = self.browser.tab(tab) else {
            return false;
        };
        let section = tab_ref.section();
        let behaviour = self.settings.pinned_close;
        let verb = match section {
            TabSection::Regular => return true,
            _ if behaviour == PinnedClose::Close => "close",
            _ if behaviour.resets() && tab_ref.left_pinned_page() => "reset",
            _ => return true,
        };
        // Holding the shortcut must not answer its own prompt.
        if key_repeat {
            return false;
        }
        if let Some((asked, toast)) = self.close_prompt.take()
            && self.toasts.dismiss(toast)
            && asked == tab
        {
            return true;
        }
        let key = Shortcut::Close
            .hint()
            .unwrap_or_else(|| "Close Tab".to_owned());
        let kind = match section {
            TabSection::Favourite => "favourite",
            _ => "pinned tab",
        };
        let id = self
            .toasts
            .show_with_id(tx, format!("Press {key} again to {verb} this {kind}"));
        self.close_prompt = Some((tab, id));
        false
    }

    /// Shows an awake neighbour in place of a visible tab, or the blank page when it has none. A
    /// split it is in is put away whole, to come back when one of its tabs is shown again.
    fn switch_away_from(&mut self, tab: TabId) {
        if !self.browser.visible_tabs().contains(&Some(tab)) {
            return;
        }
        let neighbour = self.browser.awake_neighbour(tab);
        self.browser.park_split();
        let Some(next) = neighbour else {
            self.browser.show_no_tab();
            self.sync_find_tab();
            self.refresh_active_page();
            return;
        };
        self.activate(next);
    }

    /// Elaris's own Linux close button: closes the window once every page has agreed to unload.
    #[cfg(elaris_ui = "linux")]
    pub(crate) fn request_window_close(&mut self, tx: &mut Tx) {
        #[cfg(target_os = "linux")]
        if self.holds_close_for_quit_dialog(crate::app::open_window_count()) {
            return;
        }
        self.request_window_unload(false, tx);
    }

    /// Whether a close of the last window waits for the quit dialog, so "Ask before quitting"
    /// covers Elaris's own close button as well as the system's. Opens the dialog when it should.
    #[cfg(target_os = "linux")]
    pub(super) fn holds_close_for_quit_dialog(&mut self, open_windows: usize) -> bool {
        if open_windows == 1 && !self.browser.tabs().is_empty() && self.settings.confirm_quit {
            self.quit_confirmation = true;
        }
        self.quit_confirmation
    }

    /// Rune's close request (the close button, the system's Close): closes now when no page
    /// objects, otherwise once every page has agreed to unload.
    pub(crate) fn close_requested(&mut self, _: &mut Tx) -> bool {
        #[cfg(target_os = "linux")]
        if self.holds_close_for_quit_dialog(crate::app::open_window_count()) {
            return false;
        }
        if !self.closing_tabs.is_empty() {
            self.show_unload_prompt();
            return false;
        }
        let targets = self.browser.tabs().iter().map(Tab::id).collect();
        self.begin_close(targets, CloseAction::Window { quit: false })
    }

    /// Asks this window's pages to unload as part of quitting the app.
    #[cfg(any(
        target_os = "macos",
        all(target_os = "linux", feature = "linux-updates")
    ))]
    pub(crate) fn request_quit_close(&mut self, tx: &mut Tx) {
        self.request_window_unload(true, tx);
    }

    #[cfg(all(target_os = "linux", feature = "linux-updates"))]
    pub(crate) fn update_can_restart(&mut self, tx: &mut Tx) -> bool {
        if self.browser.any_unfinished_downloads() {
            self.toasts
                .show(tx, "Finish active downloads before restarting to update");
            return false;
        }
        true
    }

    pub(crate) fn confirm_window_close(&mut self, tx: &mut Tx) {
        self.quit_confirmation = false;
        self.request_window_unload(false, tx);
    }

    pub(super) fn request_window_unload(&mut self, quit: bool, tx: &mut Tx) {
        let targets = self.browser.tabs().iter().map(Tab::id).collect();
        if !self.closing_tabs.is_empty() {
            self.show_unload_prompt();
            self.close_window_cancelled(quit);
        } else if self.begin_close(targets, CloseAction::Window { quit }) {
            self.close_window_approved(quit, tx);
        }
    }

    /// Shows a page still asking whether it may unload, so a window close it holds up says why.
    /// Two prompts arriving together leave only the newest on screen.
    fn show_unload_prompt(&mut self) {
        let asking = |tab: &Tab| tab.page_dialog.is_some() && tab.awaiting_close;
        let active = self
            .browser
            .active_tab()
            .filter(|tab| asking(tab))
            .map(Tab::id);
        let Some(tab) = active.or_else(|| {
            self.closing_tabs
                .iter()
                .map(ClosingTabs::checking)
                .find(|&tab| self.browser.tab(tab).is_some_and(asking))
        }) else {
            return;
        };
        self.browser.dismiss_peek();
        if active.is_none() {
            self.activate(tab);
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(window) = crate::app::native_window(self.window_id) {
            window.focus();
        }
    }

    #[cfg_attr(
        not(any(
            target_os = "macos",
            all(target_os = "linux", feature = "linux-updates")
        )),
        allow(unused_variables)
    )]
    fn close_window_approved(&mut self, quit: bool, tx: &mut Tx) {
        #[cfg(all(target_os = "linux", feature = "linux-updates"))]
        if quit {
            if self.update_can_restart(tx) {
                super::linux_updates::window_approved(self.window_id, tx);
            } else {
                super::linux_updates::cancel_preflight();
            }
            return;
        }
        #[cfg(target_os = "macos")]
        if quit {
            crate::platform::macos::menu::quit_window_approved(self.window_id, tx);
            return;
        }
        tx.close_window();
    }

    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    fn close_window_cancelled(&mut self, quit: bool) {
        self.cancel_extension_close();
        #[cfg(all(target_os = "linux", feature = "linux-updates"))]
        if quit {
            super::linux_updates::cancel_preflight();
        }
        #[cfg(target_os = "macos")]
        if quit {
            crate::platform::macos::menu::quit_cancelled();
        }
    }

    /// Starts asking each target's page whether it may unload. A request is ignored when another
    /// one is already checking or closing one of its tabs, or would lose a tab it closes or keeps.
    pub(super) fn begin_close(&mut self, targets: Vec<TabId>, action: CloseAction) -> bool {
        let (closes, keep) = match action {
            CloseAction::Tabs { keep } => (true, keep),
            CloseAction::Archive
            | CloseAction::SwitchProfile(_)
            | CloseAction::Window { .. }
            | CloseAction::Folder { .. } => (true, None),
            CloseAction::Reset { .. } | CloseAction::Sleep { .. } | CloseAction::Unload { .. } => {
                (false, None)
            }
        };
        if self.closing_tabs.iter().any(|close| {
            targets.iter().any(|&tab| close.blocks(tab, closes))
                || keep.is_some_and(|tab| close.targets.contains(&tab))
        }) {
            return false;
        }
        if matches!(
            action,
            CloseAction::Sleep { .. }
                | CloseAction::Unload { .. }
                | CloseAction::Reset { sleep: true, .. }
        ) {
            // Sleeping the tab a pending close others keeps wins over showing it at the end.
            for close in &mut self.closing_tabs {
                if let CloseAction::Tabs { keep } = &mut close.action
                    && keep.is_some_and(|tab| targets.contains(&tab))
                {
                    *keep = None;
                }
            }
        }
        self.cancel_tab_drag();
        self.advance_close(ClosingTabs {
            targets,
            action,
            checking: 0,
            cancelled: false,
            started: Instant::now(),
            asked: Instant::now(),
        })
    }

    /// Asks the next page, keeping the request while it decides, or carries the request out once
    /// every page agreed. Returns true when the host should close the window.
    fn advance_close(&mut self, mut close: ClosingTabs) -> bool {
        while let Some(&tab) = close.targets.get(close.checking) {
            if self.browser.tab(tab).is_none() {
                return false;
            }
            if self.browser.preflight_close(tab) {
                close.asked = Instant::now();
                self.closing_tabs.push(close);
                return false;
            }
            close.checking += 1;
        }

        let keep = match close.action {
            CloseAction::Archive => {
                self.save_archived_tabs(&close.targets, true);
                return false;
            }
            CloseAction::Tabs { keep } => keep,
            CloseAction::Window { .. } => return true,
            CloseAction::SwitchProfile(id) => {
                self.profile_switch = Some(super::profile_actions::ProfileSwitch::Approved(id));
                return false;
            }
            CloseAction::Reset { sleep, switch } => {
                for tab in close.targets {
                    if switch {
                        self.switch_away_from(tab);
                    }
                    if self.find_tab == Some(tab) {
                        // The fresh page has no matches, so the bar starts over on it.
                        self.find_tab = None;
                    }
                    let _ = self.browser.reset_to_pinned_page(tab, sleep);
                }
                self.sync_find_tab();
                return false;
            }
            CloseAction::Sleep { switch } => {
                for tab in close.targets {
                    if switch {
                        self.switch_away_from(tab);
                    }
                    // The page's unload prompt may have brought the tab back on screen.
                    self.force_sleep_off_screen(tab);
                }
                return false;
            }
            CloseAction::Unload { folder } => {
                self.finish_folder_unload(folder, &close.targets);
                return false;
            }
            CloseAction::Folder { folder } => {
                self.finish_folder_close(folder, close.targets, close.started);
                return false;
            }
        };
        self.save_archived_tabs(&close.targets, false);
        self.close_with_layout(close.targets, close.started);
        if let Some(keep) = keep {
            // Splits of the tabs left open, such as pinned ones, are put away rather than ended.
            self.browser.park_split();
            self.activate(keep);
        }
        self.sync_find_tab();
        if self.horizontal_tabs() {
            self.ensure_horizontal_start_tab();
        } else if self.browser.tabs().is_empty() {
            self.open_omnibox(omnibox::Mode::New);
        }
        false
    }

    /// Closes approved `targets` for good, remembering each to reopen, and returns what it
    /// remembered in `targets` order.
    pub(super) fn close_approved(
        &mut self,
        targets: Vec<TabId>,
        started: Instant,
    ) -> Vec<(TabId, RecentlyClosedTab)> {
        let before = self.browser.active_tab().map(Tab::id);
        elaris_core::perf::record(elaris_core::perf::Stage::TabClose, started.elapsed());
        let mut remembered = Vec::with_capacity(targets.len());
        for tab in targets.into_iter().rev() {
            if let Some(tab_state) = self.browser.tab(tab) {
                let entry = RecentlyClosedTab::from_tab(tab_state, &self.browser);
                self.remember_closed(entry.clone());
                remembered.push((tab, entry));
                self.browser.close_tab(tab);
            }
        }
        // Closing a background tab, as archiving does, leaves the active page as it is. Find waits
        // for the caller, which may show another tab than the neighbour.
        if self.browser.active_tab().map(Tab::id) != before {
            self.close_page_ui();
        }
        remembered.reverse();
        remembered
    }

    /// After a change that can move the focused page to another pane, such as a pane closing,
    /// moves keyboard focus after it when the page held focus under `before`, its key until then.
    pub(super) fn keep_page_focus(&self, before: &'static str, tx: &mut Tx) {
        let after = page_focus_key(&self.browser);
        if after != before && tx.focused() == Some(before) {
            tx.focus(after, false);
        }
    }

    pub(super) fn poll_tab_close(&mut self, polled: &crate::browser::Polled, tx: &mut Tx) {
        if std::mem::take(&mut self.last_tab_closed) {
            self.close_window_approved(false, tx);
        }
        for close in std::mem::take(&mut self.closing_tabs) {
            self.poll_close(close, polled, tx);
        }
        self.show_folder_closed_toasts(tx);
    }

    fn poll_close(&mut self, mut close: ClosingTabs, polled: &crate::browser::Polled, tx: &mut Tx) {
        let checking = close.checking();
        close.cancelled |= close
            .targets
            .iter()
            .any(|&tab| self.browser.tab(tab).is_none())
            || matches!(close.action, CloseAction::Tabs { keep: Some(tab) } if self.browser.tab(tab).is_none())
            || polled
                .committed
                .iter()
                .any(|(tab, _, _)| close.targets.contains(tab));
        if matches!(
            close.action,
            CloseAction::Window { .. } | CloseAction::SwitchProfile(_)
        ) {
            close.cancelled |= self.browser.tabs().len() != close.targets.len();
        }
        match close.action {
            CloseAction::Unload { folder } => {
                close.cancelled |= self.folder_unload_targets(folder) != close.targets;
            }
            CloseAction::Folder { folder } => {
                close.cancelled |= self.folder_close_targets(folder) != close.targets;
            }
            _ => {}
        }
        let quit = matches!(close.action, CloseAction::Window { quit: true });
        let decision = polled
            .close_decisions
            .iter()
            .find_map(|&(tab, approved)| (tab == checking).then_some(approved))
            .or_else(|| {
                close_decision_timed_out(&mut self.browser, checking, close.asked, tx).then_some(
                    !matches!(
                        close.action,
                        CloseAction::Archive | CloseAction::SwitchProfile(_)
                    ),
                )
            });
        match decision {
            Some(true) if !close.cancelled => {
                let previous = self.browser.active_tab().map(Tab::id);
                let page_key = page_focus_key(&self.browser);
                close.checking += 1;
                // The approval arrives from the engine, not input, so the closing rows need
                // asking to fade and close their space rather than unmount at once.
                tx.animated();
                if self.advance_close(close) {
                    self.close_window_approved(quit, tx);
                } else if self.browser.active_tab().map(Tab::id) != previous {
                    let key = if self.omnibox.open {
                        "omnibox-input"
                    } else {
                        focus_key(&self.browser)
                    };
                    tx.focus(key, false);
                } else {
                    self.keep_page_focus(page_key, tx);
                }
            }
            Some(_) => self.close_window_cancelled(quit),
            None if self
                .browser
                .tab(checking)
                .is_none_or(|tab| !tab.awaiting_close) =>
            {
                self.close_window_cancelled(quit)
            }
            None => self.closing_tabs.push(close),
        }
    }

    pub(crate) fn duplicate(&mut self, tab: TabId) {
        if let Some(tab) = self.browser.duplicate_tab(tab) {
            self.activate(tab);
        }
    }

    pub(crate) fn close_others(&mut self, tab: TabId) {
        if self.browser.tab(tab).is_none() {
            return;
        }
        let targets = self
            .browser
            .tabs()
            .iter()
            .filter(|other| {
                other.id() != tab
                    && other.section() == TabSection::Regular
                    && other.space() == self.browser.active_space()
            })
            .map(Tab::id)
            .collect();
        self.begin_close(targets, CloseAction::Tabs { keep: Some(tab) });
    }

    pub(crate) fn clear_inactive_tabs(&mut self) {
        let mut keep: HashSet<_> = self.browser.visible_tabs().into_iter().flatten().collect();
        for tab in self.browser.tabs().iter().filter(|tab| tab.playing_audio) {
            keep.insert(tab.id());
        }
        let mut protected_folders = HashSet::new();
        loop {
            let before = keep.len();
            for split in self.browser.splits() {
                if split.tabs().any(|id| keep.contains(&id)) {
                    keep.extend(split.tabs());
                }
            }
            let folders: Vec<_> = keep
                .iter()
                .filter_map(|&id| self.browser.tab(id)?.folder())
                .map(|folder| {
                    self.browser
                        .folder_ancestors(folder)
                        .last()
                        .copied()
                        .unwrap_or(folder)
                })
                .filter(|folder| protected_folders.insert(*folder))
                .collect();
            for folder in folders {
                keep.extend(self.browser.folder_tabs(folder).map(Tab::id));
            }
            if keep.len() == before {
                break;
            }
        }
        if let Some(active) = self.browser.active_tab()
            && active.section() == TabSection::Regular
            && !active.playing_audio
            && active.folder().is_none()
            && !self
                .browser
                .splits()
                .any(|split| split.contains(active.id()))
            && self.browser.section_tabs(TabSection::Regular).count() == 1
        {
            self.clear_regular_tabs();
            return;
        }
        self.clear_regular_except(&keep);
    }

    pub(crate) fn clear_regular_tabs(&mut self) {
        self.clear_regular_except(&Default::default());
    }

    fn clear_regular_except(&mut self, keep: &HashSet<TabId>) {
        let targets: Vec<_> = self
            .browser
            .section_tabs(TabSection::Regular)
            .map(Tab::id)
            .filter(|id| !keep.contains(id))
            .collect();
        if !targets.is_empty() {
            self.begin_close(targets, CloseAction::Tabs { keep: None });
        }
    }

    #[cfg(test)]
    pub(crate) fn recently_closed(&self) -> &[RecentlyClosedTab] {
        &self.recently_closed
    }

    pub(super) fn remember_closed(&mut self, mut tab: RecentlyClosedTab) {
        self.next_closed_order += 1;
        tab.order = self.next_closed_order;
        self.recently_closed.insert(0, tab);
        self.recently_closed.truncate(RECENTLY_CLOSED_LIMIT);
    }

    pub(crate) fn has_split_picker(&self) -> bool {
        self.split_picker_side().is_some()
    }

    pub(crate) fn split_picker_side(&self) -> Option<usize> {
        self.browser.split?.panes().iter().position(Option::is_none)
    }

    pub(crate) fn cancel_tab_drag(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        crate::platform::macos::drag_overlay::hide(self.window_id);
        super::cross_window_drag::clear(self.window_id)
            | self.split_preview.take().is_some()
            | self.tab_drag.cancel()
    }

    #[cfg(test)]
    pub(crate) fn commit_tab_move(
        &mut self,
        tab: TabId,
        section: TabSection,
        target_index: usize,
    ) -> Result<(), crate::browser::Error> {
        self.browser.move_tab_to(tab, section, target_index)?;
        self.persist_session_if_changed();
        Ok(())
    }

    /// The tabs split with `tab` that travel with it into `section`, between pinned and regular
    /// tabs. Without folders, the partners in `tab`'s section come along. Once a folder holds any
    /// of the split, it moves whole only while the sidebar shows it as one row, else `tab` goes
    /// alone. A tab goes into or out of favourites alone; a dragged split lists every member.
    fn split_partners(&self, tab: TabId, section: TabSection) -> Vec<TabId> {
        let Some(source) = self.browser.tab(tab).map(Tab::section) else {
            return Vec::new();
        };
        if source == section || source == TabSection::Favourite || section == TabSection::Favourite
        {
            return Vec::new();
        }
        let members = self.browser.split_members(tab);
        let foldered = members.iter().any(|member| {
            self.browser
                .tab(*member)
                .is_some_and(|member| member.folder().is_some())
        });
        let partners = if foldered {
            crate::ui::split_tabs::members(self, source, tab).unwrap_or_default()
        } else {
            members
                .into_iter()
                .filter(|partner| {
                    self.browser
                        .tab(*partner)
                        .is_some_and(|partner| partner.section() == source)
                })
                .collect()
        };
        partners
            .into_iter()
            .filter(|partner| *partner != tab)
            .collect()
    }

    /// Moves `tabs` and their split partners to `target_index` of `section`, as members of
    /// `folder` or of none, kept next to each other. An exact entry `slot` of `folder`, or of
    /// the root, wins over the index.
    pub(crate) fn commit_tab_move_group(
        &mut self,
        tabs: &[TabId],
        section: TabSection,
        target_index: usize,
        folder: Option<FolderId>,
        slot: Option<usize>,
    ) -> Result<(), crate::browser::Error> {
        // Each tab brings the partners it is split with, so a pair dragged by one tab stays whole.
        let mut moving = Vec::with_capacity(tabs.len());
        for &tab in tabs {
            for id in std::iter::once(tab).chain(self.split_partners(tab, section)) {
                if !moving.contains(&id) {
                    moving.push(id);
                }
            }
        }
        if let Some(slot) = slot {
            self.browser.place_tabs_at(&moving, section, folder, slot)?;
            self.persist_session_if_changed();
            return Ok(());
        }
        // `target_index` counts the section without the moving tabs, so the first goes in before
        // the tab that the index names, or at the end, and each next one after the one before it.
        let before = self
            .browser
            .section_tabs(section)
            .map(Tab::id)
            .filter(|id| !moving.contains(id))
            .nth(target_index);
        let mut previous = None;
        for tab in moving {
            let others: Vec<TabId> = self
                .browser
                .section_tabs(section)
                .map(Tab::id)
                .filter(|id| *id != tab)
                .collect();
            let index = match previous {
                Some(previous) => others
                    .iter()
                    .position(|id| *id == previous)
                    .map_or(others.len(), |at| at + 1),
                None => before
                    .and_then(|before| others.iter().position(|id| *id == before))
                    .unwrap_or(others.len()),
            };
            self.browser.place_tab(tab, section, index, folder)?;
            previous = Some(tab);
        }
        self.persist_session_if_changed();
        Ok(())
    }

    pub(crate) fn move_tab_to_section_animated(
        &mut self,
        tab: TabId,
        section: TabSection,
        tx: &mut Tx,
    ) {
        let Some(source_section) = self.browser.tab(tab).map(Tab::section) else {
            return;
        };
        let target_index = self
            .browser
            .section_tabs(section)
            .count()
            .saturating_sub(usize::from(source_section == section));
        if source_section != section {
            self.sync_folder_outline();
            let from = self.tab_drag.tab_rect(tab);
            if self
                .tab_drag
                .visual()
                .is_some_and(|visual| visual.tab == tab)
            {
                tx.read_presented("tab-drag-visual", move |state: &mut Self, drawn, _| {
                    if state
                        .browser
                        .tab(tab)
                        .is_some_and(|item| item.section() == section)
                        && let Some(from) = drawn.map(|(rect, _)| rect).or(from)
                    {
                        state
                            .tab_drag
                            .transition(tab, source_section, section, from);
                    }
                });
            } else if let Some(from) = from {
                self.tab_drag.transition(tab, source_section, section, from);
            }
        }
        let partners = self.split_partners(tab, section);
        if let Err(error) = self.browser.move_tab_to(tab, section, target_index) {
            self.tab_drag.cancel();
            elaris_core::log::warn!("browser", "cannot move the tab: {error}");
            return;
        }
        for (offset, partner) in partners.into_iter().enumerate() {
            if let Some(from) = self.tab_drag.tab_rect(partner) {
                self.tab_drag
                    .transition(partner, source_section, section, from);
            }
            let after = self
                .browser
                .section_tabs(section)
                .count()
                .min(target_index + 1 + offset);
            if let Err(error) = self.browser.move_tab_to(partner, section, after) {
                elaris_core::log::warn!("browser", "cannot move a split partner tab: {error}");
            }
        }
        self.persist_session_if_changed();
        tx.animated();
        tx.motion(crate::ui::TAB_REORDER_MOTION);
        tx.wake_after(std::time::Duration::ZERO);
    }

    pub(crate) fn reload(&mut self, tab: TabId) {
        self.browser.reload(tab);
    }

    pub(crate) fn open_context_menu(&mut self, tab: Option<TabId>, point: PointerPress) {
        self.dismiss_page_menu();
        self.dismiss_navigation_menu();
        self.reload_menu = None;
        self.zoom_menu = None;
        self.open_menu_submenu = None;
        self.folder_move_search = elaris_ui::TextEdit::default();
        self.context_menu = Some((tab, point));
        self.context_folder = None;
    }

    pub(crate) fn context_menu(&self) -> Option<(Option<TabId>, PointerPress)> {
        self.context_menu
    }

    pub(crate) fn dismiss_context_menu(&mut self) {
        self.open_menu_submenu = None;
        self.context_menu = None;
        self.context_folder = None;
    }

    pub(crate) fn close_active(&mut self) {
        if let Some(tab) = self.browser.active_tab().map(Tab::id) {
            self.close(tab);
        }
    }
}

/// Approves a page that has not answered its unload check in time, unless it is showing a
/// leave-page prompt for the user to decide. Otherwise wakes to check again when time is up.
fn close_decision_timed_out(
    browser: &mut crate::browser::Browser,
    checking: TabId,
    asked: Instant,
    tx: &mut Tx,
) -> bool {
    let Some(tab) = browser.tab_mut(checking) else {
        return false;
    };
    if !tab.awaiting_close || tab.page_dialog.is_some() {
        return false;
    }
    let remaining = CLOSE_DECISION_TIMEOUT.saturating_sub(asked.elapsed());
    if !remaining.is_zero() {
        tx.wake_after(remaining);
        return false;
    }
    tab.awaiting_close = false;
    true
}
