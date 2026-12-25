// SPDX-License-Identifier: GPL-3.0-only

//! Shared page data and input values. Native events and frame handles stay in the adapter.

mod accessibility;
mod passkey;
pub use accessibility::{AccessibilityEvent, AccessibilityNode};
pub use passkey::{
    ChoiceKind, PasskeyAnswer, PasskeyMessage, PasskeyPrompt, PasskeyStep, PhoneState, PinReason,
    QrCode, SecurityKeyAction,
};

/// Display timing for the engine's compositor. An absent ID uses timer-based pacing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayMetadata {
    pub id: Option<u32>,
    pub refresh_rate: f64,
}

impl From<f64> for DisplayMetadata {
    fn from(refresh_rate: f64) -> Self {
        Self {
            id: None,
            refresh_rate,
        }
    }
}

/// the engine's hit-tested target. Opening it uses the retained navigation descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageMenu {
    pub request: u64,
    pub url: String,
    pub image: bool,
    /// The engine holds the image the menu was opened on, so Copy Image can copy it.
    pub copyable_image: bool,
    pub editable: bool,
    pub selection: String,
    /// Set when the menu was opened on a video or audio element.
    pub media: Option<MediaMenu>,
    /// What extensions add to the menu, such as a password manager's fill entries.
    pub extensions: Vec<ExtensionMenu>,
}

/// The items one extension adds to a page menu, each after its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionMenu {
    pub id: String,
    pub name: String,
    pub items: Vec<ExtensionMenuItem>,
}

/// One entry of an extension's page menu. A click goes back to the extension by `id`, which the
/// engine keeps until the next menu opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionMenuItem {
    pub id: u64,
    pub parent: Option<u64>,
    pub kind: ExtensionMenuItemKind,
    pub title: String,
    pub enabled: bool,
    pub checked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionMenuItemKind {
    Normal,
    Checkbox,
    Radio,
    Separator,
}

impl ExtensionMenu {
    /// Reads the engine's `[{"id","name","items":[{"id","parent","type","title","enabled",
    /// "checked"}]}]`. Anything unreadable is left out, so a bad extension never loses the page's
    /// own menu.
    pub fn parse_list(json: &str) -> Vec<Self> {
        let Ok(serde_json::Value::Array(menus)) = serde_json::from_str(json) else {
            return Vec::new();
        };
        menus
            .iter()
            .filter_map(|menu| {
                let items: Vec<_> = menu
                    .get("items")?
                    .as_array()?
                    .iter()
                    .filter_map(ExtensionMenuItem::parse)
                    .collect();
                let id = menu.get("id")?.as_str()?.to_owned();
                let name = menu.get("name")?.as_str()?.to_owned();
                (!items.is_empty()).then_some(Self { id, name, items })
            })
            .collect()
    }
}

impl ExtensionMenuItem {
    fn parse(value: &serde_json::Value) -> Option<Self> {
        Some(Self {
            id: value.get("id")?.as_u64()?,
            parent: value.get("parent").and_then(serde_json::Value::as_u64),
            kind: match value.get("type")?.as_str()? {
                "checkbox" => ExtensionMenuItemKind::Checkbox,
                "radio" => ExtensionMenuItemKind::Radio,
                "separator" => ExtensionMenuItemKind::Separator,
                _ => ExtensionMenuItemKind::Normal,
            },
            title: value.get("title")?.as_str()?.to_owned(),
            enabled: value.get("enabled").and_then(serde_json::Value::as_bool)?,
            checked: value.get("checked").and_then(serde_json::Value::as_bool)?,
        })
    }
}

/// The state of the media a context menu was opened on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaMenu {
    pub playing: bool,
    pub muted: bool,
    pub can_enter_picture_in_picture: bool,
    pub in_picture_in_picture: bool,
}

/// What a media context menu asks the engine to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    TogglePlay,
    ToggleMute,
    TogglePictureInPicture,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlaybackAction {
    Play,
    Pause,
    Previous,
    Next,
    Seek(f64),
}

#[derive(Debug, Default, Clone, PartialEq, serde::Deserialize)]
pub struct Playback {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub previous: bool,
    pub next: bool,
    pub elapsed: Option<f64>,
    pub duration: Option<f64>,
}

/// What a paste puts on the page's clipboard. Plain text is always there; HTML and an image are
/// pasted in full unless `plain_text_only` keeps only the text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastedContent {
    pub text: String,
    pub html: Option<String>,
    /// PNG bytes.
    pub png: Option<Vec<u8>>,
    pub plain_text_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste(PastedContent),
    SelectAll,
    Mark(String),
    Commit(String),
}

/// A website permission question or operating-system denial notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionPrompt {
    pub request_id: u64,
    pub origin: String,
    pub requesting_origin: String,
    pub key: String,
    pub os_denied: bool,
}

/// Engine-held browsing data that can be cleared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BrowsingData {
    pub cache: bool,
    pub site_data: bool,
    pub download_history: bool,
}

#[derive(Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct ShieldsSnapshot {
    pub blocked: u64,
    pub logging: bool,
    pub log: Vec<String>,
}

impl std::fmt::Debug for ShieldsSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShieldsSnapshot")
            .field("blocked", &self.blocked)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct CustomContentBlockerList {
    pub identifier: String,
    pub name: String,
    pub url: Option<String>,
}

/// A request to open a link in another application, or a notice that it could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalUrl {
    pub request_id: u64,
    /// The link, or the error message for a notice.
    pub url: String,
    pub origin: String,
    pub application: String,
    pub unavailable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticationRequest {
    pub request_id: u64,
    pub origin: String,
    pub cross_site: bool,
}

#[derive(PartialEq, Eq)]
pub struct AuthenticationCredentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for AuthenticationCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthenticationCredentials([redacted])")
    }
}

impl Drop for AuthenticationCredentials {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.username.zeroize();
        self.password.zeroize();
    }
}

/// A page-owned dialog awaiting a response from the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageDialog {
    pub request_id: u64,
    pub kind: PageDialogKind,
    pub message: String,
    pub default_text: String,
}

/// The kind of user response the page expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageDialogKind {
    Alert,
    Confirm,
    Prompt,
    BeforeUnload,
}

/// A browser-hosted form control requested by a page.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FormPicker {
    File {
        /// Extensions without their dot, MIME types, and ranges such as `image/*`.
        accept: Vec<String>,
        multiple: bool,
    },
    Color {
        value: String,
    },
    Date {
        input_type: String,
        value: String,
        minimum: String,
        maximum: String,
    },
    Select {
        x: i32,
        y: i32,
        minimum_width: i32,
        rows: Vec<SelectRow>,
    },
    Datalist {
        x: i32,
        y: i32,
        minimum_width: i32,
        height: i32,
        rows: Vec<DatalistSuggestion>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct DatalistSuggestion {
    pub id: u32,
    pub value: String,
    pub label: String,
    pub highlighted: bool,
}

/// One row in a page's select menu.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SelectRow {
    Option {
        id: u32,
        label: String,
        disabled: bool,
        selected: bool,
    },
    Group {
        label: String,
    },
    Separator,
}

/// A target in a page's session history.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct NavigationItem {
    pub step: i32,
    pub url: String,
}

/// A favicon copied from the engine as tightly packed, straight-alpha RGBA8 pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favicon {
    /// The favicon's pixel width.
    pub width: u32,
    /// The favicon's pixel height.
    pub height: u32,
    /// `width * height * 4` RGBA8 bytes, with rows ordered top to bottom.
    pub rgba: Vec<u8>,
}

/// Mouse button bit flags, for page input.
pub mod button {
    pub const PRIMARY: i32 = 1;
    pub const SECONDARY: i32 = 2;
    pub const MIDDLE: i32 = 4;
    /// A mouse's back and forward buttons: the engine traverses history on their release unless
    /// the page cancels it.
    pub const BACKWARD: i32 = 8;
    pub const FORWARD: i32 = 16;
}

/// Modifier bit flags, for page input. `SUPER` is Command on macOS.
pub mod modifier {
    pub const ALT: i32 = 1;
    pub const CTRL: i32 = 2;
    pub const SHIFT: i32 = 4;
    pub const SUPER: i32 = 8;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    Down,
    Up,
    Move,
    Leave,
    Wheel,
    Cancel,
}

/// A pointer event at a device-pixel position in the view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseEvent {
    pub kind: MouseKind,
    pub x: i32,
    pub y: i32,
    /// The button that changed, for `Down` and `Up`.
    pub button: i32,
    /// Every button held after the event.
    pub buttons: i32,
    pub modifiers: i32,
    /// `Wheel` only: logical pixels to scroll by, positive toward the page's end.
    pub wheel: (f64, f64),
    /// `Wheel` only: touchpad-like pixel deltas rather than wheel notches.
    pub precise: bool,
    /// `Wheel` only: where a touchpad scroll is in its gesture.
    pub phase: WheelPhase,
    pub clicks: i32,
    /// Set while the pointer is locked: how far it moved since the last event, in device pixels.
    pub locked_movement: Option<(f64, f64)>,
}

/// A trackpad pinch at a device-pixel position in the view, zooming its visual viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinchEvent {
    pub x: i32,
    pub y: i32,
    pub modifiers: i32,
    /// Scale by `1 + scale_delta`; positive zooms in.
    pub scale_delta: f64,
    /// Every step of a pinch after its first.
    pub continues: bool,
}

/// One stage of a file drag from another app over a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDragStage {
    /// The files entered the page.
    Start,
    /// The drag moved over the page.
    Move,
    /// The drag left the page without a drop.
    End,
    /// The files were dropped on the page.
    Drop,
}

/// Where a touchpad scroll is in its gesture. Wheel notches have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WheelPhase {
    #[default]
    None,
    /// Fingers on the touchpad.
    Ongoing,
    /// Coasting after the fingers lifted.
    Momentum,
    /// The fingers lifted, or the momentum stopped.
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Return,
    Backspace,
    Delete,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Function(u8),
    Insert,
    PrintScreen,
    ScrollLock,
    CapsLock,
    NumLock,
    ContextMenu,
    Pause,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    SuperLeft,
    SuperRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub pressed: bool,
    pub modifiers: i32,
    pub repeat: bool,
}

/// Why a tab's page is gone: its process crashed, or was ended for using too much memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crash {
    /// The page that was showing, which a reload loads again.
    pub url: String,
    pub out_of_memory: bool,
}

/// What a page can be translated into, as the engine's translation menu offers it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct Translation {
    /// The page is in a language the user doesn't read, and the platform can translate it.
    pub offered: bool,
    pub translated: bool,
    pub items: Vec<TranslationItem>,
}

/// One choice: translate into a language, or download what translating into it needs.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct TranslationItem {
    pub language: String,
    pub label: String,
    pub checked: bool,
    pub download: bool,
    pub enabled: bool,
}
