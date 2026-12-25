// SPDX-License-Identifier: GPL-3.0-only

//! Events from the engine, their destination and bounded retention while a
//! window is absent. Ownership decisions stay with the receiving engine handle.

use super::{ExtensionTarget, FindResult, Thumbnail};
use crate::tab::TabId;
use elaris::engine_api::Favicon;
use elaris_core::downloads::{DownloadId, Update as DownloadUpdate};
use elaris_core::permissions::{PermissionKind, PermissionState};
use elaris_core::settings::SiteForceDark;
use std::collections::VecDeque;

/// What the engine tells the browser.
#[derive(Debug)]
// Only the engine thread makes updates, which a build without the bridge lacks.
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
pub(crate) enum Update {
    Tab(TabId, TabUpdate),
    /// Confirms the old page's view is gone before a reset view reports updates.
    ViewReset(TabId, u64),
    Thumbnail(TabId, Thumbnail),
    /// Selected page text for the find bar's guarded initial query.
    FindSelection(TabId, u64, String),
    PickedElement(TabId, u64, String),
    NewTab(TabId, String, u64, bool),
    Popup(TabId, u64, bool, bool),
    MiniLink(TabId, String, u64),
    /// The pending tab holding this tab's page source.
    SourceTab(TabId, u64, bool),
    ExtensionPopup(TabId, u64, String),
    ExtensionSidebarOpen(TabId, u64, String),
    ExtensionSidebarVisibility(TabId, bool),
    ExtensionSidebarClosed(TabId),
    ExtensionMeasure(TabId, [u32; 2]),
    ExtensionSize(TabId, [u32; 2]),
    Activate(TabId),
    PopupClosed(TabId),
    /// Where the screenshot this tab asked for was saved, or why it could not be.
    Screenshot(TabId, Result<std::path::PathBuf, String>),
    /// The image a page menu was opened on, to copy to the clipboard.
    ContextImage(TabId, Favicon),
    Peek(TabId, String, u64),
    ContextMenu(TabId, elaris::engine_api::PageMenu),
    Clipboard(TabId, elaris::ladybird::ClipboardText),
    ValidationMessage(TabId, String),
    /// The page asked for the pointer (`true`), or its lock ended (`false`).
    PointerLock(TabId, bool),
    CloseDecision(TabId, bool),
    FormPicker(TabId, Option<(u64, elaris::engine_api::FormPicker)>),
    /// Every download update names the context whose session the transfer runs in, which only that
    /// context's windows may receive.
    Download(DownloadId, DownloadUpdate, elaris_core::context::ContextKey),
    DownloadStartFailed(DownloadId, String, elaris_core::context::ContextKey),
    DownloadActionFailed(DownloadId, String, elaris_core::context::ContextKey),
    DownloadDirectoryFailed(String, elaris_core::context::ContextKey),
    /// Ladybird rejected a proposed user ruleset, leaving its active filters untouched.
    ContentBlockerRulesRejected(String, elaris_core::context::ContextKey),
    /// A permission the user chose to keep, in the context whose view asked.
    PermissionSaved(
        String,
        elaris_core::permissions::PermissionKind,
        elaris_core::permissions::PermissionState,
        elaris_core::context::ContextKey,
    ),
    /// The engine's processes, for the Task Manager in this tab.
    Processes(TabId, Result<Vec<elaris_core::processes::Process>, String>),
    /// A process the Task Manager in this tab asked to end could not be ended.
    EndProcessFailed(TabId, String),
    ExtensionIcon(Option<elaris::ladybird::ExtensionButton>),
    ExtensionBindings(elaris::ladybird::ExtensionBindings),
    WindowRequest(u64, Box<elaris::ladybird::WindowRequest>),
    /// The installed extensions after a management action or a site removal.
    Extensions(
        TabId,
        u64,
        ExtensionTarget,
        Result<elaris::ladybird::ExtensionList, String>,
    ),
    /// The engine could not start or stopped; no tab will hear from it again.
    Failed(String),
}

/// What one tab's view reported.
#[derive(Debug)]
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
pub(crate) enum TabUpdate {
    Extension(Option<elaris::ladybird::ExtensionButton>),
    ExtensionPrompt(Option<elaris::ladybird::ExtensionPrompt>),
    FindResult {
        request_id: u64,
        result: FindResult,
    },
    Navigation(String),
    NavigationCommitted(String),
    SearchHost {
        request: u64,
        url: String,
    },
    ImeCaret(Option<[i32; 4]>),
    Title(String),
    Loading(bool),
    Favicon(Option<Favicon>),
    Shields(elaris::engine_api::ShieldsSnapshot),
    History {
        back: bool,
        forward: bool,
    },
    NavigationItems {
        request: u64,
        items: Vec<elaris::engine_api::NavigationItem>,
    },
    LoadError(String),
    HoveredLink(String),
    Tooltip(String),
    Cursor(String),
    PageDialog(Option<elaris::engine_api::PageDialog>),
    Authentication(Option<elaris::engine_api::AuthenticationRequest>),
    PageCover(bool),
    PermissionPrompt(Option<elaris::engine_api::PermissionPrompt>),
    PrivateSitePermissions(String, [PermissionState; PermissionKind::ALL.len()]),
    PrivateSiteForceDark(String, SiteForceDark),
    ExternalUrl(Option<elaris::engine_api::ExternalUrl>),
    Passkey(Option<elaris::engine_api::PasskeyPrompt>),
    Accessibility(elaris::engine_api::AccessibilityEvent),
    /// The page enters or leaves fullscreen and is laying out for it (Linux). `WebFullscreen`
    /// follows with its first frame in the new layout.
    FullscreenAsked(bool),
    WebFullscreen(bool),
    PlayingAudio(bool),
    ScreenWakeLock(bool),
    Playback(Option<elaris::engine_api::Playback>),
    Artwork(Option<Favicon>),
    Crashed(Option<elaris::engine_api::Crash>),
    Translation(elaris::engine_api::Translation),
    /// Whether Ladybird kept what the tab holds, so its view may close, and if not, its reasons.
    Slept {
        kept: bool,
        blockers: u32,
    },
    /// Whether the page cancelled a wheel event or its scrolling moved a scroller sideways; either keeps
    /// the wheel's gesture from becoming a swipe.
    WheelResult {
        cancelled: bool,
        scrolled_horizontally: bool,
    },
    /// The Compositor shows the page's frames in this CoreAnimation context (0: no longer).
    RemoteLayer(u64),
    PermissionUse(elaris_core::permissions::PermissionKind, bool),
    Error(String),
}

/// Most updates other than download progress held for the windows of one context: failures,
/// saved permissions and rejected rulesets. A window that never polls keeps no more than this.
pub(super) const MAX_HELD_NOTICES: usize = 32;
/// Most downloads whose updates are held for absent windows, whichever contexts they are for.
pub(super) const MAX_HELD_DOWNLOADS: usize = 256;

/// Holds an update for the windows it is for, in bounded space. A download keeps its
/// announcement, which a window needs to list it, and its newest report, which is the whole
/// state: each report is a snapshot. A private session's cancellation drops the rest, so a late
/// window never lists what was cancelled with its session. When too many downloads are held the
/// finished ones go first, and the oldest notices of a context go once it holds too many.
pub(super) fn hold(retained: &mut VecDeque<Update>, update: Update) {
    match &update {
        Update::Download(id, download, origin) => {
            use elaris_core::downloads::Status;
            let cancelled = download.private && download.status == Status::Cancelled;
            retained.retain(|queued| {
                !matches!(queued, Update::Download(other, earlier, from)
                    if other == id && from == origin && (cancelled || !earlier.announced))
            });
            retained.push_back(update);
            bound_held_downloads(retained);
        }
        _ => {
            let origin = update.origin();
            retained.push_back(update);
            let held = |queued: &Update| queued.origin() == origin && !queued.is_download();
            while retained.iter().filter(|queued| held(queued)).count() > MAX_HELD_NOTICES {
                if let Some(oldest) = retained.iter().position(held) {
                    retained.remove(oldest);
                }
            }
        }
    }
}

fn bound_held_downloads(retained: &mut VecDeque<Update>) {
    loop {
        // Each held download once, oldest first, and whether its newest report is final.
        let mut held: Vec<(DownloadId, elaris_core::context::ContextKey, bool)> = Vec::new();
        for queued in retained.iter() {
            if let Update::Download(id, download, origin) = queued {
                let finished = !download.status.is_active();
                match held.iter_mut().find(|(i, o, _)| i == id && o == origin) {
                    Some(entry) => entry.2 = finished,
                    None => held.push((*id, *origin, finished)),
                }
            }
        }
        if held.len() <= MAX_HELD_DOWNLOADS {
            return;
        }
        let (id, origin, _) = held
            .iter()
            .find(|entry| entry.2)
            .or(held.first())
            .copied()
            .expect("more than the limit are held");
        retained.retain(|queued| {
            !matches!(queued, Update::Download(other, _, from) if *other == id && *from == origin)
        });
    }
}

impl Update {
    fn is_download(&self) -> bool {
        matches!(self, Self::Download(..))
    }

    /// Only windows of this context may receive a session-wide update.
    pub(super) fn origin(&self) -> Option<elaris_core::context::ContextKey> {
        match self {
            Self::Download(_, _, origin)
            | Self::DownloadStartFailed(_, _, origin)
            | Self::DownloadActionFailed(_, _, origin)
            | Self::DownloadDirectoryFailed(_, origin)
            | Self::ContentBlockerRulesRejected(_, origin)
            | Self::PermissionSaved(_, _, _, origin) => Some(*origin),
            Self::Extensions(_, _, ExtensionTarget::Removal(_), _) => {
                Some(elaris_core::context::ContextKey::DEFAULT)
            }
            _ => None,
        }
    }
}

pub(crate) fn update_tab(update: &Update) -> Option<TabId> {
    match update {
        Update::Tab(id, _)
        | Update::ViewReset(id, _)
        | Update::Thumbnail(id, _)
        | Update::FindSelection(id, _, _)
        | Update::PickedElement(id, _, _)
        | Update::NewTab(id, _, _, _)
        | Update::Popup(id, _, _, _)
        | Update::MiniLink(id, _, _)
        | Update::SourceTab(id, _, _)
        | Update::ExtensionPopup(id, _, _)
        | Update::ExtensionSidebarOpen(id, _, _)
        | Update::ExtensionSidebarVisibility(id, _)
        | Update::ExtensionSidebarClosed(id)
        | Update::ExtensionMeasure(id, _)
        | Update::ExtensionSize(id, _)
        | Update::Activate(id)
        | Update::PopupClosed(id)
        | Update::Screenshot(id, _)
        | Update::ContextImage(id, _)
        | Update::Peek(id, _, _)
        | Update::ContextMenu(id, _)
        | Update::Clipboard(id, _)
        | Update::ValidationMessage(id, _)
        | Update::PointerLock(id, _)
        | Update::CloseDecision(id, _)
        | Update::FormPicker(id, _)
        | Update::Processes(id, _)
        | Update::EndProcessFailed(id, _)
        | Update::Extensions(id, _, ExtensionTarget::Visit(_), _) => Some(*id),
        _ => None,
    }
}
