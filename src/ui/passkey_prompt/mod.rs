// SPDX-License-Identifier: GPL-3.0-only

//! The steps of a site's passkey ceremony, drawn as a sheet over the page: which passkey or
//! authenticator to use, the touch of a security key (or a phone's QR code), a PIN, a message, or
//! that the ceremony succeeded. The engine decides the steps; this only shows one and sends the
//! user's answer.
//!
//! What moves follows what the engine reports. The QR code gives way to a turning ring when a
//! phone connects, the ring closes and a check draws when the ceremony succeeds, and the sheet
//! leaves when the engine ends the step or the user does.

mod copy;
mod qr;
mod ring;
mod sheet;

use std::time::Duration;

use elaris::engine_api::{
    PasskeyAnswer, PasskeyPrompt, PasskeyStep, PhoneState, PinReason, SecurityKeyAction,
};
use elaris_ui::tok::space;
use elaris_ui::{El, Key, Transition, Tx, col, row, text};
use elaris_ui_kit::{Button, ButtonVariant, TextInput};

use crate::app::AppState;
use crate::engine::ViewCommand;
use crate::passkey::PasskeyState;
use crate::tab::{Tab, TabId};
use crate::ui::icons;
use crate::ui::permission_prompt::PromptKind;
use crate::ui::theme::{self, Theme};
use ring::Ring;
use sheet::Sheet;

/// The PIN field's key, so a PIN step can take the keyboard as it comes up.
const PIN_FIELD: &str = "passkey-pin";

/// What the sheet shows for a step, as far as its motion goes: a change of stage animates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Choice,
    /// The QR code for a phone, and a security key besides.
    Code,
    /// A phone has the request.
    Phone,
    /// Only a security key, or a phone that cannot be used now.
    Key,
    Pin,
    Message,
    Succeeded,
}

impl Stage {
    fn of(step: &PasskeyStep) -> Self {
        match step {
            PasskeyStep::Choice { .. } => Self::Choice,
            PasskeyStep::SecurityKey { qr_code, phone, .. } => match (qr_code, phone) {
                (Some(_), Some(PhoneState::Connecting | PhoneState::WaitingForUser)) => Self::Phone,
                (Some(_), None | Some(PhoneState::ShowsQrCode)) => Self::Code,
                _ => Self::Key,
            },
            PasskeyStep::Pin { .. } => Self::Pin,
            PasskeyStep::Message { .. } => Self::Message,
            PasskeyStep::Succeeded => Self::Succeeded,
        }
    }
}

/// The stage of the passkey sheet a tab shows, with the tab and step it is for.
pub(super) fn stage(tab: &Tab) -> Option<(TabId, u64, Stage)> {
    let passkey = tab.passkey.as_ref()?;
    Some((
        tab.id(),
        passkey.prompt.request_id,
        Stage::of(&passkey.prompt.step),
    ))
}

/// Animates a change of the shown stage, which the engine caused rather than input in the window,
/// and takes a succeeded sheet away once it has shown its check. Returns whether to rebuild.
pub(super) fn settle(
    state: &mut AppState,
    shown: Option<(TabId, u64, Stage)>,
    seen: &mut Option<(TabId, u64, Stage)>,
    done_at: &mut Option<f64>,
    clock: f64,
    tx: &mut Tx,
) -> bool {
    if shown != *seen {
        *seen = shown;
        *done_at = None;
        if let Some((_, _, Stage::Succeeded)) = shown {
            *done_at = Some(clock + theme::PASSKEY_SUCCESS_SECONDS);
            tx.wake_after(Duration::from_secs_f64(theme::PASSKEY_SUCCESS_SECONDS));
        }
        tx.animated();
        return true;
    }
    match (shown, *done_at) {
        (Some((tab, _, Stage::Succeeded)), Some(at)) if clock >= at => {
            *done_at = None;
            if let Some(page) = state.browser.page_mut(tab) {
                page.passkey = None;
            }
            tx.animated();
            true
        }
        _ => false,
    }
}

/// The backdrop and sheet of the tab's passkey step, if it has one, over what starts at `origin`
/// in their parent. With a `scope`, they block only the container of that key.
pub(super) fn view(
    state: &AppState,
    tab: &Tab,
    theme: &Theme,
    origin: [f32; 2],
    scope: Option<&str>,
) -> Vec<El> {
    let Some(passkey) = tab.passkey.as_ref() else {
        return Vec::new();
    };
    let prompt = &passkey.prompt;
    let kit = theme.dialog_kit();
    let step = Step {
        tab: tab.id(),
        prompt,
        passkey,
        theme,
        kit: &kit,
        interactive: state
            .page_guards
            .armed(tab.id(), PromptKind::Passkey, prompt.request_id)
            && !passkey.answered,
    };
    let site = prompt.rp_id.as_str();
    let sheet = match &prompt.step {
        PasskeyStep::Choice { choice, options } => step.choice(site, *choice, options),
        PasskeyStep::SecurityKey {
            action,
            qr_code,
            phone,
        } => step.security_key(site, *action, qr_code.as_ref(), *phone),
        PasskeyStep::Pin { reason, shortest } => step.pin(site, *reason, *shortest),
        PasskeyStep::Message { message } => step.message(site, *message),
        PasskeyStep::Succeeded => step.succeeded(site),
    };
    let (tab, request_id) = (step.tab, prompt.request_id);
    let [backdrop, layer] = sheet.build(
        &kit,
        origin,
        scope,
        move |state: &mut AppState, event, tx: &mut Tx| {
            if event.key != Key::Escape {
                return false;
            }
            // A sheet that only shows a success has nothing to answer: Escape just takes it away.
            if passkey_mut(state, tab).is_some_and(|passkey| passkey.succeeded()) {
                if let Some(page) = state.browser.page_mut(tab) {
                    page.passkey = None;
                }
                tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
            } else {
                answer(state, tx, tab, request_id, PasskeyAnswer::Cancel);
            }
            true
        },
    );
    vec![backdrop, layer]
}

/// Gives the keyboard to the PIN field when a step that has one comes up.
pub(super) fn take_keyboard(tab: &Tab, tx: &mut Tx) {
    if matches!(
        tab.passkey.as_ref().map(|passkey| &passkey.prompt.step),
        Some(PasskeyStep::Pin { .. })
    ) {
        tx.focus(PIN_FIELD, true);
    }
}

/// What a step is drawn from: the tab and step it answers, and whether its controls take presses.
struct Step<'a> {
    tab: TabId,
    prompt: &'a PasskeyPrompt,
    passkey: &'a PasskeyState,
    theme: &'a Theme,
    kit: &'a elaris_ui_kit::Kit,
    interactive: bool,
}

impl<'a> Step<'a> {
    fn choice(
        &self,
        site: &'a str,
        kind: elaris::engine_api::ChoiceKind,
        options: &[String],
    ) -> Sheet<'a> {
        if options.is_empty() {
            return Sheet::new(self.theme, site, copy::NO_PASSKEY_TITLE)
                .detail(copy::no_passkey_detail())
                .child(self.actions([self.button(
                    copy::OK,
                    ButtonVariant::Neutral,
                    PasskeyAnswer::Cancel,
                )]));
        }
        let theme = self.theme;
        let mut list = col().w_full().gap(space::S1);
        for (index, option) in options.iter().enumerate() {
            let is_last = index + 1 == options.len();
            let icon = if kind.creates_passkey() || kind.is_other_ways() {
                if index == 0 {
                    &icons::PASSKEY
                } else {
                    &icons::SECURITY_KEY
                }
            } else if kind.ends_with_security_key() && is_last {
                &icons::SECURITY_KEY
            } else {
                &icons::PERSON
            };
            // A security key is another way to sign in than the accounts above it.
            if icon.name == icons::SECURITY_KEY.name
                && !kind.creates_passkey()
                && !kind.is_other_ways()
                && index > 0
            {
                list = list.child(col().w_full().h(1.0).fill(theme.separator));
            }
            let (tab, request_id) = (self.tab, self.prompt.request_id);
            list = list.child(
                Button::new(option.as_str())
                    .icon(icon)
                    .variant(ButtonVariant::Ghost)
                    .disabled(!self.interactive)
                    .on_press_tx(move |state: &mut AppState, tx: &mut Tx| {
                        answer(state, tx, tab, request_id, PasskeyAnswer::Choose(index));
                    })
                    .build(self.kit),
            );
        }
        Sheet::new(theme, site, copy::action_title(kind.creates_passkey()))
            .detail(copy::choice_detail(kind))
            .child(
                list.max_h(theme::PASSKEY_LIST_MAX_HEIGHT)
                    .scroll(elaris_ui::ScrollSpec {
                        stick_bottom: false,
                    }),
            )
            .child(self.actions([self.button(
                copy::CANCEL,
                ButtonVariant::Neutral,
                PasskeyAnswer::Cancel,
            )]))
    }

    fn security_key(
        &self,
        site: &'a str,
        action: SecurityKeyAction,
        qr_code: Option<&elaris::engine_api::QrCode>,
        phone: Option<PhoneState>,
    ) -> Sheet<'a> {
        let stage = Stage::of(&self.prompt.step);
        let sheet = Sheet::new(
            self.theme,
            site,
            copy::action_title(action == SecurityKeyAction::CreatePasskey),
        )
        .hero(self.hero(stage, qr_code));
        let sheet = match phone.and_then(copy::phone_status) {
            Some(status) if stage == Stage::Phone => sheet.detail(status),
            // Bluetooth stands in the phone's way; a security key still works.
            Some(status) => sheet.warning(status),
            None => sheet.detail(copy::security_key_detail(qr_code.is_some())),
        };
        sheet.child(self.actions([self.button(
            copy::CANCEL,
            ButtonVariant::Neutral,
            PasskeyAnswer::Cancel,
        )]))
    }

    fn succeeded(&self, site: &'a str) -> Sheet<'a> {
        Sheet::new(
            self.theme,
            site,
            copy::succeeded_title(self.passkey.creates_passkey),
        )
        .hero(self.hero(Stage::Succeeded, None))
    }

    /// The square above a security key step's words. Each stage keys its own content, so the
    /// QR code shrinks away as the ring comes, and the square resizes with the sheet.
    fn hero(&self, stage: Stage, qr_code: Option<&elaris::engine_api::QrCode>) -> El {
        let theme = self.theme;
        let stage_in = |e: El| {
            e.transition(
                Transition::scale(theme::PASSKEY_STAGE_SCALE).springs(theme::PASSKEY_STAGE_SPRINGS),
            )
            .enter_delay(theme::PASSKEY_STAGE_ENTER_DELAY)
        };
        let (side, content) = match (stage, qr_code) {
            (Stage::Code, Some(code)) => (theme::PASSKEY_QR_SIDE, stage_in(qr::view(code))),
            (Stage::Phone, _) => (
                theme::PASSKEY_RING_SIDE,
                stage_in(ring::view(Ring::Turning, theme)),
            ),
            (Stage::Succeeded, _) => (
                theme::PASSKEY_RING_SIDE,
                // The same key as the turning ring, so its track stays while the ring closes.
                ring::view(Ring::Closed, theme),
            ),
            _ => (
                theme::PASSKEY_RING_SIDE,
                stage_in(
                    elaris_ui::icon(&icons::SECURITY_KEY, theme::PASSKEY_TOUCH_ICON)
                        .key("passkey-touch")
                        .color(theme.accent),
                ),
            ),
        };
        row()
            .key("passkey-hero")
            .size(side, side)
            .justify_center()
            .items_center()
            .child(content)
    }

    fn pin(&self, site: &'a str, reason: PinReason, shortest: usize) -> Sheet<'a> {
        let copy = copy::pin(reason, site, shortest);
        let theme = self.theme;
        let id = self.tab;
        let field =
            |edit: &elaris_ui::TextEdit, key: &'static str, label: &'static str, again: bool| {
                let input = TextInput::new(edit)
                    .secure()
                    .placeholder(label)
                    .label(label)
                    .width(None)
                    .invalid(copy.retry.is_some() && !again)
                    // Typing is not a click a page could time under the pointer, so the field
                    // takes the keyboard as soon as the step shows.
                    .disabled(self.passkey.answered)
                    .on_edit(move |state: &mut AppState| {
                        let passkey =
                            passkey_mut(state, id).expect("a shown PIN field belongs to its step");
                        if again {
                            &mut passkey.pin_again
                        } else {
                            &mut passkey.pin
                        }
                    })
                    .on_submit(move |state: &mut AppState, tx: &mut Tx| submit_pin(state, tx, id))
                    .build(self.kit);
                input.key(key).w_full()
            };
        let mut sheet = Sheet::new(theme, site, copy.title)
            .detail(copy.detail)
            .child(field(&self.passkey.pin, PIN_FIELD, copy.field, false));
        if reason.is_new() {
            sheet = sheet.child(field(
                &self.passkey.pin_again,
                "passkey-pin-again",
                copy.field_again,
                true,
            ));
        }
        if let Some(retry) = copy.retry {
            sheet = sheet.child(
                text(retry)
                    .font(elaris_ui::tok::type_::LABEL)
                    .color(theme.danger)
                    .wrap()
                    .w_full(),
            );
        }
        let submit = Button::new(copy::CONTINUE)
            .variant(ButtonVariant::Submit)
            .disabled(!self.interactive || !self.passkey.can_submit_pin())
            .on_press_tx(move |state: &mut AppState, tx: &mut Tx| submit_pin(state, tx, id))
            .build(self.kit);
        sheet.child(self.actions([
            self.button(copy::CANCEL, ButtonVariant::Neutral, PasskeyAnswer::Cancel),
            submit,
        ]))
    }

    fn message(&self, site: &'a str, message: elaris::engine_api::PasskeyMessage) -> Sheet<'a> {
        let (title, detail) = copy::message(message, site);
        let sheet = Sheet::new(self.theme, site, title);
        let sheet = match detail {
            Some(detail) => sheet.detail(detail),
            None => sheet,
        };
        sheet.child(self.actions([self.button(
            copy::OK,
            ButtonVariant::Neutral,
            PasskeyAnswer::Cancel,
        )]))
    }

    /// A button that sends `answer` when pressed.
    fn button(
        &self,
        label: &'static str,
        variant: ButtonVariant,
        answer_with: PasskeyAnswer,
    ) -> El {
        let (tab, request_id) = (self.tab, self.prompt.request_id);
        Button::new(label)
            .variant(variant)
            .disabled(!self.interactive)
            .on_press_tx(move |state: &mut AppState, tx: &mut Tx| {
                answer(state, tx, tab, request_id, answer_with.clone());
            })
            .build(self.kit)
    }

    fn actions<const N: usize>(&self, buttons: [El; N]) -> El {
        buttons.into_iter().fold(
            row().key("passkey-actions").w_full().gap(space::S2),
            |row, button| row.child(button.grow(1.0)),
        )
    }
}

fn passkey_mut(state: &mut AppState, tab: TabId) -> Option<&mut PasskeyState> {
    state.browser.page_mut(tab)?.passkey.as_mut()
}

fn submit_pin(state: &mut AppState, tx: &mut Tx, tab: TabId) {
    let Some(passkey) = passkey_mut(state, tab).filter(|passkey| passkey.can_submit_pin()) else {
        return;
    };
    let request_id = passkey.prompt.request_id;
    let pin = passkey.take_pin();
    answer(state, tx, tab, request_id, PasskeyAnswer::Pin(pin));
}

/// Sends the user's answer to the step it was for. The step rests until the ceremony goes on, and
/// a step the user leaves hands the keyboard back to the page.
fn answer(state: &mut AppState, tx: &mut Tx, tab: TabId, request_id: u64, answer: PasskeyAnswer) {
    let Some(passkey) =
        passkey_mut(state, tab).filter(|passkey| passkey.prompt.request_id == request_id)
    else {
        return;
    };
    passkey.answered = true;
    let leaves = answer == PasskeyAnswer::Cancel;
    state
        .browser
        .send(tab, ViewCommand::ReplyToPasskey { request_id, answer });
    if leaves {
        tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
    }
}
