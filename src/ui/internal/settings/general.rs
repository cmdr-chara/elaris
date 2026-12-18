// SPDX-License-Identifier: GPL-3.0-only

//! General: startup, quitting, the default browser and downloads.

use std::path::{Path, PathBuf};

use elaris_ui::tok::type_;
use elaris_ui::{El, text};
use elaris_ui_kit::{Button, ButtonVariant};

use crate::app::AppState;
use crate::ui::components::menu::Dropdown;
use crate::ui::components::widgets::actions;
use crate::ui::internal::PageContext;
use elaris_core::settings::{DownloadDirectory, StartupMode};

use super::entry::Entry;
use super::row::{described, preference, setting, with_detail};
use super::section;

const STARTUP: Entry = Entry::new(
    "startup",
    "When Elaris opens",
    "Start with a blank window or restore your tabs.",
)
.keywords(&["launch", "restore", "session", "blank window"]);
const QUIT: Entry = Entry::new(
    "confirm-quit",
    "Quit confirmation",
    "Ask before closing Elaris and its open tabs.",
)
.keywords(&["exit", "close", "warn"]);
const DEFAULT_BROWSER: Entry = Entry::new(
    "default-browser",
    "Default web browser",
    "Open web links from other apps in Elaris.",
)
.keywords(&["links", "make default"]);
const DOWNLOADS: Entry = Entry::new(
    "download-location",
    "Download location",
    "The folder downloaded files are saved to.",
)
.keywords(&["folder", "directory", "save"]);

const HIDE_IDLE_DOWNLOADS: Entry = Entry::new(
    "hide-idle-downloads",
    "Hide the Downloads button when idle",
    "Show it only when the list includes a download from this session.",
)
.keywords(&["toolbar", "sidebar", "history", "hide", "downloads"]);
pub(super) const ENTRIES: &[&Entry] = &[
    &STARTUP,
    &QUIT,
    &DEFAULT_BROWSER,
    &DOWNLOADS,
    &HIDE_IDLE_DOWNLOADS,
    &super::profiles::PROFILES,
];

pub(super) fn sections(cx: &mut PageContext) -> Vec<El> {
    let browser = section(
        "Browser",
        cx.theme,
        [
            startup(cx),
            preference(
                cx,
                &QUIT,
                |s| s.settings.confirm_quit,
                AppState::set_confirm_quit,
            ),
            default_browser(cx),
        ],
    );
    let mut sections = vec![browser, downloads(cx)];
    sections.push(super::profiles::profiles(cx));
    sections
}

fn startup(cx: &mut PageContext) -> El {
    const OPTIONS: [StartupMode; 2] = [StartupMode::RestoreSession, StartupMode::BlankWindow];
    let select = Dropdown::new("settings-startup", "Startup behavior")
        .options(OPTIONS.map(|option| (option, option.label())))
        .current(cx.state.settings.startup)
        .on_choose(AppState::set_startup)
        .build(cx.state, cx.theme, cx.overlays);
    setting(cx, &STARTUP, select)
}

fn default_browser(cx: &PageContext) -> El {
    let description = match (&cx.state.default_browser_error, cx.state.default_browser) {
        (Some(error), _) => error.as_str(),
        (None, Some(true)) => "Elaris opens web links from other apps.",
        (None, _) => DEFAULT_BROWSER.description,
    };
    let control = if cx.state.default_browser == Some(true) {
        text("Current default")
            .font(type_::LABEL)
            .color(cx.theme.text_muted)
    } else {
        Button::new("Make Default")
            .variant(ButtonVariant::Neutral)
            .on_press(|state: &mut AppState| state.make_default_browser())
            .build(&cx.kit)
    };
    described(cx, &DEFAULT_BROWSER, description, control)
}

fn downloads(cx: &mut PageContext) -> El {
    let directory = cx.state.download_directory();
    let full_path = directory.display().to_string();
    let path = text(display_path(&directory))
        .font(type_::BODY)
        .color(cx.theme.text_muted)
        .truncate()
        .help_when_truncated(full_path);
    let change = Button::new("Change…")
        .variant(ButtonVariant::Neutral)
        .on_press_tx(AppState::choose_download_directory)
        .build(&cx.kit);
    let restore = Button::new("Restore Default")
        .variant(ButtonVariant::GhostMuted)
        .on_press(|state: &mut AppState| state.set_download_directory(DownloadDirectory::Default))
        .build(&cx.kit);
    section(
        "Downloads",
        cx.theme,
        [
            with_detail(cx, &DOWNLOADS, path, actions([change, restore])),
            preference(
                cx,
                &HIDE_IDLE_DOWNLOADS,
                |s| s.settings.hide_idle_downloads_button,
                AppState::set_hide_idle_downloads_button,
            ),
        ],
    )
}

/// Shortens paths under the home directory to `~/…`.
fn display_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && let Ok(relative) = path.strip_prefix(home)
    {
        if relative.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", relative.display())
        }
    } else {
        path.display().to_string()
    }
}
