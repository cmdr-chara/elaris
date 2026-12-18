//! Native integration and callback events.

// Preserve existing bridge clients and examples.
pub use crate::engine_api::*;
#[cfg(any(test, feature = "ladybird-bridge"))]
mod accessibility;
#[cfg(feature = "ladybird-bridge")]
mod bridge;
mod passkey;
#[cfg(all(feature = "ladybird-bridge", target_os = "macos"))]
pub use bridge::schedule_resize;
#[cfg(feature = "ladybird-bridge")]
pub use bridge::{
    Ladybird, Waker, WebView, gpu_frames_supported, request_gpu_frames, set_presentation_device,
};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionButton {
    /// The engine's number for the button, or [`Self::INSTALLED`] for an extension named only
    /// because it is installed, which no page is showing the button of.
    pub serial: u64,
    pub name: String,
    pub enabled: bool,
    pub icon: Option<Favicon>,
}

impl ExtensionButton {
    pub const INSTALLED: u64 = 0;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionPromptKind {
    /// An install to accept or decline, which only the extensions page raises.
    Install,
    Permission,
    Notice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionPrompt {
    pub token: u64,
    pub kind: ExtensionPromptKind,
    pub message: String,
}

/// What a tab's extension button is asked to do.
#[derive(Debug, PartialEq)]
pub enum ExtensionCommand {
    Click(u64),
    Remove(u64),
    Answer(u64, bool),
}

/// An extension the user installed, as the extensions page lists it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct InstalledExtension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    /// Running now, which an enabled extension may not be yet, or any longer if it failed to start.
    pub loaded: bool,
    /// A new version waits for the next start.
    #[serde(default)]
    pub update_pending: bool,
    /// Removed, and gone at the next start if it could not be deleted now.
    #[serde(default)]
    pub removal_pending: bool,
    #[serde(default)]
    pub has_options: bool,
    /// What it may do, in the engine's words. None when its package could not be read.
    #[serde(default)]
    pub permissions: Option<Vec<ExtensionPermissions>>,
}

/// One heading of what an extension may do, with a line for each thing.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct ExtensionPermissions {
    pub heading: String,
    pub lines: Vec<String>,
}

/// What the extensions page asks the engine to do with the installed extensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionManagement {
    /// Only list them.
    List,
    SetEnabled(String, bool),
    Remove(String),
    /// Open the extension's options page in a tab.
    Options(String),
    /// Read the package at this path, which the engine answers with an install to accept.
    Install(std::path::PathBuf),
    /// Accept or decline the install with this request.
    Answer(u64, bool),
}

/// The installed extensions after a [`ExtensionManagement`], and what the user is asked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct ExtensionList {
    pub extensions: Vec<InstalledExtension>,
    #[serde(default)]
    pub prompt: Option<ManagedPrompt>,
}

/// An install to answer, or what went wrong, which an extension action raised.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct ManagedPrompt {
    pub kind: ManagedPromptKind,
    pub request: u64,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagedPromptKind {
    Install,
    Notice,
}

impl ManagedPrompt {
    /// The prompt as a tab shows it.
    pub fn into_prompt(self) -> ExtensionPrompt {
        ExtensionPrompt {
            token: self.request,
            kind: match self.kind {
                ManagedPromptKind::Install => ExtensionPromptKind::Install,
                ManagedPromptKind::Notice => ExtensionPromptKind::Notice,
            },
            message: self.message,
        }
    }
}

/// What a view raised, delivered with the id it was created with.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Extension(Option<ExtensionButton>),
    ExtensionPrompt(Option<ExtensionPrompt>),
    Navigation(String),
    /// The active top-level document committed this URL, or a history traversal completed.
    NavigationCommitted(String),
    NewTab {
        url: String,
        request: u64,
        activate: bool,
    },
    /// A Shift-clicked hyperlink whose prepared navigation is still owned by its source view.
    Peek {
        url: String,
        request: u64,
    },
    /// The active document is an engine error page or its renderer crashed.
    LoadError(String),
    /// The absolute destination of the hovered link, or an empty string when it is cleared.
    HoveredLink(String),
    /// The hovered element's tooltip, or an empty string when it is cleared.
    Tooltip(String),
    /// Ladybird's standard cursor name.
    Cursor(String),
    PageDialog(Option<PageDialog>),
    PermissionPrompt(Option<PermissionPrompt>),
    ExternalUrl(Option<ExternalUrl>),
    /// The step of a passkey ceremony the user is asked to take, or `None` once it is gone.
    Passkey(Option<PasskeyPrompt>),
    /// Browser-level completion of [`Ladybird::clear_browsing_data`].
    BrowsingDataCleared {
        request: u64,
        cleared: bool,
    },
    Accessibility(AccessibilityEvent),
    WebFullscreen(bool),
    /// Whether the page is playing audio.
    PlayingAudio(bool),
    /// What the page can be translated into.
    Translation(Translation),
    /// Ladybird kept what the tab holds so its view can close, or kept the tab loaded for the
    /// reasons its `DiscardBlockers` bits give.
    Discarded {
        kept: bool,
        blockers: u32,
    },
    /// Where a screenshot was saved, or why it could not be.
    Screenshot(Result<std::path::PathBuf, String>),
    /// The page's process ended, or `None` once a reload recovered the tab.
    Crashed(Option<Crash>),
    /// A wheel event finished; `cancelled` when the page called preventDefault on it, and
    /// `scrolled_horizontally` when its scrolling moved a scroller along the x axis.
    WheelResult {
        cancelled: bool,
        scrolled_horizontally: bool,
    },
    /// The Compositor shows the view's frames in this CoreAnimation context (0: no longer).
    RemoteLayer {
        context_id: u64,
    },
    /// The frame snapshot [`WebView::request_snapshot`] asked for, as favicon-style RGBA pixels;
    /// `None` when the view had no frame.
    Snapshot {
        revision: u64,
        frame: Option<Favicon>,
        edge_color: Option<[u8; 3]>,
    },
    /// The image a context menu was opened on, which [`WebView::copy_context_image`] asked for.
    ContextImage(Option<Favicon>),
    Popup {
        request: u64,
        activate: bool,
    },
    ExtensionPopup {
        request: u64,
        name: String,
    },
    ExtensionSize {
        width: u32,
        height: u32,
    },
    Activate,
    PopupClosed,
    /// The tab holding the page's source, pending until the host adopts it as a popup.
    SourceTab {
        request: u64,
        activate: bool,
    },
    PermissionUse {
        key: String,
        visible: bool,
    },
    PermissionSaved {
        origin: String,
        key: String,
        allowed: bool,
    },
    CloseDecision(bool),
    FormPicker(Option<(u64, FormPicker)>),
    ContextMenu(PageMenu),
    Clipboard(String),
    ImeCaret(Option<[i32; 4]>),
    /// The page asked for the pointer, or its lock ended.
    PointerLock(bool),
    Title(String),
    Loading(bool),
    ReadyToPaint,
    /// The requested session history targets, starting with the closest entry.
    NavigationItems {
        request: u64,
        items: Vec<NavigationItem>,
    },
    /// Whether the view can go back or forward through its session history now.
    History {
        back: bool,
        forward: bool,
    },
    /// The page's favicon changed, or was cleared when its active document changed.
    Favicon(Option<Favicon>),
    /// Ladybird completed a find request for a view.
    FindResult {
        request_id: u64,
        current_match_index: u64,
        total_match_count: Option<u64>,
    },
    /// The selected webpage text returned for a find bar opened on that view.
    SelectedText {
        request_id: u64,
        text: String,
    },
    /// A copied download snapshot raised by Ladybird's application-level downloader.
    Download(elaris_core::downloads::Update),
    /// A transfer of a native session other than the engine's own, which owns its identifiers.
    SessionCommand(
        elaris_core::context::NativeSessionId,
        elaris_core::downloads::Update,
    ),
}

/// The frame a view displays, in device pixels. [`WebView::copy_frame`] returns its pixels as
/// tightly packed, opaque RGBA8 rows of `stride` bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub scale: f64,
    /// `[x, y, width, height]` changed since the last copy; empty when nothing did.
    pub damage: [i32; 4],
    pub serial: u64,
}

/// The frame a view displays, shared with the GPU instead of copied ([`WebView::gpu_frame`]).
#[derive(Debug)]
pub struct GpuFrame {
    /// A borrowed `IOSurfaceRef` of exactly `width` x `height` pixels, the bridge's own copy of the
    /// frame. It stays unchanged until [`WebView::release_frames`] reports a newer frame drawn.
    #[cfg(target_os = "macos")]
    pub io_surface: *mut std::ffi::c_void,
    /// The frame's single-plane dmabuf, a descriptor this frame owns. The same backing store
    /// shows the same buffer every time, named by `bitmap_id`.
    #[cfg(target_os = "linux")]
    pub dmabuf: DmabufPlane,
    /// The backing store the frame is in, which the bridge reuses for later frames.
    #[cfg(target_os = "linux")]
    pub bitmap_id: i32,
    /// The frame's size in device pixels.
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub serial: u64,
}

/// Where a dmabuf's one plane lies, as the DRM format and modifier describe it.
#[cfg(target_os = "linux")]
#[derive(Debug)]
pub struct DmabufPlane {
    pub fd: std::os::fd::OwnedFd,
    pub offset: u32,
    pub stride: u32,
    pub format: u32,
    pub modifier: u64,
    /// The dmabuf's own size in pixels, which its layout depends on. The frame is its top-left
    /// corner, and can be smaller.
    pub size: [u32; 2],
}

/// What asking for the frame as a GPU surface found.
#[derive(Debug)]
pub enum GpuPoll {
    /// Ladybird fell back to shared CPU pixels.
    #[cfg(target_os = "linux")]
    Bitmap,
    /// The view has not presented a frame yet.
    NoFrame,
    /// Every surface is still with the host's GPU; ask again after releasing frames.
    Busy,
    Frame(GpuFrame),
}
