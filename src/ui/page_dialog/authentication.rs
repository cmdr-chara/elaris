// SPDX-License-Identifier: GPL-3.0-only

use elaris::engine_api::AuthenticationCredentials;
use elaris_ui::tok::{space, type_};
use elaris_ui::{El, ScrollSpec, col, row, text};
use elaris_ui_kit::{Dialog, TextInput};

use crate::app::AppState;
use crate::engine::ViewCommand;
use crate::tab::{AuthenticationDialog, TabId};
use crate::ui::components::controls;
use crate::ui::theme::{self, Theme};

pub(super) fn view(
    id: TabId,
    auth: &AuthenticationDialog,
    theme: &Theme,
    scope: Option<&str>,
    layer: &mut Vec<El>,
) {
    let request_id = auth.request.request_id;
    let key = format!("authentication-{}-{request_id}", id.raw());
    let password_key = format!("{key}-password");
    let kit = theme.dialog_kit();
    let username = TextInput::new(&auth.username)
        .label("Username")
        .placeholder("Username")
        .height(theme::FIELD_HEIGHT)
        .width(None)
        .on_edit(move |state: &mut AppState| &mut current(state, id, request_id).username)
        .on_submit({
            let password_key = password_key.clone();
            move |_: &mut AppState, tx| tx.focus(password_key.clone(), false)
        })
        .build(&kit)
        .key(format!("{key}-username"))
        .autofocus();
    let password = TextInput::new(&auth.password)
        .secure()
        .label("Password")
        .placeholder("Password")
        .height(theme::FIELD_HEIGHT)
        .width(None)
        .on_edit(move |state: &mut AppState| &mut current(state, id, request_id).password)
        .on_submit(move |state: &mut AppState, _| answer(state, id, request_id, true))
        .build(&kit)
        .key(password_key);
    let mut fields = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(space::S3)
        .child(
            text(&auth.request.origin)
                .font(type_::BODY)
                .color(theme.text_muted)
                .w_full()
                .wrap_anywhere(),
        );
    if auth.request.cross_site {
        fields = fields.child(
            text("This is a different site from the one in this tab.")
                .font(type_::LABEL)
                .color(theme.text)
                .wrap(),
        );
    }
    if !auth.request.origin.starts_with("https://") {
        fields = fields.child(
            text("Your username and password will be sent over an unencrypted connection.")
                .font(type_::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    let actions = row()
        .w_full()
        .justify_end()
        .gap(space::S2)
        .child(
            controls::editor_cancel()
                .on_press(move |state: &mut AppState| answer(state, id, request_id, false))
                .build(&kit),
        )
        .child(
            controls::editor_submit("Sign in")
                .on_press(move |state: &mut AppState| answer(state, id, request_id, true))
                .build(&kit),
        );
    let dialog = Dialog::new(key, "Sign in");
    let dialog = match scope {
        Some(host) => dialog.scope(host),
        None => dialog,
    };
    dialog
        .open(true)
        .fit()
        .width(theme::PAGE_DIALOG_WIDTH)
        .click_outside(false)
        .on_close(move |state: &mut AppState| answer(state, id, request_id, false))
        .child(
            col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(theme::PAGE_ROW_GAP)
                .child(fields.child(username).child(password))
                .child(actions),
        )
        .build(&kit, layer);
}

fn current(state: &mut AppState, id: TabId, request_id: u64) -> &mut AuthenticationDialog {
    state
        .browser
        .page_mut(id)
        .and_then(|tab| tab.authentication.as_deref_mut())
        .filter(|auth| auth.request.request_id == request_id)
        .expect("the input belongs to the displayed authentication request")
}

fn answer(state: &mut AppState, id: TabId, request_id: u64, accepted: bool) {
    let Some(mut auth) = state.browser.page_mut(id).and_then(|tab| {
        tab.authentication
            .take_if(|auth| auth.request.request_id == request_id)
    }) else {
        return;
    };
    let credentials = accepted.then(|| AuthenticationCredentials {
        username: std::mem::take(&mut auth.username.text),
        password: std::mem::take(&mut auth.password.text),
    });
    state.browser.send(
        id,
        ViewCommand::ReplyToAuthentication {
            request_id,
            credentials,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Command, Engine, FakeEngine, TabUpdate};
    use elaris::engine_api::AuthenticationRequest;
    use elaris_ui::{Env, Runtime};

    const ORIGIN: &str = "http://accounts.example:8080";

    fn challenge(request_id: u64) -> TabUpdate {
        TabUpdate::Authentication(Some(AuthenticationRequest {
            request_id,
            origin: ORIGIN.into(),
            cross_site: true,
        }))
    }

    fn setup() -> (AppState, FakeEngine, TabId) {
        let mut state = AppState::new(Some("source.example"));
        let (engine, fake) = Engine::fake();
        state.browser.connect(engine);
        let id = state.browser.active_tab().unwrap().id();
        state.browser.page_mut(id).unwrap().update(challenge(1));
        (state, fake, id)
    }

    fn replies(fake: &FakeEngine) -> Vec<Command> {
        fake.commands
            .try_iter()
            .filter(|command| {
                matches!(
                    command,
                    Command::View(_, ViewCommand::ReplyToAuthentication { .. })
                )
            })
            .collect()
    }

    #[test]
    fn shows_the_challenger_and_never_exposes_password_text_or_logs_credentials() {
        let (mut state, fake, id) = setup();
        let dialog = current(&mut state, id, 1);
        dialog.username.replace_text("test-user");
        dialog.password.replace_text("test-password");
        assert!(dialog.password.is_masked());
        assert_eq!(state.browser.input_page(), None);
        let mut window = Runtime::new(
            state,
            crate::ui::view,
            (1080.0, 720.0),
            Env::new(false, 1.0),
        );
        window.frame(0.0);
        window.frame(0.1);
        let elements = window.elements();
        let labels: Vec<_> = elements.iter().filter_map(|e| e.text.as_deref()).collect();
        assert!(labels.contains(&ORIGIN));
        assert!(labels.iter().any(|text| text.contains("different site")));
        assert!(labels.iter().any(|text| text.contains("unencrypted")));
        assert!(!labels.iter().any(|text| text.contains("test-password")));
        answer(&mut window.state, id, 1, true);
        answer(&mut window.state, id, 1, true);
        let sent = replies(&fake);
        let log = format!("{sent:?}");
        assert!(!log.contains("test-user") && !log.contains("test-password"));
        assert_eq!(
            sent,
            [Command::View(
                id,
                ViewCommand::ReplyToAuthentication {
                    request_id: 1,
                    credentials: Some(AuthenticationCredentials {
                        username: "test-user".into(),
                        password: "test-password".into(),
                    }),
                }
            )]
        );
    }

    #[test]
    fn cancellation_discards_input_and_stale_replies_cannot_answer_a_retry() {
        let (mut state, fake, id) = setup();
        current(&mut state, id, 1).password.replace_text("discard");
        let tab = state.browser.page_mut(id).unwrap();
        tab.update(TabUpdate::Authentication(None));
        tab.update(challenge(2));
        answer(&mut state, id, 1, true);
        assert!(current(&mut state, id, 2).password.text.is_empty());
        answer(&mut state, id, 2, false);
        assert_eq!(
            replies(&fake),
            [Command::View(
                id,
                ViewCommand::ReplyToAuthentication {
                    request_id: 2,
                    credentials: None,
                }
            )]
        );
    }

    #[test]
    fn navigation_drops_the_dialog_but_only_ladybird_releases_the_page_cover() {
        let (mut state, fake, id) = setup();
        let tab = state.browser.page_mut(id).unwrap();
        tab.update(TabUpdate::PageCover(true));
        tab.update(TabUpdate::NavigationCommitted(
            "https://next.example/".into(),
        ));
        assert!(tab.authentication.is_none());
        answer(&mut state, id, 1, true);
        assert!(replies(&fake).is_empty());
        assert_eq!(state.browser.input_page(), None);
        state
            .browser
            .page_mut(id)
            .unwrap()
            .update(TabUpdate::PageCover(false));
        assert_eq!(state.browser.input_page(), Some(id));
    }
}
