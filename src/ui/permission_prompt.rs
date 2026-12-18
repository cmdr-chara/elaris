// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::tok::space;
use elaris_ui::{El, Icon, Tx, col, row};
use elaris_ui_kit::{Button, ButtonVariant};

use crate::app::AppState;
use crate::engine::ViewCommand;
use crate::tab::{Tab, TabId};
use crate::toast::Toast;
use crate::ui::icons;
use crate::ui::passkey_prompt;
use crate::ui::prompt_card::{Mark, PromptCard};
use crate::ui::theme::{self, Theme};
use elaris_core::permissions::PermissionKind;

/// The kinds of page-driven prompt. Each counts its own request ids, so an id names a prompt only
/// together with its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PromptKind {
    Permission,
    ExternalUrl,
    Passkey,
}

/// Keeps page timing from steering browser UI: prompts ignore clicks until armed, and
/// entering fullscreen toasts who took the screen and how to leave.
#[derive(Debug, Default)]
pub(crate) struct Guards {
    /// The visible prompt and the clock time it accepts answers.
    prompt: Option<(TabId, PromptKind, u64, f64)>,
    prompt_armed: bool,
    /// The fullscreen tab whose entry has been announced.
    fullscreen: Option<TabId>,
    /// The passkey sheet's stage as last drawn, and when a succeeded one goes.
    passkey: Option<(TabId, u64, passkey_prompt::Stage)>,
    passkey_done_at: Option<f64>,
}

impl Guards {
    pub(super) fn armed(&self, tab: TabId, kind: PromptKind, request_id: u64) -> bool {
        self.prompt_armed
            && self.prompt.is_some_and(|(id, shown_kind, request, _)| {
                id == tab && shown_kind == kind && request == request_id
            })
    }
}

fn prompt_tab(state: &AppState) -> Option<&Tab> {
    state
        .browser
        .peek
        .as_ref()
        .map(|peek| &peek.page)
        .or_else(|| state.browser.active_tab())
        .filter(|tab| shown_request(tab).is_some())
}

/// The prompt the tab shows: a permission question first, then an external link, then a passkey
/// step.
fn shown_request(tab: &Tab) -> Option<(PromptKind, u64)> {
    tab.permission_prompt
        .as_ref()
        .map(|prompt| (PromptKind::Permission, prompt.request_id))
        .or_else(|| {
            tab.external_url
                .as_ref()
                .map(|request| (PromptKind::ExternalUrl, request.request_id))
        })
        .or_else(|| {
            tab.passkey
                .as_ref()
                .map(|passkey| (PromptKind::Passkey, passkey.prompt.request_id))
        })
}

/// Advances the guards on Rune's frame clock; returns whether the interface must rebuild.
pub(crate) fn poll(state: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let prompt = prompt_tab(state).and_then(|tab| {
        let (kind, request) = shown_request(tab)?;
        Some((tab.id(), kind, request))
    });
    let fullscreen = state.browser.fullscreen_tab().map(Tab::id);
    let guards = &mut state.page_guards;
    let mut changed = false;
    let mut new_prompt = false;
    if prompt
        != guards
            .prompt
            .map(|(tab, kind, request, _)| (tab, kind, request))
    {
        guards.prompt = prompt.map(|(tab, kind, request)| {
            (
                tab,
                kind,
                request,
                clock + theme::PERMISSION_PROMPT_ARM_SECONDS,
            )
        });
        guards.prompt_armed = false;
        changed = true;
        new_prompt = true;
    } else if let Some((_, _, _, armed_at)) = guards.prompt
        && !guards.prompt_armed
        && clock >= armed_at
    {
        guards.prompt_armed = true;
        changed = true;
    }
    if fullscreen != guards.fullscreen {
        guards.fullscreen = fullscreen;
        changed = true;
        if let Some(tab) = state.browser.fullscreen_tab() {
            let site = elaris_core::permissions::PermissionStore::origin(&tab.committed_url)
                .unwrap_or_else(|| tab.committed_url.clone());
            state.toasts.show(
                tx,
                Toast::new(format!("{site} is now full screen")).detail("Press Esc to exit"),
            );
        }
    }
    if new_prompt && let Some(tab) = prompt_tab(state) {
        passkey_prompt::take_keyboard(tab, tx);
    }
    let passkey = prompt_tab(state)
        .filter(|tab| matches!(shown_request(tab), Some((PromptKind::Passkey, _))))
        .and_then(passkey_prompt::stage);
    let (mut seen, mut done_at) = (state.page_guards.passkey, state.page_guards.passkey_done_at);
    changed |= passkey_prompt::settle(state, passkey, &mut seen, &mut done_at, clock, tx);
    state.page_guards.passkey = seen;
    state.page_guards.passkey_done_at = done_at;
    changed
}

/// The prompt the shown tab asks, over the window: a card in the page's corner, or the passkey
/// sheet of the Peek page, which covers the window as Peek does. A tab's own passkey sheet sits in
/// its pane instead: see [`passkey_pane`].
pub(super) fn view(state: &AppState, theme: &Theme, origin: [f32; 2]) -> Vec<El> {
    let Some(tab) = prompt_tab(state) else {
        return Vec::new();
    };
    match shown_request(tab) {
        Some((PromptKind::Passkey, _)) if state.browser.peek.is_some() => {
            passkey_prompt::view(state, tab, theme, origin, None)
        }
        Some((PromptKind::Passkey, _)) => Vec::new(),
        _ => card(state, tab, theme, origin).into_iter().collect(),
    }
}

/// The passkey sheet of the tab shown in the pane keyed `pane`. It dims and blocks only that page,
/// so the sidebar and other panes stay usable. Hidden while Peek covers the window.
pub(crate) fn passkey_pane(state: &AppState, tab: &Tab, theme: &Theme, pane: &str) -> Vec<El> {
    let shows = state.browser.peek.is_none()
        && prompt_tab(state).is_some_and(|shown| shown.id() == tab.id())
        && matches!(shown_request(tab), Some((PromptKind::Passkey, _)));
    if !shows {
        return Vec::new();
    }
    passkey_prompt::view(state, tab, theme, [0.0, 0.0], Some(pane))
}

fn card(state: &AppState, tab: &Tab, theme: &Theme, origin: [f32; 2]) -> Option<El> {
    let Some(prompt) = tab.permission_prompt.as_ref() else {
        return external_url(state, tab, theme, origin);
    };
    let kind = PermissionKind::from_key(&prompt.key)?;
    let id = tab.id();
    let request_id = prompt.request_id;
    let armed = state
        .page_guards
        .armed(id, PromptKind::Permission, request_id);
    let answer = move |state: &mut AppState, choice| {
        state
            .browser
            .send(id, ViewCommand::ReplyToPermission { request_id, choice });
    };
    let kit = theme.kit(theme.overlay_panel);
    let site = if prompt.requesting_origin == prompt.origin {
        prompt.origin.clone()
    } else {
        format!("{} embedded on {}", prompt.requesting_origin, prompt.origin)
    };
    if prompt.os_denied {
        let actions = row().w_full().justify_end().child(
            Button::new("OK")
                .disabled(!armed)
                .on_press(move |state| answer(state, None))
                .build(&kit),
        );
        return Some(
            PromptCard::new("website-permission", "Website permission", theme, origin)
                .mark(Mark::Glyph(permission_glyph(kind)))
                .title(format!(
                    "System settings block {}",
                    kind.label().to_lowercase()
                ))
                .detail(site)
                .child(actions)
                .build(),
        );
    }
    let (allow_label, block_label) = if state.browser.private {
        (
            "Allow for this private session",
            "Block for this private session",
        )
    } else {
        ("Always allow", "Never allow")
    };
    let allow = Button::new(allow_label)
        .disabled(!armed)
        .on_press(move |state| answer(state, Some(true)))
        .build(&kit);
    let block = Button::new(block_label)
        .disabled(!armed)
        .on_press(move |state| answer(state, Some(false)))
        .build(&kit);
    let mut actions = col()
        .w_full()
        .gap(space::S1)
        .child(col().w_full().child(allow));
    // A private session already forgets its decisions when it ends.
    if !state.browser.private && kind.allows_while_visiting() {
        let visiting = Button::new("Allow while visiting")
            .disabled(!armed)
            .on_press(move |state: &mut AppState| {
                state
                    .browser
                    .send(id, ViewCommand::AllowPermissionWhileVisiting { request_id });
            })
            .build(&kit);
        actions = actions.child(col().w_full().child(visiting));
    }
    let actions = actions.child(col().w_full().child(block));
    Some(
        PromptCard::new("website-permission", "Website permission", theme, origin)
            .mark(Mark::Tile(permission_glyph(kind)))
            .title(format!("{site} wants to {}", request_phrase(kind)))
            .detail("Your system may then ask you to let Elaris use this.")
            .child(actions)
            .build(),
    )
}

fn external_url(state: &AppState, tab: &Tab, theme: &Theme, origin: [f32; 2]) -> Option<El> {
    let request = tab.external_url.as_ref()?;
    let id = tab.id();
    let request_id = request.request_id;
    let armed = state
        .page_guards
        .armed(id, PromptKind::ExternalUrl, request_id);
    let answer = move |state: &mut AppState, open| {
        state
            .browser
            .send(id, ViewCommand::ReplyToExternalUrl { request_id, open });
    };
    let kit = theme.kit(theme.overlay_panel);
    let mut actions = row().w_full().justify_end().gap(space::S2);
    let (title, detail) = if request.unavailable {
        actions = actions.child(
            Button::new("OK")
                .on_press(move |state| answer(state, false))
                .build(&kit),
        );
        ("Can't open this link".to_owned(), request.url.clone())
    } else {
        actions = actions
            .child(
                Button::new("Cancel")
                    .disabled(!armed)
                    .on_press(move |state| answer(state, false))
                    .build(&kit),
            )
            .child(
                Button::new("Open")
                    .variant(ButtonVariant::Submit)
                    .disabled(!armed)
                    .on_press(move |state| answer(state, true))
                    .build(&kit),
            );
        let site = if request.origin.is_empty() || request.origin == "null" {
            "This page".to_owned()
        } else {
            request.origin.clone()
        };
        (
            format!("Open {}?", request.application),
            format!("{site} wants to open {}", request.url),
        )
    };
    Some(
        PromptCard::new(
            "external-link",
            "Open in another application",
            theme,
            origin,
        )
        .title(title)
        .detail(detail)
        .child(actions)
        .build(),
    )
}

fn request_phrase(kind: PermissionKind) -> &'static str {
    match kind {
        PermissionKind::Microphone => "use your microphone",
        PermissionKind::Camera => "use your camera",
        PermissionKind::Location => "know your location",
        PermissionKind::Notifications => "send you notifications",
    }
}

fn permission_glyph(kind: PermissionKind) -> &'static Icon {
    match kind {
        PermissionKind::Microphone => &icons::MICROPHONE,
        PermissionKind::Camera => &icons::CAMERA,
        PermissionKind::Location => &icons::LOCATION,
        PermissionKind::Notifications => &icons::NOTIFICATIONS,
    }
}

/// Icon-only marks in the address bar for permissions the active page is using now.
pub(super) fn address_indicators(tab: &crate::tab::Tab, theme: &Theme) -> Vec<El> {
    [
        (
            PermissionKind::Microphone,
            &icons::MICROPHONE,
            "Microphone in use",
        ),
        (
            PermissionKind::Location,
            &icons::LOCATION,
            "Location in use",
        ),
    ]
    .into_iter()
    .filter(|(kind, _, _)| tab.permissions_in_use[kind.index()])
    .map(|(_, glyph, label)| {
        row()
            .center_y()
            .label(label)
            .help(label)
            .child(elaris_ui::icon(glyph, theme::ICON).color(theme.text_muted))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_armed_prompt_is_not_armed_for_another_kind_with_the_same_id() {
        let tab = TabId::from_raw(1);
        let guards = Guards {
            prompt: Some((tab, PromptKind::Permission, 1, 0.0)),
            prompt_armed: true,
            ..Guards::default()
        };
        assert!(guards.armed(tab, PromptKind::Permission, 1));
        assert!(!guards.armed(tab, PromptKind::Passkey, 1));
        assert!(!guards.armed(tab, PromptKind::Permission, 2));
    }
}
