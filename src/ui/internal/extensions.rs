// SPDX-License-Identifier: GPL-3.0-only

//! The Extensions page: the extensions the user installed, each with what it may do, to turn off,
//! remove or open the options of, and a way to install another from a file.

use elaris::ladybird::{ExtensionPermissions, InstalledExtension};
use elaris_ui::tok::{space, type_};
use elaris_ui::{El, col, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Switch};

use crate::app::AppState;
use crate::ui::components::widgets;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

use super::PageContext;
use super::layout::PageLayout;

const SCROLL: &str = "extensions-scroll";

pub(super) fn view(cx: &mut PageContext) -> PageLayout {
    let (state, theme) = (cx.state, cx.theme);
    let page = &state.extensions_page;
    let install = Button::new("Install from file…")
        .variant(ButtonVariant::Submit)
        .disabled(!state.extensions_manageable())
        .on_press_tx(AppState::choose_extension_to_install)
        .build(&cx.kit)
        .key("extensions-install");
    let layout = |content: El| {
        PageLayout::new(SCROLL, &icons::EXTENSION, content)
            .description("Add features to websites and the browser.")
            .toolbar(row().w_full().justify_end().child(install))
    };
    let Some(list) = &page.list else {
        return layout(match &page.load_error {
            Some(error) => widgets::message(&icons::INFO, "Extensions unavailable", error, theme),
            None => widgets::loading("Loading extensions…", theme),
        });
    };
    let mut content = col().w_full().gap(theme::PAGE_SECTION_GAP);
    if list.is_empty() {
        content = content.child(widgets::message(
            &icons::EXTENSION,
            "No extensions installed",
            "Install one from a .xpi or .zip file you trust.",
            theme,
        ));
    } else {
        let rows = list.iter().map(|extension| extension_row(cx, extension));
        content = content.child(widgets::rows(theme, rows.collect::<Vec<_>>()));
    }
    content = content.child(
        text("Extensions do not run in private windows. Only install extensions from files that you trust: an extension may read and change the pages it has access to.")
            .font(type_::BODY)
            .color(theme.text_muted)
            .wrap()
            .px(theme::PAGE_GROUP_PADDING),
    );
    layout(content)
}

fn extension_row(cx: &PageContext, extension: &InstalledExtension) -> El {
    let (theme, kit) = (cx.theme, &cx.kit);
    let id = extension.id.clone();
    let shown = cx.state.extensions_page.expanded.contains(&extension.id);
    let removing = extension.removal_pending;

    let mut controls = row().gap(space::S2).center_y();
    if extension.has_options && extension.enabled && !removing {
        let opened = id.clone();
        controls = controls.child(
            Button::new("Options")
                .variant(ButtonVariant::Ghost)
                .on_press(move |state: &mut AppState| state.open_extension_options(&opened))
                .build(kit)
                .key(format!("extension-options-{}", extension.id)),
        );
    }
    if !removing {
        let removed = id.clone();
        controls = controls.child(
            Button::new("Remove")
                .variant(ButtonVariant::Ghost)
                .on_press(move |state: &mut AppState| state.remove_extension(&removed))
                .build(kit)
                .key(format!("extension-remove-{}", extension.id)),
        );
        let toggled = id;
        controls = controls.child(
            Switch::new(extension.enabled)
                .standard()
                .label(format!("Turn {} on or off", extension.name))
                .hide_label()
                .on_toggle(move |state: &mut AppState| {
                    let enabled = state
                        .extensions_page
                        .list
                        .iter()
                        .flatten()
                        .find(|extension| extension.id == toggled)
                        .is_some_and(|extension| extension.enabled);
                    state.set_extension_enabled(&toggled, !enabled);
                })
                .build(&widgets::switch_kit(kit))
                .key(format!("extension-enabled-{}", extension.id)),
        );
    }

    let detail = col()
        .gap(theme::PAGE_ROW_COPY_GAP)
        .child(
            text(format!("Version {}", extension.version))
                .font(type_::BODY)
                .color(theme.text_muted),
        )
        .children(status(extension).map(|status| {
            text(status)
                .font(type_::BODY)
                .color(theme.text_muted)
                .wrap()
        }))
        .child(disclosure(extension, shown, cx));
    let mut content = col()
        .w_full()
        .gap(theme::PAGE_ROW_PADDING)
        .child(widgets::setting_with(cx, &extension.name, detail, controls));
    if shown {
        content = content.child(permissions(extension, theme));
    }
    content.key(format!("extension-{}", extension.id))
}

/// What the user should know besides the version, if anything.
fn status(extension: &InstalledExtension) -> Option<&'static str> {
    if extension.removal_pending {
        Some("It will be removed when Elaris restarts.")
    } else if extension.update_pending {
        Some("A new version starts when Elaris restarts.")
    } else if extension.enabled && !extension.loaded {
        Some("It could not start.")
    } else {
        None
    }
}

fn disclosure(extension: &InstalledExtension, shown: bool, cx: &PageContext) -> El {
    let id = extension.id.clone();
    row().child(
        Button::new(if shown {
            "Hide permissions"
        } else {
            "Permissions"
        })
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |state: &mut AppState| state.toggle_extension_permissions(&id))
        .build(&cx.kit)
        .key(format!("extension-permissions-{}", extension.id)),
    )
}

fn permissions(extension: &InstalledExtension, theme: &Theme) -> El {
    let body = match extension.permissions.as_deref() {
        None => vec![note("What it may do could not be read.", theme)],
        Some([]) => vec![note("It asks for no permissions.", theme)],
        Some(groups) => groups
            .iter()
            .map(|group| group_view(group, theme))
            .collect(),
    };
    col()
        .w_full()
        .gap(space::S3)
        .key(format!("extension-permissions-list-{}", extension.id))
        .children(body)
}

fn note(line: &str, theme: &Theme) -> El {
    text(line).font(type_::BODY).color(theme.text_muted).wrap()
}

fn group_view(group: &ExtensionPermissions, theme: &Theme) -> El {
    col()
        .w_full()
        .gap(space::S1)
        .child(
            text(group.heading.clone())
                .font(type_::LABEL)
                .color(theme.text_muted)
                .wrap(),
        )
        .children(group.lines.iter().map(|line| {
            row()
                .w_full()
                .gap(space::S2)
                .child(text("\u{2022}").font(type_::BODY).color(theme.text_muted))
                .child(
                    col().grow(1.0).child(
                        text(line.clone())
                            .font(type_::BODY)
                            .color(theme.text)
                            .wrap(),
                    ),
                )
        }))
}
