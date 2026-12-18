// SPDX-License-Identifier: GPL-3.0-only

//! Browser command identities, shortcut resolution and keybinding overrides.
//! The application translates native input into chords and dispatches resolved actions.

use std::sync::{LazyLock, RwLock};

use elaris_core::keybindings::{Chord, KeyBindings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    NewWindow,
    NewPrivateWindow,
    NewTab,
    OpenFile,
    ReopenClosedTab,
    Close,
    /// Puts the active tab to sleep, showing another awake tab or the blank page.
    SleepTab,
    /// Puts the active pinned tab or favourite back on its pinned page, as its back arrow does.
    BackToPinnedPage,
    /// Closes the active tab for good in one press, whatever the pinned close setting says.
    ClosePinnedTab,
    /// Pins the active tab, or unpins it when it is pinned.
    TogglePin,
    /// Open the omnibox with the active page address selected.
    FocusOmnibox,
    /// Copy the active page's address, and confirm with a toast.
    CopyAddress,
    Find,
    FindNext,
    FindPrevious,
    Reload,
    ReloadBypassingCache,
    /// Open the active page's source in a new tab.
    ViewSource,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    PreviousTab,
    NextTab,
    /// The tab at this position, from zero.
    SelectTab(usize),
    SelectLastTab,
    /// Show the space before or after the one on screen.
    PreviousSpace,
    NextSpace,
    ToggleSidebar,
    OpenSettings,
    OpenHistory,
    /// Show or hide the Downloads panel.
    OpenDownloads,
    /// Show the keyboard shortcut cheatsheet.
    OpenShortcutCheatsheet,
    /// Bookmark the active page, or edit its bookmark.
    BookmarkPage,
    /// Save every web page in the window to a new bookmark folder.
    BookmarkAllTabs,
    OpenBookmarks,
    /// Open the omnibox searching only bookmarks.
    SearchBookmarks,
    /// Go back in the active tab's history.
    Back,
    /// Go forward in the active tab's history.
    Forward,
    /// Has no key of its own; the menu bar and the internal pages' menu open it.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    OpenTaskManager,
    /// Open the separate native frame diagnostics window.
    OpenPerformanceInspector,
    /// Add an empty split pane to the right, starting a split when there is none.
    AddSplitPane,
    /// Add an empty split pane in a new row below.
    AddSplitPaneBelow,
    /// Focus the next or previous pane of the split on screen.
    FocusNextPane,
    FocusPreviousPane,
    /// Swap the focused pane with the one to its right or left in the same row.
    MovePaneRight,
    MovePaneLeft,
}

/// One chord that runs a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub shortcut: Shortcut,
    pub chord: Chord,
}

/// Every chord the browser answers to by default. `[keybindings]` in `config.toml` can replace
/// any action's chords; [`resolve`] merges the two. Menus read their key equivalents from the
/// result, and the first entry for a shortcut is the one they show.
///
/// Chords kept out of this table on purpose:
/// - Native macOS keys (Cmd+Z/X/C/V/A, Cmd+Q, Cmd+H, Cmd+M, Ctrl+Cmd+F) are wired by AppKit in
///   `platform/macos/menu/construct.rs`, as every macOS app does. [`RESERVED`] keeps them free.
/// - Escape and Ctrl+Tab depend on what is open (find bar, split picker, tab switcher, drag,
///   fullscreen), so `on_key` and `tab_switcher::cycle_key` handle them in order.
const DEFAULTS: &[Binding] = &[
    bind(Shortcut::NewWindow, 'n', false),
    bind(Shortcut::NewPrivateWindow, 'n', true),
    bind(Shortcut::NewTab, 't', false),
    bind(Shortcut::ReopenClosedTab, 't', true),
    bind(Shortcut::OpenFile, 'o', false),
    bind(Shortcut::Close, 'w', false),
    Binding {
        shortcut: Shortcut::SleepTab,
        chord: Chord::new('s', false, true),
    },
    bind(Shortcut::BackToPinnedPage, 'h', true),
    bind(Shortcut::ClosePinnedTab, 'w', true),
    bind(Shortcut::TogglePin, 'p', true),
    bind(Shortcut::FocusOmnibox, 'l', false),
    bind(Shortcut::CopyAddress, 'c', true),
    bind(Shortcut::Find, 'f', false),
    bind(Shortcut::FindNext, 'g', false),
    bind(Shortcut::FindPrevious, 'g', true),
    bind(Shortcut::Reload, 'r', false),
    bind(Shortcut::ReloadBypassingCache, 'r', true),
    Binding {
        shortcut: Shortcut::ViewSource,
        chord: Chord::new('u', false, true),
    },
    bind(Shortcut::Back, '[', false),
    bind(Shortcut::Forward, ']', false),
    bind(Shortcut::ZoomIn, '=', false),
    bind(Shortcut::ZoomIn, '=', true),
    bind(Shortcut::ZoomOut, '-', false),
    bind(Shortcut::ResetZoom, '0', false),
    bind(Shortcut::PreviousTab, '[', true),
    bind(Shortcut::NextTab, ']', true),
    bind(Shortcut::SelectLastTab, '9', false),
    Binding {
        shortcut: Shortcut::PreviousSpace,
        chord: Chord::new(',', false, true),
    },
    Binding {
        shortcut: Shortcut::NextSpace,
        chord: Chord::new('.', false, true),
    },
    bind(Shortcut::ToggleSidebar, 's', false),
    bind(Shortcut::OpenHistory, HISTORY_KEY, false),
    bind(Shortcut::OpenDownloads, 'j', DOWNLOADS_SHIFT),
    Binding {
        shortcut: Shortcut::OpenShortcutCheatsheet,
        chord: Chord::new('/', true, false),
    },
    bind(Shortcut::OpenSettings, ',', false),
    bind(Shortcut::OpenPerformanceInspector, 'i', true),
    bind(Shortcut::BookmarkPage, 'd', false),
    bind(Shortcut::BookmarkAllTabs, 'd', true),
    Binding {
        shortcut: Shortcut::OpenBookmarks,
        chord: Chord::new('b', false, true),
    },
    bind(Shortcut::SearchBookmarks, 'o', true),
    bind(Shortcut::AddSplitPane, '\\', false),
    bind(Shortcut::AddSplitPaneBelow, '\\', true),
    Binding {
        shortcut: Shortcut::FocusNextPane,
        chord: Chord::new(']', false, true),
    },
    Binding {
        shortcut: Shortcut::FocusPreviousPane,
        chord: Chord::new('[', false, true),
    },
    Binding {
        shortcut: Shortcut::MovePaneRight,
        chord: Chord::new(']', true, true),
    },
    Binding {
        shortcut: Shortcut::MovePaneLeft,
        chord: Chord::new('[', true, true),
    },
];

/// Command-Y on macOS, and Control-H elsewhere.
const HISTORY_KEY: char = if cfg!(target_os = "macos") { 'y' } else { 'h' };

/// Command-Shift-J on macOS, and Control-J elsewhere.
const DOWNLOADS_SHIFT: bool = cfg!(target_os = "macos");

const fn bind(shortcut: Shortcut, key: char, shift: bool) -> Binding {
    Binding {
        shortcut,
        chord: Chord::new(key, shift, false),
    }
}

/// Chords the system's edit and application keys own, which a page and the menu bar rely on.
const RESERVED: &[(Chord, &str)] = &[
    (Chord::new('z', false, false), "Undo"),
    (Chord::new('z', true, false), "Redo"),
    (Chord::new('x', false, false), "Cut"),
    (Chord::new('c', false, false), "Copy"),
    (Chord::new('v', false, false), "Paste"),
    (Chord::new('a', false, false), "Select All"),
    (Chord::new('q', false, false), "Quit"),
    #[cfg(target_os = "macos")]
    (Chord::new('h', false, false), "Hide Elaris"),
    #[cfg(target_os = "macos")]
    (Chord::new('h', false, true), "Hide Others"),
    #[cfg(target_os = "macos")]
    (Chord::new('m', false, false), "Minimize"),
];

/// How Settings lists the actions: each group's title and its actions with their titles. An
/// action missing here still shows, under "Other", titled from its name.
const GROUPS: &[(&str, &[(Shortcut, &str)])] = &[
    (
        "Windows and tabs",
        &[
            (Shortcut::NewWindow, "New window"),
            (Shortcut::NewPrivateWindow, "New private window"),
            (Shortcut::NewTab, "New tab"),
            (Shortcut::ReopenClosedTab, "Reopen closed tab"),
            (Shortcut::Close, "Close tab"),
            (Shortcut::SleepTab, "Hibernate tab"),
            (Shortcut::BackToPinnedPage, "Back to pinned page"),
            (Shortcut::ClosePinnedTab, "Close pinned tab for good"),
            (Shortcut::TogglePin, "Pin or unpin tab"),
            (Shortcut::PreviousTab, "Previous tab"),
            (Shortcut::NextTab, "Next tab"),
            (Shortcut::SelectLastTab, "Last tab"),
            (Shortcut::PreviousSpace, "Previous space"),
            (Shortcut::NextSpace, "Next space"),
            (Shortcut::ToggleSidebar, "Show or hide the sidebar"),
        ],
    ),
    (
        "Navigation",
        &[
            (Shortcut::FocusOmnibox, "Address bar"),
            (Shortcut::CopyAddress, "Copy address"),
            (Shortcut::Back, "Back"),
            (Shortcut::Forward, "Forward"),
            (Shortcut::Reload, "Reload"),
            (Shortcut::ReloadBypassingCache, "Reload without cache"),
            (Shortcut::OpenFile, "Open file"),
        ],
    ),
    (
        "Page",
        &[
            (Shortcut::Find, "Find in page"),
            (Shortcut::FindNext, "Find next"),
            (Shortcut::FindPrevious, "Find previous"),
            (Shortcut::ZoomIn, "Zoom in"),
            (Shortcut::ZoomOut, "Zoom out"),
            (Shortcut::ResetZoom, "Reset zoom"),
            (Shortcut::ViewSource, "View page source"),
        ],
    ),
    (
        "Split view",
        &[
            (Shortcut::AddSplitPane, "Add pane"),
            (Shortcut::AddSplitPaneBelow, "Add pane below"),
            (Shortcut::FocusNextPane, "Focus next pane"),
            (Shortcut::FocusPreviousPane, "Focus previous pane"),
            (Shortcut::MovePaneRight, "Move pane right"),
            (Shortcut::MovePaneLeft, "Move pane left"),
        ],
    ),
    (
        "Bookmarks and history",
        &[
            (Shortcut::BookmarkPage, "Bookmark this page"),
            (Shortcut::BookmarkAllTabs, "Bookmark all tabs"),
            (Shortcut::OpenBookmarks, "Manage bookmarks"),
            (Shortcut::SearchBookmarks, "Search bookmarks"),
            (Shortcut::OpenHistory, "Show history"),
            (Shortcut::OpenDownloads, "Show downloads"),
        ],
    ),
    (
        "Browser",
        &[
            (Shortcut::OpenSettings, "Settings"),
            (Shortcut::OpenTaskManager, "Task manager"),
            (Shortcut::OpenShortcutCheatsheet, "Keyboard shortcuts"),
        ],
    ),
    (
        "Developer",
        &[(Shortcut::OpenPerformanceInspector, "Performance inspector")],
    ),
];

/// Each action `[keybindings]` can rebind, by its name there. Picking a tab by its number is
/// built in and is not listed.
const NAMES: &[(Shortcut, &str)] = &[
    (Shortcut::NewWindow, "new_window"),
    (Shortcut::NewPrivateWindow, "new_private_window"),
    (Shortcut::NewTab, "new_tab"),
    (Shortcut::OpenFile, "open_file"),
    (Shortcut::ReopenClosedTab, "reopen_closed_tab"),
    (Shortcut::Close, "close_tab"),
    (Shortcut::SleepTab, "hibernate_tab"),
    (Shortcut::BackToPinnedPage, "back_to_pinned_page"),
    (Shortcut::ClosePinnedTab, "close_pinned_tab"),
    (Shortcut::TogglePin, "toggle_pin"),
    (Shortcut::FocusOmnibox, "focus_address_bar"),
    (Shortcut::CopyAddress, "copy_address"),
    (Shortcut::Find, "find"),
    (Shortcut::FindNext, "find_next"),
    (Shortcut::FindPrevious, "find_previous"),
    (Shortcut::Reload, "reload"),
    (Shortcut::ReloadBypassingCache, "reload_bypassing_cache"),
    (Shortcut::ViewSource, "view_source"),
    (Shortcut::ZoomIn, "zoom_in"),
    (Shortcut::ZoomOut, "zoom_out"),
    (Shortcut::ResetZoom, "reset_zoom"),
    (Shortcut::PreviousTab, "previous_tab"),
    (Shortcut::NextTab, "next_tab"),
    (Shortcut::SelectLastTab, "select_last_tab"),
    (Shortcut::PreviousSpace, "previous_space"),
    (Shortcut::NextSpace, "next_space"),
    (Shortcut::ToggleSidebar, "toggle_sidebar"),
    (Shortcut::OpenSettings, "open_settings"),
    (Shortcut::OpenHistory, "open_history"),
    (Shortcut::OpenDownloads, "open_downloads"),
    (Shortcut::BookmarkPage, "bookmark_page"),
    (Shortcut::BookmarkAllTabs, "bookmark_all_tabs"),
    (Shortcut::OpenBookmarks, "open_bookmarks"),
    (Shortcut::SearchBookmarks, "search_bookmarks"),
    (Shortcut::Back, "back"),
    (Shortcut::Forward, "forward"),
    (Shortcut::OpenTaskManager, "open_task_manager"),
    (
        Shortcut::OpenPerformanceInspector,
        "open_performance_inspector",
    ),
    (Shortcut::OpenShortcutCheatsheet, "open_shortcut_cheatsheet"),
    (Shortcut::AddSplitPane, "add_split_pane"),
    (Shortcut::AddSplitPaneBelow, "add_split_pane_below"),
    (Shortcut::FocusNextPane, "focus_next_pane"),
    (Shortcut::FocusPreviousPane, "focus_previous_pane"),
    (Shortcut::MovePaneRight, "move_pane_right"),
    (Shortcut::MovePaneLeft, "move_pane_left"),
];

/// The keymap in use, shared by every window like the menu bar. `None` until the configuration
/// is first applied, which means [`DEFAULTS`].
static KEYMAP: RwLock<Option<Vec<Binding>>> = RwLock::new(None);

fn with_keymap<R>(read: impl FnOnce(&[Binding]) -> R) -> R {
    let keymap = KEYMAP.read().expect("keymap lock poisoned");
    read(keymap.as_deref().unwrap_or(DEFAULTS))
}

/// A `[keybindings]` entry the keymap could not use, and the action it belongs to when the name
/// is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub shortcut: Option<Shortcut>,
    pub message: String,
}

/// Merges `[keybindings]` into the defaults. An overridden action keeps only the chords it is
/// given, and a chord it claims is taken from whichever action had it by default. Returns the
/// keymap and each override that could not be used.
fn resolve(overrides: &KeyBindings) -> (Vec<Binding>, Vec<Conflict>) {
    let mut keymap: Vec<Binding> = Vec::new();
    let mut overridden = Vec::new();
    let mut issues = Vec::new();
    for (name, chords) in overrides {
        let Some(&(shortcut, _)) = NAMES.iter().find(|(_, known)| known == name) else {
            issues.push(Conflict {
                shortcut: None,
                message: format!("Unknown action [keybindings].{name}"),
            });
            continue;
        };
        overridden.push(shortcut);
        for &chord in chords {
            let label = chord_label(chord);
            let problem = if let Some(owner) = reserved_by(chord) {
                Some(format!("{label} is reserved for {owner}"))
            } else {
                keymap
                    .iter()
                    .find(|binding| binding.chord == chord)
                    .map(|taken| {
                        let other = title(taken.shortcut).to_lowercase();
                        format!("{label} is also set for {other}")
                    })
            };
            if let Some(problem) = problem {
                issues.push(Conflict {
                    shortcut: Some(shortcut),
                    message: format!("[keybindings].{name}: {problem}"),
                });
            } else {
                keymap.push(Binding { shortcut, chord });
            }
        }
    }
    let claimed: Vec<Chord> = keymap.iter().map(|binding| binding.chord).collect();
    keymap.extend(DEFAULTS.iter().copied().filter(|binding| {
        !overridden.contains(&binding.shortcut) && !claimed.contains(&binding.chord)
    }));
    (keymap, issues)
}

/// Installs the process-wide keymap. Callers refresh platform menus after the lock is released.
pub fn install(overrides: &KeyBindings) -> Vec<String> {
    let (keymap, issues) = resolve(overrides);
    *KEYMAP.write().expect("keymap lock poisoned") = Some(keymap);
    issues.into_iter().map(|issue| issue.message).collect()
}
impl Shortcut {
    /// The chord that runs this shortcut, if it has one.
    pub fn binding(self) -> Option<Binding> {
        with_keymap(|keymap| {
            keymap
                .iter()
                .copied()
                .find(|binding| binding.shortcut == self)
        })
    }

    /// The action's name in `[keybindings]`.
    pub fn name(self) -> Option<&'static str> {
        NAMES
            .iter()
            .find(|(shortcut, _)| *shortcut == self)
            .map(|(_, name)| *name)
    }

    /// The chord as a menu shows it: "⇧⌘D" on macOS, "Ctrl+Shift+D" elsewhere.
    pub fn hint(self) -> Option<String> {
        self.binding().map(|binding| chord_label(binding.chord))
    }

    /// The current binding as keycap labels.
    pub fn keycaps(self) -> Option<Vec<String>> {
        self.binding().map(|binding| chord_keycaps(binding.chord))
    }
}

/// A chord as menus show it: "⌥⇧⌘D" on macOS, "Ctrl+Shift+Alt+D" elsewhere.
pub fn chord_label(chord: Chord) -> String {
    let separator = if cfg!(target_os = "macos") { "" } else { "+" };
    chord_keycaps(chord).join(separator)
}

/// A chord as one label per key, modifiers first, for drawing each as a keycap. The platform
/// picks the names: glyphs on macOS, words elsewhere.
pub fn chord_keycaps(chord: Chord) -> Vec<String> {
    let key = chord.key.to_ascii_uppercase().to_string();
    let mut caps = Vec::with_capacity(4);
    if cfg!(target_os = "macos") {
        caps.extend(chord.option.then(|| "⌥".to_owned()));
        caps.extend(chord.shift.then(|| "⇧".to_owned()));
        caps.push("⌘".to_owned());
    } else {
        caps.push("Ctrl".to_owned());
        caps.extend(chord.shift.then(|| "Shift".to_owned()));
        caps.extend(chord.option.then(|| "Alt".to_owned()));
    }
    caps.push(key);
    caps
}

/// The overrides in `[keybindings]` the keymap could not use.
pub fn conflicts(overrides: &KeyBindings) -> Vec<Conflict> {
    resolve(overrides).1
}

/// What a reserved chord does, if `chord` is one.
pub fn reserved_by(chord: Chord) -> Option<&'static str> {
    RESERVED
        .iter()
        .find(|(reserved, _)| *reserved == chord)
        .map(|(_, owner)| *owner)
}

/// The action `chord` runs now, if any.
pub fn owner(chord: Chord) -> Option<Shortcut> {
    with_keymap(|keymap| binding_owner(keymap, chord))
}

fn binding_owner(keymap: &[Binding], chord: Chord) -> Option<Shortcut> {
    keymap
        .iter()
        .find(|binding| binding.chord == chord)
        .map(|binding| binding.shortcut)
}

/// The action's title in Settings.
pub fn title(shortcut: Shortcut) -> String {
    settings_list()
        .iter()
        .find(|(_, listed, _)| *listed == shortcut)
        .map_or_else(String::new, |(_, _, title)| title.clone())
}

/// Every rebindable action in Settings order, as (group title, action, action title).
pub fn settings_list() -> &'static [(&'static str, Shortcut, String)] {
    // Only the names and order are fixed. Bindings are resolved at the point of use.
    static LIST: LazyLock<Vec<(&str, Shortcut, String)>> = LazyLock::new(|| {
        let mut listed: Vec<_> = GROUPS
            .iter()
            .flat_map(|(group, actions)| {
                actions
                    .iter()
                    .map(move |(shortcut, title)| (*group, *shortcut, (*title).to_owned()))
            })
            .collect();
        for &(shortcut, name) in NAMES {
            if !listed.iter().any(|(_, listed, _)| *listed == shortcut) {
                let mut title = name.replace('_', " ");
                title[..1].make_ascii_uppercase();
                listed.push(("Other", shortcut, title));
            }
        }
        listed
    });
    &LIST
}

/// Resolve a chord, including the positional tab shortcuts outside the editable list.
pub fn shortcut(pressed: Chord) -> Option<Shortcut> {
    with_keymap(|keymap| shortcut_in(keymap, pressed))
}

fn shortcut_in(keymap: &[Binding], pressed: Chord) -> Option<Shortcut> {
    if let Some(action) = binding_owner(keymap, pressed) {
        return Some(action);
    }
    // Command-1 to Command-8 pick a tab by its position, so they are not listed one by one.
    match pressed.key {
        key @ '1'..='8' if !pressed.shift && !pressed.option => {
            Some(Shortcut::SelectTab(key as usize - '1' as usize))
        }
        _ => None,
    }
}

/// The unshifted key a typed character came from, so `{` and `+` match `[` and `=`, and Option-B
/// (typed as `∫` on a US Mac layout) matches `b`, as Option-[ and Option-] (`“` and `‘`, with
/// Shift `”` and `’`) match `[` and `]`.
pub fn typed_chord(typed: char, shift: bool, option: bool) -> Chord {
    let key = match typed.to_ascii_lowercase() {
        '{' => '[',
        '}' => ']',
        '+' => '=',
        '?' => '/',
        '∫' => 'b',
        '|' => '\\',
        '“' | '”' => '[',
        '‘' | '’' => ']',
        key => key,
    };
    Chord::new(key, shift, option)
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn keycaps_list_modifiers_first_then_the_key() {
        let chord = Chord {
            key: 't',
            shift: true,
            option: true,
        };
        let expected: &[&str] = if cfg!(target_os = "macos") {
            &["⌥", "⇧", "⌘", "T"]
        } else {
            &["Ctrl", "Shift", "Alt", "T"]
        };
        assert_eq!(chord_keycaps(chord), expected);
        let plain = Chord {
            key: 'w',
            shift: false,
            option: false,
        };
        assert_eq!(chord_keycaps(plain).len(), 2);
    }

    fn press(key: char, shift: bool) -> Option<Shortcut> {
        shortcut(typed_chord(key, shift, false))
    }

    fn press_alt(key: char, shift: bool) -> Option<Shortcut> {
        shortcut(typed_chord(key, shift, true))
    }

    #[test]
    fn knows_the_browser_shortcuts() {
        assert_eq!(press('n', false), Some(Shortcut::NewWindow));
        assert_eq!(press('n', true), Some(Shortcut::NewPrivateWindow));
        assert_eq!(press('t', false), Some(Shortcut::NewTab));
        assert_eq!(press('t', true), Some(Shortcut::ReopenClosedTab));
        assert_eq!(press('T', true), Some(Shortcut::ReopenClosedTab));
        assert_eq!(press('w', false), Some(Shortcut::Close));
        assert_eq!(press('W', true), Some(Shortcut::ClosePinnedTab));
        assert_eq!(press('H', true), Some(Shortcut::BackToPinnedPage));
        assert_eq!(press('P', true), Some(Shortcut::TogglePin));
        assert_eq!(press('l', false), Some(Shortcut::FocusOmnibox));
        assert_eq!(press('c', true), Some(Shortcut::CopyAddress));
        assert_eq!(press('r', false), Some(Shortcut::Reload));
        assert_eq!(press('R', true), Some(Shortcut::ReloadBypassingCache));
        assert_eq!(press('=', false), Some(Shortcut::ZoomIn));
        assert_eq!(press('-', false), Some(Shortcut::ZoomOut));
        assert_eq!(press('0', false), Some(Shortcut::ResetZoom));
        assert_eq!(press('f', false), Some(Shortcut::Find));
        assert_eq!(press('g', false), Some(Shortcut::FindNext));
        assert_eq!(press('G', true), Some(Shortcut::FindPrevious));
        assert_eq!(press('s', false), Some(Shortcut::ToggleSidebar));
        assert_eq!(press(',', false), Some(Shortcut::OpenSettings));
        assert_eq!(press('{', true), Some(Shortcut::PreviousTab));
        assert_eq!(press(']', true), Some(Shortcut::NextTab));
        assert_eq!(press('1', false), Some(Shortcut::SelectTab(0)));
        assert_eq!(press('8', false), Some(Shortcut::SelectTab(7)));
        assert_eq!(press('9', false), Some(Shortcut::SelectLastTab));
        assert_eq!(press('d', false), Some(Shortcut::BookmarkPage));
        assert_eq!(press('D', true), Some(Shortcut::BookmarkAllTabs));
        assert_eq!(press_alt('s', false), Some(Shortcut::SleepTab));
        assert_eq!(press_alt('S', true), None);
        assert_eq!(press('O', true), Some(Shortcut::SearchBookmarks));
        assert_eq!(press('?', true), Some(Shortcut::OpenShortcutCheatsheet));
        assert_eq!(press_alt('b', false), Some(Shortcut::OpenBookmarks));
    }

    #[test]
    fn every_binding_answers_to_its_own_chord() {
        // A chord shadowed by an earlier entry, or listed twice, fails here.
        for binding in DEFAULTS {
            assert_eq!(
                shortcut(binding.chord),
                Some(binding.shortcut),
                "{binding:?}"
            );
            assert!(
                binding.shortcut.name().is_some(),
                "{binding:?} has no [keybindings] name"
            );
        }
    }

    fn overrides(entries: &[(&str, &[&str])]) -> KeyBindings {
        entries
            .iter()
            .map(|(name, chords)| {
                let chords = chords
                    .iter()
                    .map(|text| Chord::parse(text).unwrap())
                    .collect();
                ((*name).to_owned(), chords)
            })
            .collect()
    }

    #[test]
    fn overrides_replace_an_actions_keys_and_take_their_chords() {
        let (keymap, issues) = resolve(&overrides(&[
            ("new_tab", &["mod+y"]),
            ("toggle_sidebar", &["mod+shift+t", "mod+alt+s"]),
            ("copy_address", &[]),
        ]));
        assert!(issues.is_empty(), "{issues:?}");
        let run = |text| shortcut_in(&keymap, Chord::parse(text).unwrap());
        assert_eq!(run("mod+y"), Some(Shortcut::NewTab));
        assert_eq!(run("mod+t"), None);
        assert_eq!(run("mod+shift+t"), Some(Shortcut::ToggleSidebar));
        assert_eq!(run("mod+alt+s"), Some(Shortcut::ToggleSidebar));
        assert_eq!(run("mod+s"), None);
        assert_eq!(run("mod+shift+c"), None);
        assert_eq!(run("mod+w"), Some(Shortcut::Close));
        // The first chord an override lists is the one menus show.
        let sidebar = keymap
            .iter()
            .find(|b| b.shortcut == Shortcut::ToggleSidebar);
        assert_eq!(sidebar.unwrap().chord, Chord::parse("mod+shift+t").unwrap());
    }

    #[test]
    fn unusable_overrides_are_reported_and_skipped() {
        let (keymap, issues) = resolve(&overrides(&[
            ("open_task_manager", &["mod+k"]),
            ("reload", &["mod+k"]),
            ("find", &["mod+c"]),
            ("teleport", &["mod+j"]),
        ]));
        assert_eq!(issues.len(), 3, "{issues:?}");
        let has = |text: &str, shortcut: Option<Shortcut>| {
            issues
                .iter()
                .any(|issue| issue.message.contains(text) && issue.shortcut == shortcut)
        };
        assert!(has("reserved for Copy", Some(Shortcut::Find)));
        assert!(has("[keybindings].teleport", None));
        // `find` sorts before `open_task_manager` and `reload`, and `open_task_manager` claims
        // mod+k before `reload` does.
        assert!(has("also set for task manager", Some(Shortcut::Reload)));
        let run = |text| shortcut_in(&keymap, Chord::parse(text).unwrap());
        assert_eq!(run("mod+k"), Some(Shortcut::OpenTaskManager));
        assert_eq!(run("mod+r"), None);
        assert_eq!(run("mod+f"), None);
    }

    #[test]
    fn every_named_action_is_distinct() {
        for (index, (shortcut, name)) in NAMES.iter().enumerate() {
            assert!(
                NAMES[index + 1..]
                    .iter()
                    .all(|(other, other_name)| other != shortcut && other_name != name),
                "{name}"
            );
        }
    }

    #[test]
    fn menus_show_the_registry_chord() {
        let back = Shortcut::Back.binding().unwrap();
        assert_eq!(back.chord, Chord::new('[', false, false));
        assert!(Shortcut::OpenBookmarks.binding().unwrap().chord.option);
        assert_eq!(Shortcut::OpenTaskManager.binding(), None);
    }

    #[test]
    fn leaves_other_keys_alone() {
        assert_eq!(press('q', true), None);
        assert_eq!(press('[', false), Some(Shortcut::Back));
        assert_eq!(press(']', false), Some(Shortcut::Forward));
        assert_eq!(press('0', true), None);
        assert_eq!(press('q', false), None);
        assert_eq!(press('c', false), None);
        assert_eq!(press('x', true), None);
    }
}
