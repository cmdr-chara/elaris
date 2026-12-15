// SPDX-License-Identifier: GPL-3.0-only

//! The Ladybird engine behind every tab, on a thread of its own so that nothing it does
//! (starting, running page work, copying frames, shutting down) blocks the UI thread. One engine
//! runs one Ladybird application with a view per tab. The browser sends it [`Command`]s and reads
//! back [`Update`]s, each naming its tab; frames go straight into the tab's [`Surface`], which Rune
//! draws from any thread. Without the `ladybird-bridge` feature, starting it reports why, so
//! `cargo run` works without Ladybird.
//!
//! - `thread`: starting the thread, its loop, and finishing it as the process exits.
//! - `runtime`: Ladybird and its views, which only the engine thread touches.
//! - `frames`: which of Ladybird's frames are worth showing.

#[cfg(feature = "ladybird-bridge")]
mod backend;
mod frames;
mod owner;
pub(crate) use owner::Owner;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod gpu;
#[cfg(feature = "ladybird-bridge")]
mod runtime;
#[cfg(feature = "ladybird-bridge")]
mod thread;
#[cfg(any(test, feature = "ladybird-bridge"))]
mod thumbnails;
#[cfg(target_os = "linux")]
pub(crate) mod wayland;

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};

use elaris::engine_api::{Favicon, KeyEvent, MediaAction, MouseEvent};
use elaris_core::downloads::{DownloadId, Request as DownloadRequest, Update as DownloadUpdate};
use elaris_core::permissions::{PermissionKind, PermissionState};
use elaris_core::settings::SiteForceDark;
use elaris_ui::Pixels;

use crate::tab::TabId;

pub(crate) const THUMBNAIL_ASPECT: (u32, u32) = (16, 9);

/// Wakes the UI so it reads new updates.
pub(crate) type Notify = Arc<dyn Fn() + Send + Sync>;

static WINDOW_WAKERS: Mutex<Option<HashMap<u64, Notify>>> = Mutex::new(None);

pub(crate) fn register_window_waker(window: u64, notify: Notify) {
    let mut slot = WINDOW_WAKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    slot.get_or_insert_with(HashMap::new).insert(window, notify);
}

pub(crate) fn unregister_window_waker(window: u64) {
    if let Some(wakers) = WINDOW_WAKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        wakers.remove(&window);
    }
}

/// Whether pages are painted on the CPU because the GPU path failed (Linux).
pub(crate) fn cpu_fallback() -> bool {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return gpu::cpu_fallback();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    false
}

pub(crate) fn wake_all_windows() {
    let wakers = WINDOW_WAKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(wakers) = wakers.as_ref() {
        for notify in wakers.values() {
            notify();
        }
    }
}

/// Wakes the engine thread for new commands. Set once Ladybird has started; until then commands
/// wait in the queue, and the engine reads them as soon as it starts.
type Wake = Arc<OnceLock<Box<dyn Fn() + Send + Sync>>>;

/// Where the engine shows a tab's frames, shared between the two threads.
#[derive(Clone)]
pub(crate) struct Surface {
    /// The latest frame. The engine thread replaces it; Rune draws it.
    pub(crate) pixels: Pixels,
    /// Where GPU frames go instead of `pixels`, on platforms that share them with Rune's GPU.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) gpu: Option<gpu::GpuSurface>,
    /// Frames shown so far, which rises while the page animates.
    frames: Arc<AtomicU64>,
    /// The sRGB colour the page painted at its edges, packed with a marker bit (0: not yet known).
    background: Arc<AtomicU32>,
    pub(crate) preview_source: PreviewSource,
}

#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux")),
    allow(clippy::derivable_impls)
)]
impl Default for Surface {
    fn default() -> Self {
        Self {
            pixels: Pixels::default(),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            gpu: gpu::enabled().then(gpu::GpuSurface::new),
            frames: Arc::default(),
            background: Arc::default(),
            preview_source: PreviewSource::default(),
        }
    }
}

impl Surface {
    /// Whether the surface can show its frames in a layer the window server composites (macOS,
    /// unless `ELARIS_REMOTE_LAYERS=0`; a Wayland subsurface on Linux): each frame reaches the screen on the next refresh, with no
    /// copy and no redraw of the window's.
    pub(crate) fn hosts_layer(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.gpu.is_some() && gpu::remote_layers();
        #[cfg(target_os = "linux")]
        return self.gpu.as_ref().is_some_and(gpu::GpuSurface::can_host);
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        false
    }

    pub(crate) fn request_preview_invalidation(&self) {
        self.preview_source.0.fetch_add(1, Ordering::Relaxed);
    }

    /// What the page painted at its edges as of its last sampled frame, for the pane to show
    /// wherever the page has yet to fill it, falling back to `fallback`.
    pub(crate) fn background_or(&self, fallback: elaris_ui::Color) -> elaris_ui::Color {
        let packed = self.background.load(Ordering::Relaxed);
        if packed == 0 {
            return fallback;
        }
        let [_, r, g, b] = packed.to_be_bytes();
        let channel = |value: u8| elaris_ui::color::srgb_decode(f32::from(value) / 255.0);
        elaris_ui::Color {
            r: channel(r),
            g: channel(g),
            b: channel(b),
            a: 1.0,
        }
    }

    /// Records the colour a frame's edges have. Engine thread.
    #[cfg(any(test, feature = "ladybird-bridge"))]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    fn note_edges(&self, width: u32, height: u32, rgba: &[u8]) {
        if let Some(color) = thumbnails::edge_color(width, height, rgba) {
            self.note_edge_color(color);
        }
    }

    #[cfg(any(test, feature = "ladybird-bridge"))]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    fn note_edge_color(&self, [r, g, b]: [u8; 3]) {
        self.background
            .store(u32::from_be_bytes([1, r, g, b]), Ordering::Relaxed);
    }

    pub(crate) fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    #[cfg_attr(not(any(test, feature = "ladybird-bridge")), allow(dead_code))]
    fn count_frame(&self) {
        self.frames.fetch_add(1, Ordering::Relaxed);
    }
}

/// Two surfaces are equal when they are the same surface.
impl PartialEq for Surface {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.frames, &other.frames)
    }
}

impl fmt::Debug for Surface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Surface")
    }
}

/// A one-shot quit acknowledgement. Compare channel identity for command equality in tests.
#[cfg(feature = "ladybird-bridge")]
#[derive(Debug)]
pub(crate) struct QuitCleanupReply(Arc<Sender<Result<(), String>>>);

#[cfg(feature = "ladybird-bridge")]
impl PartialEq for QuitCleanupReply {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

static PROCESS_ENGINE: OnceLock<Result<(std::path::PathBuf, Engine), String>> = OnceLock::new();

/// What the browser asks of the engine.
#[derive(Debug, PartialEq)]
pub(crate) enum Command {
    /// Creates the tab's view, which shows its frames in the surface and paces them to the
    /// display. The flag opens it in the shared private session. The revision is captured
    /// before later queued navigation requests invalidate the surface.
    Open(
        TabId,
        Surface,
        bool,
        elaris::engine_api::DisplayMetadata,
        u64,
    ),
    AdoptPopup {
        source: TabId,
        request: u64,
        tab: TabId,
        surface: Surface,
        display: elaris::engine_api::DisplayMetadata,
    },
    View(TabId, ViewCommand),
    /// Destroys the tab's view. Nothing more is reported for it.
    Close(TabId),
    /// Names the context the next `Open` of this tab creates its view in, and the profile lease
    /// the engine keeps while it has that session open. Sent first for any owner the engine's own
    /// sessions do not serve.
    BindTab(
        TabId,
        elaris_core::context::ContextKey,
        Option<Arc<elaris_core::profiles::ProfileLease>>,
    ),
    /// Closes the old view and reports a barrier before a reset reuses its tab identity.
    CloseForReset(TabId, u64),
    /// Forgets what a sleeping tab had, as it closed without waking.
    ForgetSleep(TabId),
    PreflightClose(TabId),
    /// Starts a browser-owned transfer through Ladybird (a retry, Save Link As).
    StartDownload(DownloadId, DownloadRequest),
    /// Applies a browser-owned download action on the engine thread. The flag is whether the
    /// download is a private one, which only a private window may act on, and the reverse.
    DownloadAction(DownloadId, DownloadAction, bool),
    /// A download operation in one profile's own native session, which opens on first use and stays
    /// open, holding the profile's lease, while a transfer of it runs.
    InSession(SessionScope, SessionCommand),
    /// Whether pages see a dark colour scheme.
    ColorScheme(bool),
    /// The page text selection colour, as `0xAARRGGBB`, on light and dark pages.
    SelectionColors {
        light: u32,
        dark: u32,
    },
    /// Paces these tabs' views to the display their window is on.
    SetDisplay(Vec<TabId>, elaris::engine_api::DisplayMetadata),
    /// Changes the native destination for subsequent downloads.
    SetDownloadDirectory(Option<std::path::PathBuf>),
    /// Replaces the autoplay default and its site exceptions.
    SetAutoplay(
        elaris_core::permissions::AutoplayPolicy,
        Vec<(String, elaris_core::permissions::AutoplayPolicy)>,
    ),
    /// Replaces the global force-dark setting and the saved host overrides.
    SetForceDark(bool, Vec<(String, bool)>),
    /// Turns the content blocker on or off, and enables the built-in filter lists named by identifier.
    SetContentBlocking(bool, Vec<&'static str>),
    /// Adds a downloadable content-blocker subscription.
    AddContentBlockerSubscription {
        tab: TabId,
        url: String,
    },
    /// Imports a local content-blocker list into Ladybird's profile.
    ImportContentBlockerList {
        tab: TabId,
        name: String,
        contents: String,
    },
    /// Removes one user-added subscription or local list.
    RemoveContentBlockerList {
        tab: TabId,
        identifier: String,
    },
    /// Reads user-added list names and sources from Ladybird's profile.
    GetContentBlockerLists(TabId),
    /// Replaces the user's custom content-blocker rules.
    SetCustomContentBlockerFilters(String),
    /// Clears engine data last used at or after the Unix millisecond time, or for all time.
    ClearBrowsingData(Option<i64>, elaris::engine_api::BrowsingData),
    /// Clears the HTTP cache and reloads the tab without cached resources when it completes.
    ClearCacheAndReload(TabId),
    #[cfg(feature = "ladybird-bridge")]
    ClearOnQuit(elaris::engine_api::BrowsingData, QuitCleanupReply),
    #[cfg(feature = "ladybird-bridge")]
    SetPermissions(elaris_core::permissions::PermissionStore),
    SetPermissionDefault(elaris_core::permissions::PermissionKind, bool),
    SetPermission(
        String,
        elaris_core::permissions::PermissionKind,
        elaris_core::permissions::PermissionState,
    ),
    /// Reads or changes site permissions in the private session of this tab.
    PrivateSitePermissions(TabId, String, PrivatePermissionChange),
    /// Reads or changes a temporary force-dark choice in the shared private session.
    PrivateSiteForceDark(TabId, String, PrivateForceDarkChange),
    /// Describes every engine process for the Task Manager in this tab.
    Processes(TabId),
    /// Ends the engine process with this Ladybird child ID and operating-system process ID, for
    /// the Task Manager in this tab. One whose pair no longer names a live process is left alone.
    EndProcess(TabId, u64, i64),
    /// Closes every view and stops the engine.
    Shutdown,
}

/// Site permissions the pinned Ladybird manager supports in private sessions.
pub(crate) const PRIVATE_PERMISSION_KINDS: [PermissionKind; 4] = [
    PermissionKind::Microphone,
    PermissionKind::Camera,
    PermissionKind::Location,
    PermissionKind::Notifications,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrivatePermissionChange {
    Read,
    Set(PermissionKind, PermissionState),
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrivateForceDarkChange {
    Read,
    Set(SiteForceDark),
}

/// The native session of a persistent context a command acts in, with the profile lease that
/// keeps that profile's storage from deletion while the session exists.
#[derive(Clone, Debug)]
pub(crate) struct SessionScope {
    pub(crate) key: elaris_core::context::ContextKey,
    pub(crate) lease: Arc<elaris_core::profiles::ProfileLease>,
}

impl PartialEq for SessionScope {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

/// What a command asks of one native session, in place of the engine-wide command that acts on the
/// engine's own session. A setting is kept by the engine and applied whenever the session opens.
#[derive(Debug, PartialEq)]
pub(crate) enum SessionCommand {
    Start(DownloadId, DownloadRequest),
    Action(DownloadId, DownloadAction),
    /// Where this session's later downloads are saved. None is the platform Downloads directory.
    Directory(Option<std::path::PathBuf>),
    /// Force dark for this session's pages, with the saved host overrides.
    ForceDark(bool, Vec<(String, bool)>),
    /// This session's autoplay default and site exceptions.
    Autoplay(
        elaris_core::permissions::AutoplayPolicy,
        Vec<(String, elaris_core::permissions::AutoplayPolicy)>,
    ),
    /// Whether the content blocker applies in this session. The filter lists stay the engine's and
    /// are shared, so only this switch is the session's own.
    ContentBlocking(bool),
    /// Clears this session's data, and no other's. Opens the session if it is not open.
    ClearBrowsingData(Option<i64>, elaris::engine_api::BrowsingData),
    /// Whether sites with no decision are blocked from this permission in this session.
    PermissionDefault(PermissionKind, bool),
    /// One site's decision for this session.
    Permission(String, PermissionKind, PermissionState),
    /// Replaces every site decision of this session.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    Permissions(elaris_core::permissions::PermissionStore),
}

/// An operation applied to a download on the engine thread.
#[derive(Debug, PartialEq)]
pub(crate) enum DownloadAction {
    Cancel,
    Pause,
    Resume,
    /// Opens the completed file at this path with the system's default handler.
    Open(std::path::PathBuf),
    /// Shows the completed file at this path in the system file manager.
    Reveal(std::path::PathBuf),
}

/// What one tab's view is asked to do.
#[derive(Debug, PartialEq)]
pub(crate) enum ViewCommand {
    Load(String),
    Reload,
    ReloadBypassingCache,
    /// Opens the page's highlighted source in a new tab.
    ViewSource,
    SetZoom(u16),
    TraverseToStep(i32),
    NavigationItems {
        direction: i32,
        request: u64,
    },
    StopLoading,
    /// Moves through the session history: -1 goes back, 1 forward.
    Traverse(i32),
    /// The viewport in device pixels and the display scale it is laid out at.
    Resize {
        width: i32,
        height: i32,
        scale: f64,
    },
    Mouse(MouseEvent),
    Pinch(elaris::engine_api::PinchEvent),
    Key(KeyEvent),
    Edit(elaris::engine_api::Edit),
    /// One stage of a file drag from another app over the page, at a point in device pixels.
    FileDrag {
        stage: elaris::engine_api::FileDragStage,
        point: [i32; 2],
        modifiers: i32,
        paths: Vec<std::path::PathBuf>,
    },
    /// Grants the page's pointer lock once the host holds the pointer, or refuses it.
    AnswerPointerLock(bool),
    /// Releases the pointer lock the page holds.
    ReleasePointerLock,
    LoadPrepared {
        source: TabId,
        request: u64,
    },
    DiscardPrepared(u64),
    OpenContext {
        request: u64,
        new_tab: bool,
    },
    /// Keeps the link a page menu was opened on as a prepared navigation under its request, so
    /// another view can load it with `LoadPrepared`, as a middle click's would.
    PrepareContext(u64),
    /// Opens the link a page menu was opened on in Peek, as a Shift click on it would.
    PeekContext(u64),
    /// Asks for the image a page menu was opened on, to copy it.
    CopyContextImage(u64),
    MediaAction(MediaAction),
    /// Mutes or unmutes the whole page, as the tab's speaker button does.
    SetMuted(bool),
    /// Searches the page asynchronously and highlights every result.
    Find {
        query: String,
        request_id: u64,
    },
    /// Selects the next highlighted match and reports the resulting position.
    FindNext {
        request_id: u64,
    },
    /// Selects the previous highlighted match and reports the resulting position.
    FindPrevious {
        request_id: u64,
    },
    /// Clears Ladybird's active match and highlights.
    FindEnd,
    ExitWebFullscreen,
    /// Starts or stops reporting the page's accessibility tree; starting asks for it whole.
    SetAccessibility(bool),
    /// Asks the page to `"press"`, `"focus"` or `"scroll_into_view"` an accessibility node.
    AccessibilityAction {
        node: i64,
        action: &'static str,
    },
    /// Sets a range input's value.
    AccessibilitySetValue {
        node: i64,
        value: f64,
    },
    /// Sets the caret or selection in a text node, in character offsets.
    AccessibilitySelect {
        node: i64,
        start: i32,
        end: i32,
    },
    ReplyToExternalUrl {
        request_id: u64,
        open: bool,
    },
    ReplyToPasskey {
        request_id: u64,
        answer: elaris::engine_api::PasskeyAnswer,
    },
    ReplyToPermission {
        request_id: u64,
        choice: Option<bool>,
    },
    ReplyToDialog {
        request_id: u64,
        response: Option<String>,
    },
    /// Asks to put the hidden tab to sleep; the engine answers with [`TabUpdate::Slept`]. A forced
    /// request sleeps the tab even when Ladybird would keep it loaded, say while it plays audio.
    Sleep {
        memory_pressure: bool,
        force: bool,
    },
    /// Wakes a sleeping tab in its new view: the history it had, or the page loaded afresh.
    Restore(String),
    /// Translates the page into `language`, or downloads what that needs; an empty language shows
    /// the page as it was.
    Translate {
        language: String,
        download: bool,
    },
    /// Saves a PNG of the visible page, or the whole page, to the download directory.
    Screenshot {
        full: bool,
    },
    /// Reads the current webpage selection without blocking the UI thread.
    SelectedText {
        request_id: u64,
    },
    ReplyToPicker {
        request_id: u64,
        response: Option<Vec<u8>>,
    },
    Focus(bool),
    /// Whether the view is on screen; hidden ones stop painting.
    Visible(bool),
    /// Whether the Compositor shows the view's frames itself, in a layer under the window's UI
    /// (`Surface::hosts_layer`), rather than handing them to the engine to show.
    HostLayer(bool),
}

impl ViewCommand {
    pub(crate) fn invalidates_preview(&self) -> bool {
        matches!(
            self,
            Self::Load(_)
                | Self::LoadPrepared { .. }
                | Self::ReloadBypassingCache
                | Self::TraverseToStep(_)
                | Self::Reload
                | Self::Restore(_)
                | Self::Traverse(_)
                | Self::OpenContext { new_tab: false, .. }
        )
    }
}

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
    NewTab(TabId, String, u64, bool),
    Popup(TabId, u64, bool),
    /// The pending tab holding this tab's page source.
    SourceTab(TabId, u64),
    PopupClosed(TabId),
    /// Where the screenshot this tab asked for was saved, or why it could not be.
    Screenshot(TabId, Result<std::path::PathBuf, String>),
    /// The image a page menu was opened on, to copy to the clipboard.
    ContextImage(TabId, Favicon),
    Peek(TabId, String, u64),
    ContextMenu(TabId, elaris::engine_api::PageMenu),
    Clipboard(TabId, String),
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
    /// Current custom lists, optionally returned after a user action.
    ContentBlockerLists(CustomContentBlockerListsUpdate),
    /// Ladybird rejected a proposed user ruleset, leaving its active filters untouched.
    ContentBlockerRulesRejected(String),
    PermissionSaved(
        String,
        elaris_core::permissions::PermissionKind,
        elaris_core::permissions::PermissionState,
    ),
    /// The engine's processes, for the Task Manager in this tab.
    Processes(TabId, Result<Vec<elaris_core::processes::Process>, String>),
    /// A process the Task Manager in this tab asked to end could not be ended.
    EndProcessFailed(TabId, String),
    /// The engine could not start or stopped; no tab will hear from it again.
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
pub(crate) enum ContentBlockerListAction {
    SubscriptionAdded,
    FileImported,
    ListRemoved,
}

pub(crate) type CustomContentBlockerList = elaris::engine_api::CustomContentBlockerList;

#[derive(Debug)]
pub(crate) struct CustomContentBlockerListsUpdate {
    pub(crate) tab: TabId,
    pub(crate) action: Option<ContentBlockerListAction>,
    pub(crate) result: Result<Vec<CustomContentBlockerList>, String>,
}

/// Identifies both an engine surface and the UI navigation requests sent to it.
#[derive(Clone, Debug, Default)]
pub(crate) struct PreviewSource(Arc<AtomicU64>);

impl PreviewSource {
    pub(super) fn revision(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    fn matches(&self, other: &Self, revision: u64) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.revision() == revision
    }
}

#[derive(Debug)]
pub(crate) struct Thumbnail {
    pub(crate) source: PreviewSource,
    pub(crate) revision: u64,
    pub(crate) pixels: std::sync::Weak<Pixels>,
}

impl Thumbnail {
    pub(crate) fn get(&self, surface: &Surface) -> Option<Arc<Pixels>> {
        if self.source.matches(&surface.preview_source, self.revision) {
            self.pixels.upgrade()
        } else {
            None
        }
    }
}

/// What one tab's view reported.
#[derive(Debug)]
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
pub(crate) enum TabUpdate {
    FindResult {
        request_id: u64,
        result: FindResult,
    },
    Navigation(String),
    NavigationCommitted(String),
    ImeCaret(Option<[i32; 4]>),
    Title(String),
    Loading(bool),
    Favicon(Option<Favicon>),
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
    PermissionPrompt(Option<elaris::engine_api::PermissionPrompt>),
    PrivateSitePermissions(String, [PermissionState; PermissionKind::ALL.len()]),
    PrivateSiteForceDark(String, SiteForceDark),
    ExternalUrl(Option<elaris::engine_api::ExternalUrl>),
    Passkey(Option<elaris::engine_api::PasskeyPrompt>),
    Accessibility(elaris::engine_api::AccessibilityEvent),
    WebFullscreen(bool),
    PlayingAudio(bool),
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

pub(crate) use elaris_session::find::FindResult;

/// The browser's handle on the engine thread. Nothing it does blocks.
// A build without the bridge never starts an engine.
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
#[derive(Clone)]
pub(crate) struct Engine {
    commands: Sender<Command>,
    owner: Owner,
    /// The profile this owner's native session lives in, when it is not the engine's own.
    lease: Option<Arc<elaris_core::profiles::ProfileLease>>,
    ownership: Arc<owner::Ownership>,
    /// Whether this handle speaks for the application's own interface, which may send commands
    /// that no window of a profile or private session may.
    application: bool,
    updates: Arc<SharedUpdates>,
    wake: Wake,
}

/// Queues commands in order and wakes the engine on drop, including on early returns.
pub(crate) struct CommandBatch<'a> {
    engine: &'a Engine,
    queued: Cell<bool>,
}

impl CommandBatch<'_> {
    pub(crate) fn send(&self, command: Command) {
        let command = self.engine.scoped(command);
        if self.engine.admit(&command) && self.engine.commands.send(command).is_ok() {
            self.queued.set(true);
        }
    }

    pub(crate) fn open(
        &self,
        tab: TabId,
        surface: Surface,
        private: bool,
        display: elaris::engine_api::DisplayMetadata,
    ) {
        let revision = surface.preview_source.revision();
        self.engine.bind(|command| self.send(command), tab);
        self.send(Command::Open(tab, surface, private, display, revision));
    }
}

impl Drop for CommandBatch<'_> {
    fn drop(&mut self) {
        if self.queued.get()
            && let Some(wake) = self.engine.wake.get()
        {
            wake();
        }
    }
}

struct SharedUpdates {
    receiver: Mutex<Receiver<Update>>,
    pending: Mutex<VecDeque<Update>>,
    /// How many times the engine has been restarted after failing. Every window compares it with
    /// the count it last saw, since an update would reach only one of them.
    restarts: AtomicU64,
    failure: Mutex<(u64, String)>,
}

#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
impl Engine {
    /// Starts the engine thread, which calls `notify` when there are updates to read. Returns at
    /// once; starting Ladybird happens on the thread.
    pub(crate) fn start(
        notify: Notify,
        profile: std::path::PathBuf,
        download_directory: Option<std::path::PathBuf>,
    ) -> Result<Self, String> {
        #[cfg(feature = "ladybird-bridge")]
        return thread::start::<runtime::Runtime>(notify, profile, download_directory);
        #[cfg(not(feature = "ladybird-bridge"))]
        {
            let _ = notify;
            let _ = profile;
            let _ = download_directory;
            Err("This build has no web engine. Rebuild with --features ladybird-bridge.".to_owned())
        }
    }

    /// Starts Ladybird once for the process. Every browser window gets a command handle to the
    /// same runtime; updates are demultiplexed by globally unique tab IDs when each window polls.
    pub(crate) fn start_shared(
        notify: Notify,
        profile: std::path::PathBuf,
        download_directory: Option<std::path::PathBuf>,
    ) -> Result<Self, String> {
        match PROCESS_ENGINE.get_or_init(|| {
            Self::start(notify, profile.clone(), download_directory)
                .map(|engine| (profile.clone(), engine))
        }) {
            Ok((owner, engine)) if owner == &profile => Ok(engine.clone()),
            Ok(_) => Err("engine already bound to another profile directory".into()),
            Err(error) => Err(error.clone()),
        }
    }

    pub(crate) fn clear_on_quit(data: elaris::engine_api::BrowsingData) -> Result<(), String> {
        #[cfg(feature = "ladybird-bridge")]
        {
            let (_, engine) = PROCESS_ENGINE
                .get()
                .and_then(|engine| engine.as_ref().ok())
                .ok_or_else(|| "web engine is unavailable".to_owned())?;
            let (finished, pending) = std::sync::mpsc::channel();
            engine.application().send(Command::ClearOnQuit(
                data,
                QuitCleanupReply(Arc::new(finished)),
            ));
            pending
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|error| format!("waiting for the web engine: {error}"))?
        }
        #[cfg(not(feature = "ladybird-bridge"))]
        {
            let _ = data;
            Err("web engine is unavailable".to_owned())
        }
    }

    pub(crate) fn same_runtime(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.updates, &other.updates)
    }

    /// Queues a view with the surface's current preview revision.
    pub(crate) fn open(
        &self,
        tab: TabId,
        surface: Surface,
        private: bool,
        display: elaris::engine_api::DisplayMetadata,
    ) {
        let revision = surface.preview_source.revision();
        self.bind(|command| self.send(command), tab);
        self.send(Command::Open(tab, surface, private, display, revision));
    }

    /// Names this owner's context before its view opens, unless the engine serves it by default.
    fn bind(&self, send: impl FnOnce(Command), tab: TabId) {
        if !self.owner.is_engine_default() {
            send(Command::BindTab(tab, self.owner.key(), self.lease.clone()));
        }
    }

    /// The command as this owner may send it: a setting of the engine's own session becomes one of
    /// the owner's session, which the engine keeps and applies when that session opens.
    fn scoped(&self, command: Command) -> Command {
        let Some(scope) = self.session_scope() else {
            return command;
        };
        let setting = match command {
            Command::SetForceDark(on, sites) => SessionCommand::ForceDark(on, sites),
            Command::SetAutoplay(default, sites) => SessionCommand::Autoplay(default, sites),
            Command::SetContentBlocking(enabled, _) => SessionCommand::ContentBlocking(enabled),
            Command::ClearBrowsingData(since, data) => {
                SessionCommand::ClearBrowsingData(since, data)
            }
            Command::SetPermissionDefault(kind, blocked) => {
                SessionCommand::PermissionDefault(kind, blocked)
            }
            Command::SetPermission(origin, kind, state) => {
                SessionCommand::Permission(origin, kind, state)
            }
            #[cfg(feature = "ladybird-bridge")]
            Command::SetPermissions(store) => SessionCommand::Permissions(store),
            other => return other,
        };
        Command::InSession(scope, setting)
    }

    /// Queues `command` and wakes the engine for it.
    pub(crate) fn send(&self, command: Command) {
        let command = self.scoped(command);
        if self.admit(&command)
            && self.commands.send(command).is_ok()
            && let Some(wake) = self.wake.get()
        {
            wake();
        }
    }

    /// The session this owner's downloads run in, when it is not the engine's own.
    pub(crate) fn session_scope(&self) -> Option<SessionScope> {
        if self.owner.is_engine_default() || self.owner.private {
            return None;
        }
        Some(SessionScope {
            key: self.owner.key(),
            lease: Arc::clone(self.lease.as_ref()?),
        })
    }

    /// This handle as the application's own interface uses it, for what is not any profile's:
    /// the Task Manager, the shared filter lists and shutting the engine down. Windows hand it only
    /// to those paths. It carries the same owner, so a private window gains nothing persistent.
    pub(crate) fn application(&self) -> Self {
        Self {
            application: true,
            ..self.clone()
        }
    }

    /// A handle for the window that `owner` describes. Commands from it reach only that owner's views.
    pub(crate) fn owned_by(&self, owner: Owner) -> Self {
        Self {
            owner,
            ..self.clone()
        }
    }

    /// This handle for an owner whose native session lives in the profile `lease` holds.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(crate) fn leased_by(
        &self,
        lease: Option<Arc<elaris_core::profiles::ProfileLease>>,
    ) -> Self {
        Self {
            lease,
            ..self.clone()
        }
    }

    /// This handle for a browser that is, or is not, private. The profile stays as it was.
    pub(crate) fn in_mode(&self, private: bool) -> Self {
        self.owned_by(Owner {
            private,
            ..self.owner
        })
    }

    /// Whether this handle's owner may send `command`. A refused command is never queued.
    fn admit(&self, command: &Command) -> bool {
        let caller = owner::Caller {
            owner: self.owner,
            application: self.application,
        };
        let admitted = self.ownership.admit(caller, command);
        if !admitted {
            elaris_core::log::warn!("engine", "refused a command for a view of another owner");
        }
        admitted
    }

    pub(crate) fn batch(&self) -> CommandBatch<'_> {
        CommandBatch {
            engine: self,
            queued: Cell::new(false),
        }
    }

    /// Takes only updates owned by this window's tabs. Other windows' notifications remain queued.
    pub(crate) fn updates_for(
        &self,
        tabs: impl FnOnce() -> Vec<TabId>,
        private: bool,
    ) -> Vec<Update> {
        let mut pending = self
            .updates
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let receiver = self
            .updates
            .receiver
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.extend(receiver.try_iter());
        if pending.is_empty() {
            return Vec::new();
        }
        let tabs = tabs();
        let window = Owner {
            private,
            ..self.owner
        }
        .key();
        let mut owned = Vec::new();
        let mut retained = VecDeque::new();
        while let Some(update) = pending.pop_front() {
            if let Update::Failed(error) = update {
                let mut failure = self
                    .updates
                    .failure
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                failure.0 += 1;
                failure.1 = error;
                continue;
            }
            // A download update goes only to the windows of the context its session belongs to,
            // and a private one only to private windows. Other windows' updates stay queued.
            if let Some(origin) = update.download_origin() {
                let private_mismatch = matches!(&update, Update::Download(_, download, _) if download.private != private);
                if origin != window || private_mismatch {
                    if let Update::Download(id, download, _) = &update {
                        use elaris_core::downloads::Status;
                        // Held progress keeps only its newest tick after the announcement. A
                        // private session's reset cancels its downloads, and only the
                        // cancellation is kept.
                        let id = *id;
                        let cancelled = download.private && download.status == Status::Cancelled;
                        let tick = download.status == Status::Downloading;
                        if cancelled || tick {
                            retained.retain(|queued| {
                                !matches!(queued, Update::Download(other, earlier, _) if *other == id
                                    && (cancelled
                                        || (tick && earlier.status == Status::Downloading && !earlier.announced)))
                            });
                        }
                    }
                    retained.push_back(update);
                    continue;
                }
            }
            match update_tab(&update) {
                Some(id) if !id.is_live() => {}
                Some(id) if tabs.contains(&id) => owned.push(update),
                Some(_) => retained.push_back(update),
                None => owned.push(update),
            }
        }
        *pending = retained;
        owned
    }

    /// Returns a terminal failure once for each window's observed revision.
    pub(crate) fn failure_after(&self, seen: u64) -> Option<(u64, String)> {
        let failure = self
            .updates
            .failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (failure.0 != seen).then(|| failure.clone())
    }

    /// Drops queued notifications for a view that its owning window has destroyed.
    pub(crate) fn discard_tab_updates(&self, tab: TabId) {
        let mut pending = self
            .updates
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.retain(|update| update_tab(update) != Some(tab));
    }

    /// Drops queued progress of private downloads once their session has ended, so a later
    /// private window does not list them again.
    pub(crate) fn discard_private_downloads(&self) {
        let mut pending = self
            .updates
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let receiver = self
            .updates
            .receiver
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.extend(receiver.try_iter());
        pending.retain(
            |update| !matches!(update, Update::Download(_, download, _) if download.private),
        );
    }

    /// How many times the engine has restarted after failing. A restart leaves every view closed,
    /// so a browser that sees this change opens its tabs again.
    pub(crate) fn restarts(&self) -> u64 {
        self.updates.restarts.load(Ordering::Acquire)
    }

    /// Asks the engine to close every view and stop, without waiting for it; the process waits
    /// for it as it exits.
    pub(crate) fn shut_down(&self) {
        self.application().send(Command::Shutdown);
    }
}

impl Update {
    /// The context whose session a download update is about, if it is one.
    fn download_origin(&self) -> Option<elaris_core::context::ContextKey> {
        match self {
            Self::Download(_, _, origin)
            | Self::DownloadStartFailed(_, _, origin)
            | Self::DownloadActionFailed(_, _, origin)
            | Self::DownloadDirectoryFailed(_, origin) => Some(*origin),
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
        | Update::NewTab(id, _, _, _)
        | Update::Popup(id, _, _)
        | Update::SourceTab(id, _)
        | Update::PopupClosed(id)
        | Update::Screenshot(id, _)
        | Update::ContextImage(id, _)
        | Update::Peek(id, _, _)
        | Update::ContextMenu(id, _)
        | Update::Clipboard(id, _)
        | Update::PointerLock(id, _)
        | Update::CloseDecision(id, _)
        | Update::FormPicker(id, _)
        | Update::Processes(id, _)
        | Update::EndProcessFailed(id, _) => Some(*id),
        Update::ContentBlockerLists(update) => Some(update.tab),
        _ => None,
    }
}

/// Applies every queued command in order, except resizes: only each tab's newest is applied,
/// after the rest. A live resize sends a size every UI frame, and laying out only the newest keeps
/// Ladybird on the size the window has now rather than working through old ones. Returns false
/// once the engine should stop, without applying anything queued after that.
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
fn drain(commands: &Receiver<Command>, mut apply: impl FnMut(Command)) -> bool {
    let mut resizes: Vec<(TabId, ViewCommand)> = Vec::new();
    loop {
        match commands.try_recv() {
            Ok(Command::Shutdown) | Err(TryRecvError::Disconnected) => return false,
            Ok(Command::View(tab, resize @ ViewCommand::Resize { .. })) => {
                resizes.retain(|(t, _)| *t != tab);
                resizes.push((tab, resize));
            }
            Ok(command) => apply(command),
            Err(TryRecvError::Empty) => break,
        }
    }
    for (tab, resize) in resizes {
        apply(Command::View(tab, resize));
    }
    true
}

/// The engine thread's side of an [`Engine`] with no thread behind it, for tests to play.
#[cfg(test)]
pub(crate) struct FakeEngine {
    pub(crate) commands: Receiver<Command>,
    pub(crate) updates: Sender<Update>,
}

#[cfg(test)]
impl Engine {
    /// Plays the engine thread restarting Ladybird.
    pub(crate) fn fake_restart(&self) {
        self.updates.restarts.fetch_add(1, Ordering::AcqRel);
    }

    pub(crate) fn fake() -> (Self, FakeEngine) {
        let (commands, received) = std::sync::mpsc::channel();
        let (sender, updates) = std::sync::mpsc::channel();
        let engine = Self {
            commands,
            owner: Owner::DEFAULT,
            lease: None,
            ownership: Arc::default(),
            application: false,
            updates: Arc::new(SharedUpdates {
                receiver: Mutex::new(updates),
                pending: Mutex::new(VecDeque::new()),
                restarts: AtomicU64::new(0),
                failure: Mutex::default(),
            }),
            wake: Wake::default(),
        };
        let fake = FakeEngine {
            commands: received,
            updates: sender,
        };
        (engine, fake)
    }
}

#[cfg(test)]
impl Surface {
    /// What the engine thread does as it shows a frame.
    pub(crate) fn fake_frame(&self) {
        self.count_frame();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn an_idle_engine_does_not_collect_window_tab_ids() {
        let (engine, fake) = Engine::fake();
        assert!(
            engine
                .updates_for(|| panic!("idle poll collected tabs"), false)
                .is_empty()
        );
        fake.updates.send(Update::Failed("gone".into())).unwrap();
        let collected = std::cell::Cell::new(false);
        engine.updates_for(
            || {
                collected.set(true);
                Vec::new()
            },
            false,
        );
        assert!(collected.get());
        assert_eq!(engine.failure_after(0), Some((1, "gone".into())));
    }

    #[test]
    fn progress_held_for_absent_windows_keeps_only_the_newest_tick() {
        let (engine, fake) = Engine::fake();
        let id = elaris_core::downloads::DownloadId::next().unwrap();
        for (status, bytes) in [
            (elaris_core::downloads::Status::Downloading, 0),
            (elaris_core::downloads::Status::Downloading, 1),
            (elaris_core::downloads::Status::Downloading, 2),
            (elaris_core::downloads::Status::Completed, 3),
        ] {
            fake.updates
                .send(Update::Download(
                    id,
                    elaris_core::downloads::Update {
                        filename: "file.zip".into(),
                        source_url: "https://example.com/file.zip".into(),
                        destination: None,
                        status,
                        bytes_downloaded: bytes,
                        total_bytes: None,
                        error: None,
                        private: false,
                        can_resume: false,
                        retrying: false,
                        announced: bytes == 0,
                        native_id: 1,
                    },
                    elaris_core::context::ContextKey::DEFAULT,
                ))
                .unwrap();
            // Only a private window polls.
            assert!(engine.updates_for(Vec::new, true).is_empty());
        }
        let held: Vec<_> = engine
            .updates_for(Vec::new, false)
            .into_iter()
            .map(|update| match update {
                Update::Download(_, download, _) => download.bytes_downloaded,
                _ => panic!("only downloads were sent"),
            })
            .collect();
        assert_eq!(held, [0, 2, 3]);
    }

    fn resize(tab: u64, width: i32) -> Command {
        Command::View(
            TabId::from_raw(tab),
            ViewCommand::Resize {
                width,
                height: 10,
                scale: 2.0,
            },
        )
    }

    fn focus(tab: u64) -> Command {
        Command::View(TabId::from_raw(tab), ViewCommand::Focus(true))
    }

    fn drained(queue: impl IntoIterator<Item = Command>) -> (Vec<Command>, bool) {
        let (sender, receiver) = channel();
        queue.into_iter().for_each(|c| sender.send(c).unwrap());
        let mut applied = Vec::new();
        let open = drain(&receiver, |c| applied.push(c));
        (applied, open)
    }

    #[test]
    fn applies_only_each_tabs_newest_resize_after_the_rest() {
        let (applied, open) = drained([
            resize(1, 1),
            focus(1),
            resize(2, 5),
            resize(1, 2),
            Command::ColorScheme(true),
            resize(1, 3),
        ]);
        assert!(open);
        assert_eq!(
            applied,
            [
                focus(1),
                Command::ColorScheme(true),
                resize(2, 5),
                resize(1, 3)
            ]
        );
    }

    #[test]
    fn stops_at_shutdown_without_applying_what_follows() {
        let (applied, open) = drained([focus(1), resize(1, 1), Command::Shutdown, focus(2)]);
        assert!(!open);
        assert_eq!(applied, [focus(1)]);
    }

    #[test]
    fn stops_once_the_browser_drops_its_engine() {
        let (sender, receiver) = channel::<Command>();
        drop(sender);
        assert!(!drain(&receiver, |_| unreachable!()));
    }

    #[test]
    fn sending_wakes_the_engine_once_it_can_be_woken() {
        let (engine, fake) = Engine::fake();
        engine.send(focus(1));
        let woken = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&woken);
        let _ = engine.wake.set(Box::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        engine.shut_down();
        assert_eq!(woken.load(Ordering::Relaxed), 1);
        let queued: Vec<_> = fake.commands.try_iter().collect();
        assert_eq!(queued, [focus(1), Command::Shutdown]);
    }

    #[test]
    fn command_batches_wake_only_after_queuing_and_on_early_exit() {
        let (engine, fake) = Engine::fake();
        let woken = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&woken);
        let _ = engine.wake.set(Box::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));

        drop(engine.batch());
        assert_eq!(woken.load(Ordering::Relaxed), 0);
        {
            let batch = engine.batch();
            batch.send(focus(1));
            batch.send(resize(1, 100));
            assert_eq!(woken.load(Ordering::Relaxed), 0);
        }
        assert_eq!(woken.load(Ordering::Relaxed), 1);
        assert_eq!(
            fake.commands.try_iter().collect::<Vec<_>>(),
            [focus(1), resize(1, 100)]
        );

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let batch = engine.batch();
            batch.send(focus(2));
            panic!("exit before the batch's end");
        }));
        assert!(result.is_err());
        assert_eq!(woken.load(Ordering::Relaxed), 2);
        assert_eq!(fake.commands.try_iter().collect::<Vec<_>>(), [focus(2)]);

        engine.send(focus(3));
        engine.send(focus(4));
        assert_eq!(woken.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn switching_tabs_wakes_once_and_preserves_command_order() {
        let (engine, fake) = Engine::fake();
        let mut browser = crate::browser::Browser::default();
        browser.note_scale(1.0);
        browser.note_dark(false);
        browser.set_viewport([100.0, 50.0]);
        browser.set_window_focus(true);
        browser.set_viewport_focus(true);
        let first = browser.open_tab("example.com").unwrap();
        let second = browser.open_tab("example.org").unwrap();
        browser.connect(engine.clone());
        browser.poll();
        browser.set_viewport([120.0, 50.0]);
        browser.poll();
        fake.commands.try_iter().for_each(drop);

        let woken = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&woken);
        let _ = engine.wake.set(Box::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        browser.activate_tab(second);
        assert_eq!(woken.load(Ordering::Relaxed), 1);
        assert_eq!(
            fake.commands.try_iter().collect::<Vec<_>>(),
            [
                Command::View(first, ViewCommand::Focus(false)),
                Command::View(first, ViewCommand::Visible(false)),
                Command::View(second, ViewCommand::Visible(true)),
                Command::View(
                    second,
                    ViewCommand::Resize {
                        width: 120,
                        height: 50,
                        scale: 1.0
                    }
                ),
                Command::View(second, ViewCommand::Focus(true)),
            ]
        );
        browser.activate_tab(first);
        assert_eq!(woken.load(Ordering::Relaxed), 2);
        assert_eq!(
            fake.commands.try_iter().collect::<Vec<_>>(),
            [
                Command::View(second, ViewCommand::Focus(false)),
                Command::View(first, ViewCommand::Visible(true)),
                Command::View(first, ViewCommand::Focus(true)),
                Command::View(second, ViewCommand::Visible(false)),
            ]
        );
        browser.poll();
        assert_eq!(woken.load(Ordering::Relaxed), 2);
        assert!(fake.commands.try_recv().is_err());
    }

    #[test]
    fn surfaces_are_equal_only_to_themselves() {
        let surface = Surface::default();
        assert_eq!(surface, surface.clone());
        assert_ne!(surface, Surface::default());
    }

    #[test]
    fn reopened_views_capture_preview_revision_before_later_navigation() {
        let (engine, fake) = Engine::fake();
        let surface = Surface::default();
        let tab = TabId::from_raw(1);
        for _ in 0..3 {
            surface.request_preview_invalidation();
        }
        engine.open(tab, surface.clone(), false, 60.0.into());
        let restore = ViewCommand::Restore("https://example.com".into());
        assert!(restore.invalidates_preview());
        surface.request_preview_invalidation();
        engine.send(Command::View(tab, restore));
        let queued: Vec<_> = fake.commands.try_iter().collect();
        assert!(matches!(&queued[0], Command::Open(_, _, _, _, 3)));
        assert_eq!(surface.preview_source.revision(), 4);
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    use elaris_core::context::{ContainerId, ContextKey, ProfileId};
    use elaris_core::paths::Paths;
    use elaris_core::profiles::ProfileRegistry;

    /// Two windows of different profiles on one engine, as their own handles would be.
    fn two_profiles() -> (tempfile::TempDir, Engine, Engine, FakeEngine) {
        let dir = tempfile::tempdir().unwrap();
        let registry = ProfileRegistry::open(Paths::for_profile_root(dir.path())).unwrap();
        let other = registry.create("Other").unwrap();
        let (engine, fake) = Engine::fake();
        let first = engine.owned_by(Owner {
            profile: ProfileId::DEFAULT,
            container: ContainerId::DEFAULT,
            private: false,
        });
        let second = engine.owned_by(Owner {
            profile: other,
            container: ContainerId::DEFAULT,
            private: false,
        });
        (dir, first, second, fake)
    }

    fn open(engine: &Engine, tab: TabId, private: bool) {
        engine.open(tab, Surface::default(), private, 60.0.into());
    }

    fn reload(tab: TabId) -> Command {
        Command::View(tab, ViewCommand::Reload)
    }

    fn queued(fake: &FakeEngine) -> Vec<String> {
        fake.commands
            .try_iter()
            // The context a handle names before it opens a view is checked in its own test.
            .filter(|command| !matches!(command, Command::BindTab(..)))
            .map(|command| match command {
                Command::Open(tab, ..) => format!("open {}", tab.raw()),
                Command::Close(tab) => format!("close {}", tab.raw()),
                Command::View(tab, _) => format!("view {}", tab.raw()),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_profile_cannot_command_a_view_of_another() {
        let (_dir, first, second, fake) = two_profiles();
        let (a, b) = (TabId::next(), TabId::next());
        open(&first, a, false);
        open(&second, b, false);
        // Interleaved: each profile acts on its own tab and then reaches for the other's.
        first.send(reload(a));
        second.send(reload(a));
        second.send(reload(b));
        first.send(reload(b));
        second.send(Command::Close(a));
        first.send(Command::SetDisplay(vec![a, b], 60.0.into()));
        first.send(Command::Close(a));
        second.send(Command::PreflightClose(b));
        first.send(Command::PreflightClose(b));

        assert_eq!(
            queued(&fake),
            [
                format!("open {}", a.raw()),
                format!("open {}", b.raw()),
                format!("view {}", a.raw()),
                format!("view {}", b.raw()),
                format!("close {}", a.raw()),
                format!("PreflightClose(TabId({}))", b.raw()),
            ]
        );
    }

    /// Every answer to something a page asked for goes to the view that asked. A profile that
    /// knows another's tab cannot answer its passkey ceremony, permission prompt, dialog, picker
    /// or external-link question, whatever request number it names.
    #[test]
    fn prompt_replies_stay_with_the_profile_that_owns_the_view() {
        let (_dir, first, second, fake) = two_profiles();
        let (a, b) = (TabId::next(), TabId::next());
        open(&first, a, false);
        open(&second, b, false);
        let replies = |tab| {
            [
                ViewCommand::ReplyToPasskey {
                    request_id: 1,
                    answer: elaris::engine_api::PasskeyAnswer::Pin("1234".into()),
                },
                ViewCommand::ReplyToPasskey {
                    request_id: 1,
                    answer: elaris::engine_api::PasskeyAnswer::Choose(0),
                },
                ViewCommand::ReplyToPermission {
                    request_id: 1,
                    choice: Some(true),
                },
                ViewCommand::ReplyToDialog {
                    request_id: 1,
                    response: Some("x".into()),
                },
                ViewCommand::ReplyToPicker {
                    request_id: 1,
                    response: None,
                },
                ViewCommand::ReplyToExternalUrl {
                    request_id: 1,
                    open: true,
                },
            ]
            .into_iter()
            .map(move |reply| Command::View(tab, reply))
        };
        let own = replies(a).count();
        for command in replies(a) {
            second.send(command);
        }
        for command in replies(b) {
            first.send(command);
        }
        // Only the two opens got through: nothing answered across profiles.
        assert_eq!(
            queued(&fake),
            [format!("open {}", a.raw()), format!("open {}", b.raw())]
        );
        // Positive control: the owner's own replies are admitted.
        for command in replies(a) {
            first.send(command);
        }
        assert_eq!(queued(&fake).len(), own);
    }

    /// Filter lists and their rules are the application's, shared by every session. Only the
    /// application's own interface may manage them, never a window's ordinary handle, and never a
    /// private window, whichever tab it names.
    #[test]
    fn only_the_application_manages_content_blocker_lists() {
        let (_dir, first, second, fake) = two_profiles();
        let private = first.in_mode(true);
        let (a, b, p) = (TabId::next(), TabId::next(), TabId::next());
        open(&first, a, false);
        open(&second, b, false);
        open(&private, p, true);
        let _ = queued(&fake);
        let commands = |tab: TabId| {
            vec![
                Command::AddContentBlockerSubscription {
                    tab,
                    url: "https://example.test/list.txt".into(),
                },
                Command::ImportContentBlockerList {
                    tab,
                    name: "x".into(),
                    contents: String::new(),
                },
                Command::RemoveContentBlockerList {
                    tab,
                    identifier: "x".into(),
                },
                Command::GetContentBlockerLists(tab),
            ]
        };
        let rules = || Command::SetCustomContentBlockerFilters(String::new());
        // Ordinary handles hold no such authority: default, secondary or private.
        for (handle, tab) in [(&first, a), (&second, b), (&private, p)] {
            for command in commands(tab).into_iter().chain([rules()]) {
                handle.send(command);
            }
        }
        assert_eq!(queued(&fake).len(), 0);
        // With the application's authority a tab is still the sender's own to name.
        for command in commands(a) {
            second.application().send(command);
        }
        assert_eq!(
            queued(&fake).len(),
            0,
            "another profile's tab is no authority"
        );
        // A private window gains nothing persistent from it.
        for command in commands(p).into_iter().chain([rules()]) {
            private.application().send(command);
        }
        assert_eq!(queued(&fake).len(), 0);
        // Positive controls: the default and a secondary profile's ordinary windows.
        for (handle, tab) in [(&first, a), (&second, b)] {
            for command in commands(tab).into_iter().chain([rules()]) {
                handle.application().send(command);
            }
        }
        assert_eq!(queued(&fake).len(), 10);
    }

    #[test]
    fn only_the_engines_own_profile_changes_engine_wide_state() {
        let (_dir, first, second, fake) = two_profiles();
        // Conflicting settings from two profiles: the other profile's never reach the engine, so
        // they cannot change what the default profile browses with.
        for engine in [&second, &first, &second] {
            engine.send(Command::SetForceDark(true, Vec::new()));
            engine.send(Command::SetContentBlocking(true, Vec::new()));
            engine.send(Command::SetDownloadDirectory(None));
            engine.send(Command::SetPermissionDefault(PermissionKind::Camera, true));
            engine.send(Command::ClearBrowsingData(None, Default::default()));
        }
        assert_eq!(queued(&fake).len(), 5);
    }

    fn download(private: bool) -> DownloadUpdate {
        DownloadUpdate {
            filename: "file.zip".into(),
            source_url: "https://example.com/file.zip".into(),
            destination: None,
            status: elaris_core::downloads::Status::Downloading,
            bytes_downloaded: 1,
            total_bytes: None,
            error: None,
            private,
            can_resume: false,
            retrying: false,
            announced: true,
            native_id: 1,
        }
    }

    /// Actions on transfers stay with the window kind that owns them, whichever identifier is
    /// named, and a profile's session transfers only with its own scope.
    #[test]
    fn download_actions_stay_with_their_own_kind_of_window() {
        let (_dir, first, second, fake) = two_profiles();
        let private = first.in_mode(true);
        let id = DownloadId::next().unwrap();
        let act = |private| Command::DownloadAction(id, DownloadAction::Cancel, private);
        private.send(act(false));
        first.send(act(true));
        second.send(act(false));
        second.send(act(true));
        private.send(Command::StartDownload(
            id,
            DownloadRequest::new("https://example.com/"),
        ));
        assert!(queued(&fake).is_empty());
        // Negative controls: each window's own.
        first.send(act(false));
        private.send(act(true));
        assert_eq!(queued(&fake).len(), 2);
    }

    /// A download update goes only to the windows of the context its session belongs to. It
    /// waits for them, and closing a window never hands it to another.
    #[test]
    fn download_updates_reach_only_their_own_contexts_windows() {
        let (_dir, first, second, fake) = two_profiles();
        let private = first.in_mode(true);
        let origin = second.owner.key();
        let id = DownloadId::next().unwrap();
        // The same identifier from two sessions does not collide: they are different updates.
        for (id, origin, private) in [
            (id, origin, false),
            (id, ContextKey::DEFAULT, false),
            (id, ContextKey::Private(ProfileId::DEFAULT), true),
        ] {
            fake.updates
                .send(Update::Download(id, download(private), origin))
                .unwrap();
        }
        fake.updates
            .send(Update::DownloadActionFailed(id, "no".into(), origin))
            .unwrap();
        let origins = |updates: Vec<Update>| -> Vec<ContextKey> {
            updates.iter().filter_map(Update::download_origin).collect()
        };
        assert_eq!(
            origins(first.updates_for(Vec::new, false)),
            [ContextKey::DEFAULT]
        );
        assert_eq!(
            origins(private.updates_for(Vec::new, true)),
            [ContextKey::Private(ProfileId::DEFAULT)]
        );
        // With every window of the profile closed, nothing is redirected to another's.
        assert!(first.updates_for(Vec::new, false).is_empty());
        assert!(private.updates_for(Vec::new, true).is_empty());
        assert_eq!(
            origins(second.updates_for(Vec::new, false)),
            [origin, origin]
        );
    }

    /// A private window of the default profile is not the default profile's ordinary session: it
    /// cannot change or clear what persists, though its UI might offer to.
    #[test]
    fn a_private_window_cannot_change_the_default_sessions_state() {
        let (_dir, first, _second, fake) = two_profiles();
        let private = first.in_mode(true);
        let default_session = || {
            vec![
                Command::SetForceDark(true, Vec::new()),
                Command::SetContentBlocking(true, Vec::new()),
                Command::SetDownloadDirectory(None),
                Command::SetPermissionDefault(PermissionKind::Camera, true),
                Command::ClearBrowsingData(None, Default::default()),
                Command::SetAutoplay(elaris_core::permissions::AutoplayPolicy::Block, Vec::new()),
            ]
        };
        for command in default_session() {
            private.send(command);
            private
                .application()
                .send(Command::ClearBrowsingData(None, Default::default()));
        }
        assert!(queued(&fake).is_empty());
        // Negative control: the same commands from the ordinary window are admitted.
        for command in default_session() {
            first.send(command);
        }
        assert_eq!(queued(&fake).len(), 6);
        // Appearance is shared by every window and stays open to a private one.
        private.send(Command::ColorScheme(true));
        assert_eq!(queued(&fake).len(), 1);
    }

    /// Reading processes, ending one and stopping the engine are the application's, sent through
    /// its own handle for a tab the sender owns. An ordinary handle cannot, whoever it is.
    #[test]
    fn process_commands_need_the_applications_authority() {
        let (_dir, first, second, fake) = two_profiles();
        let private = first.in_mode(true);
        let (a, b, p) = (TabId::next(), TabId::next(), TabId::next());
        open(&first, a, false);
        open(&second, b, false);
        open(&private, p, true);
        let _ = queued(&fake);
        let commands = |tab| [Command::Processes(tab), Command::EndProcess(tab, 7, 1234)];
        for (handle, tab) in [(&first, a), (&second, b), (&private, p)] {
            for command in commands(tab) {
                handle.send(command);
            }
            handle.send(Command::Shutdown);
        }
        assert!(queued(&fake).is_empty(), "no ordinary handle may");
        // The Task Manager's tab must be the sender's own.
        second.application().send(Command::Processes(a));
        second.application().send(Command::EndProcess(a, 7, 1234));
        assert!(queued(&fake).is_empty());
        // Positive controls: the application's handle, for each kind of window.
        for (handle, tab) in [(&first, a), (&second, b), (&private, p)] {
            for command in commands(tab) {
                handle.application().send(command);
            }
        }
        assert_eq!(queued(&fake).len(), 6);
    }

    #[test]
    fn a_view_cannot_open_in_the_wrong_mode_or_take_a_tab_that_exists() {
        let (_dir, first, second, fake) = two_profiles();
        let (a, b) = (TabId::next(), TabId::next());
        // A non-private window cannot open a private view, whichever tab it names.
        open(&first, a, true);
        assert!(queued(&fake).is_empty());
        open(&first, a, false);
        open(&first, b, false);
        // A tab another profile already owns cannot be taken by opening it again.
        open(&second, a, false);
        open(&second, b, false);
        assert_eq!(
            queued(&fake),
            [format!("open {}", a.raw()), format!("open {}", b.raw())]
        );
    }

    #[test]
    fn a_closed_tab_is_not_claimed_by_another_profile_and_a_reset_keeps_its_owner() {
        let (_dir, first, second, fake) = two_profiles();
        let a = TabId::next();
        open(&first, a, false);
        first.send(Command::CloseForReset(a, 1));
        // The reset reuses the identity: only its owner can open it again.
        open(&second, a, false);
        open(&first, a, false);
        first.send(Command::Close(a));
        // A closed tab stays its owner's, so it can wake, and nobody else can take or command it.
        open(&second, a, false);
        second.send(reload(a));
        open(&first, a, false);
        assert_eq!(
            queued(&fake),
            [
                format!("open {}", a.raw()),
                format!("{:?}", Command::CloseForReset(a, 1)),
                format!("open {}", a.raw()),
                format!("close {}", a.raw()),
                format!("open {}", a.raw()),
            ]
        );
    }

    /// A context cannot claim a tab another has named or opened, nor one the browser never issued,
    /// and a naming is used up by the open it was for.
    #[test]
    fn a_tab_binds_only_once_to_the_owner_that_names_it() {
        let (_dir, first, second, _fake) = two_profiles();
        let named = |engine: &Engine, tab: TabId| {
            engine.admit(&Command::BindTab(
                tab,
                engine.owner.key(),
                engine.lease.clone(),
            ))
        };
        let (a, b) = (TabId::next(), TabId::next());
        // The second profile names a tab first: nobody else can open or name it afterwards.
        assert!(named(&second, a));
        assert!(!named(&first, a), "a pending tab is not another's to name");
        assert!(!named(&second, a), "a naming is not repeated");
        assert!(
            !first.admit(&open_command(a)),
            "nor opened from another context"
        );
        assert!(second.admit(&open_command(a)));
        assert!(!named(&first, a), "an open tab is not another's to name");
        // The naming was used up: the same owner must name again before reopening.
        assert!(!second.admit(&open_command(a)));
        assert!(named(&second, a));
        assert!(second.admit(&open_command(a)));
        // A tab the browser never issued cannot be named or opened by anyone.
        let forged = TabId::from_raw(u64::MAX - 7);
        assert!(!named(&second, forged));
        assert!(!first.admit(&open_command(forged)));
        // A released tab is stale: its identity can no longer be claimed.
        b.release();
        assert!(!named(&second, b));
        assert!(!first.admit(&open_command(b)));
    }

    fn open_command(tab: TabId) -> Command {
        Command::Open(tab, Surface::default(), false, 60.0.into(), 0)
    }

    /// A tab named by one context cannot be opened by another, and a refused open leaves the
    /// owner's naming in place.
    #[test]
    fn another_owner_cannot_consume_a_pending_binding() {
        let (_dir, first, second, _fake) = two_profiles();
        let a = TabId::next();
        let key = second.owner.key();
        assert!(second.admit(&Command::BindTab(a, key, second.lease.clone())));
        // The default profile opens it with no naming of its own, as it always may for a tab
        // nobody else has claimed. This one is claimed, so it is refused.
        assert!(!first.admit(&open_command(a)));
        assert!(second.admit(&open_command(a)));
    }

    /// A popup keeps the context of the tab that opened it, and only its owner can adopt one.
    #[test]
    fn popups_join_only_their_openers_owner() {
        let (_dir, first, second, _fake) = two_profiles();
        let (opener, popup, other) = (TabId::next(), TabId::next(), TabId::next());
        assert!(first.admit(&open_command(opener)));
        let adopt = |source, tab| Command::AdoptPopup {
            source,
            request: 1,
            tab,
            surface: Surface::default(),
            display: 60.0.into(),
        };
        assert!(
            !second.admit(&adopt(opener, popup)),
            "another context's opener"
        );
        assert!(first.admit(&adopt(opener, popup)));
        assert!(!second.admit(&reload(popup)));
        assert!(
            !first.admit(&adopt(opener, popup)),
            "a popup is adopted once"
        );
        assert!(!first.admit(&adopt(opener, TabId::from_raw(u64::MAX - 9))));
        assert!(
            !first.admit(&adopt(other, TabId::next())),
            "an opener nobody opened"
        );
    }
}
