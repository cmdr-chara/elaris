// SPDX-License-Identifier: GPL-3.0-only

//! Advanced: platform options and the configuration file.

use elaris_ui::tok::type_;
use elaris_ui::{El, col, text};
use elaris_ui_kit::{Button, ButtonVariant, Dialog};

use crate::app::AppState;
#[cfg(elaris_ui = "linux")]
use crate::ui::components::menu::Dropdown;
use crate::ui::components::widgets::{actions, row_title};
use crate::ui::internal::PageContext;
use crate::ui::theme;

use super::entry::Entry;
#[cfg(elaris_ui = "linux")]
use super::row::described;
#[cfg(any(
    elaris_ui = "macos",
    all(elaris_ui = "linux", not(target_os = "windows"))
))]
use super::row::preference;
use super::row::setting;
use super::section;

#[cfg(elaris_ui = "macos")]
const DOCK_TAG: Entry = Entry::new(
    "dock-tag",
    "Show build tag",
    "Show the DEV or ALPHA label on the Elaris icon in the Dock.",
)
.keywords(&["dock", "icon", "badge", "dev", "alpha"]);
#[cfg(all(elaris_ui = "linux", not(target_os = "windows")))]
const RUNE_COMPOSITOR: Entry = Entry::new(
    "draw-pages-in-rune",
    "Draw pages in Rune",
    "Use Rune's GPU drawing path instead of a separate Wayland page layer. Applies immediately.",
)
.keywords(&["wayland", "gpu", "compositor", "rendering"]);
#[cfg(elaris_ui = "linux")]
const WINDOW_FRAME: Entry = Entry::new(
    "window-frame",
    "Window frame",
    "Who draws the window's title bar and borders. Changes apply after a restart.",
)
.keywords(&["decorations", "titlebar", "tiling", "csd", "ssd"]);
const CONFIG_FILE: Entry = Entry::new(
    "config-file",
    "Configuration file",
    "Edit config.toml directly, then reload your changes here.",
)
.keywords(&["toml", "edit", "reload", "settings file"]);
const CONFIG_FOLDER: Entry = Entry::new(
    "config-folder",
    "Configuration folder",
    "Show the folder that holds config.toml and your other Elaris files.",
)
.keywords(&["reveal", "finder", "directory", "show in folder"]);
const RESET: Entry = Entry::new(
    "reset-settings",
    "Reset all settings",
    "Put every setting back to its default. Site permissions, search engines and custom filters are kept.",
)
.keywords(&["defaults", "restore", "factory"]);

pub(super) const ENTRIES: &[&Entry] = &[
    #[cfg(elaris_ui = "macos")]
    &DOCK_TAG,
    #[cfg(all(elaris_ui = "linux", not(target_os = "windows")))]
    &RUNE_COMPOSITOR,
    #[cfg(elaris_ui = "linux")]
    &WINDOW_FRAME,
    &CONFIG_FILE,
    &CONFIG_FOLDER,
    &RESET,
];

pub(super) fn sections(cx: &mut PageContext) -> Vec<El> {
    let mut sections = vec![configuration(cx), reset(cx)];
    // Platform sections lead the page; the configuration file follows.
    #[cfg(elaris_ui = "linux")]
    sections.insert(0, window_frame(cx));
    #[cfg(elaris_ui = "macos")]
    sections.insert(0, dock_icon(cx));
    sections
}

#[cfg(elaris_ui = "macos")]
fn dock_icon(cx: &mut PageContext) -> El {
    section(
        "Dock icon",
        cx.theme,
        [preference(
            cx,
            &DOCK_TAG,
            |s| s.settings.show_dock_tag,
            AppState::set_show_dock_tag,
        )],
    )
}

#[cfg(elaris_ui = "linux")]
fn window_frame(cx: &mut PageContext) -> El {
    use crate::app::LinuxDecorations;
    use elaris_core::settings::WindowDecorations;

    let select = Dropdown::new("settings-window-frame", "Window frame")
        .options(WindowDecorations::ALL.map(|mode| (mode, mode.label())))
        .current(cx.state.settings.window_decorations)
        .on_choose(AppState::set_window_decorations)
        .build(cx.state, cx.theme, cx.overlays);
    let description = match LinuxDecorations::override_setting() {
        Some(mode) => format!(
            "ELARIS_LINUX_DECORATIONS is set, so Elaris uses the {} frame.",
            mode.label().to_lowercase()
        ),
        None if cfg!(target_os = "windows") => {
            "Automatic uses the Elaris frame. Choose System for \
            the Windows title bar. Changes apply after a restart."
                .to_owned()
        }
        None => "Automatic uses the system frame on tiling window managers, where Elaris \
                 disables hover reveal and hides its window controls. Navigation stays available. \
                 Changes apply after a restart."
            .to_owned(),
    };
    if cx.state.restart_notice {
        restart_notice(cx);
    }
    section(
        "Window",
        cx.theme,
        [
            #[cfg(not(target_os = "windows"))]
            preference(
                cx,
                &RUNE_COMPOSITOR,
                |s| s.settings.rune_compositor,
                AppState::set_rune_compositor,
            ),
            described(cx, &WINDOW_FRAME, &description, select),
        ],
    )
}

/// Tells the user the new frame needs a restart. Open windows keep the frame they opened with.
#[cfg(elaris_ui = "linux")]
fn restart_notice(cx: &mut PageContext) {
    use elaris_ui::tok::space;
    use elaris_ui_kit::Dialog;

    let kit = cx.theme.kit(cx.theme.overlay_panel);
    let dismiss = |state: &mut AppState| state.restart_notice = false;
    let ok = Button::new("OK")
        .variant(ButtonVariant::Neutral)
        .on_press(dismiss)
        .build(&kit)
        .key("restart-notice-ok")
        .autofocus();
    Dialog::new("restart-notice", "Restart to apply")
        .open(true)
        .fit()
        .width(theme::PAGE_DIALOG_WIDTH)
        .on_close(dismiss)
        .child(
            col()
                .w_full()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_SECTION_GAP)
                .child(
                    text("Elaris will use the new window frame the next time it opens.")
                        .font(type_::BODY)
                        .color(cx.theme.text_muted)
                        .wrap(),
                )
                .child(
                    elaris_ui::row()
                        .w_full()
                        .gap(space::S2)
                        .justify_end()
                        .child(ok),
                ),
        )
        .build(&kit, cx.overlays);
}

fn configuration(cx: &mut PageContext) -> El {
    let open = Button::new("Open File")
        .variant(ButtonVariant::Neutral)
        .on_press(|state: &mut AppState| state.open_config_file())
        .build(&cx.kit);
    let reload = Button::new("Reload")
        .variant(ButtonVariant::GhostMuted)
        .on_press(|state: &mut AppState| state.reload_configuration())
        .build(&cx.kit);
    let reveal = Button::new("Reveal")
        .variant(ButtonVariant::Neutral)
        .on_press(|state: &mut AppState| state.open_config_folder())
        .build(&cx.kit);
    let mut rows = vec![
        setting(cx, &CONFIG_FILE, actions([open, reload])),
        setting(cx, &CONFIG_FOLDER, reveal),
    ];
    if let Some(issue) = &cx.state.configuration_issue {
        rows.push(
            col()
                .key("configuration-issue")
                .w_full()
                .gap(theme::PAGE_ROW_COPY_GAP)
                .role("alert")
                .child(row_title("Configuration needs attention", cx.theme))
                .child(
                    text(issue.clone())
                        .font(type_::BODY)
                        .color(cx.theme.text_muted)
                        .wrap_anywhere(),
                ),
        );
    }
    section("Configuration", cx.theme, rows)
}

/// Putting every setting back is destructive, so it asks first.
fn reset(cx: &mut PageContext) -> El {
    if cx.state.settings_reset_confirm {
        reset_dialog(cx);
    }
    let control = Button::new("Reset\u{2026}")
        .variant(ButtonVariant::Danger)
        .on_press(|state: &mut AppState| state.settings_reset_confirm = true)
        .build(&cx.kit);
    section("Reset", cx.theme, [setting(cx, &RESET, control)])
}

fn reset_dialog(cx: &mut PageContext) {
    let kit = cx.theme.kit(cx.theme.overlay_panel);
    let cancel = |state: &mut AppState| state.settings_reset_confirm = false;
    let confirm = Button::new("Reset Settings")
        .variant(ButtonVariant::Danger)
        .on_press(|state: &mut AppState| state.reset_settings())
        .build(&kit)
        .key("reset-settings-confirm");
    let keep = Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .on_press(cancel)
        .build(&kit)
        .key("reset-settings-cancel")
        .autofocus();
    Dialog::new("reset-settings", "Reset all settings?")
        .open(true)
        .fit()
        .width(theme::PAGE_DIALOG_WIDTH)
        .on_close(cancel)
        .child(
            col()
                .w_full()
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_SECTION_GAP)
                .child(
                    text(
                        "Every setting returns to its default, including keyboard shortcuts. Site permissions, search engines and custom filters are kept.",
                    )
                    .font(type_::BODY)
                    .color(cx.theme.text_muted)
                    .wrap(),
                )
                .child(
                    elaris_ui::row()
                        .w_full()
                        .gap(elaris_ui::tok::space::S2)
                        .justify_end()
                        .child(keep)
                        .child(confirm),
                ),
        )
        .build(&kit, cx.overlays);
}
