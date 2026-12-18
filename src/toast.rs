// SPDX-License-Identifier: GPL-3.0-only

//! Toasts: short confirmations that float over the window and leave on their own. A handler that
//! has the app state and a `Tx` shows one with [`Toasts::show`]:
//!
//! ```ignore
//! state.toasts.show(tx, "Saved");
//! state.toasts.show(tx, Toast::new("Address copied").icon(&icons::COPY).detail(url));
//! ```
//!
//! The newest toast shows last, at the bottom. A toast leaves once its time is up or when clicked.
//! One with an [`Toast::action`] stays up longer and shows a button that runs it.

use std::time::Duration;

use elaris_ui::{Icon, Tx};

use crate::app::AppState;
use crate::tab::TabId;
use crate::ui::icons;

/// How long a toast stays up, in seconds on the window clock.
const LIFETIME: f64 = 2.5;
/// How long a toast with an action stays up, so there is time to reach its button.
const ACTION_LIFETIME: f64 = 6.0;
/// The most toasts kept at once. A new one past this pushes out the oldest without an action, so
/// a notice never takes an Undo away.
pub(crate) const MAX_VISIBLE: usize = 5;

/// What a toast says. Only the message is required; the rest is optional.
pub(crate) struct Toast {
    pub(crate) message: String,
    pub(crate) icon: Option<&'static Icon>,
    pub(crate) detail: Option<String>,
    pub(crate) switch_to: Option<TabId>,
    pub(crate) persistent: bool,
    pub(crate) action: Option<Action>,
}

/// What a toast's button does, run at most once.
type Run = Box<dyn FnOnce(&mut AppState, &mut Tx)>;

/// A toast's button: its label and what it does.
pub(crate) struct Action {
    pub(crate) label: &'static str,
    run: Run,
}

impl Toast {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            icon: None,
            detail: None,
            persistent: false,
            action: None,
            switch_to: None,
        }
    }

    pub(crate) fn background_tab(tab: TabId) -> Self {
        Self {
            switch_to: Some(tab),
            ..Self::new("New background tab opened!")
        }
    }

    /// A button after the message, such as Undo. Clicking it runs `run` and takes the toast away.
    pub(crate) fn action(
        mut self,
        label: &'static str,
        run: impl FnOnce(&mut AppState, &mut Tx) + 'static,
    ) -> Self {
        self.action = Some(Action {
            label,
            run: Box::new(run),
        });
        self
    }

    /// Keep this notice until dismissed instead of starting a timer.
    pub(crate) fn persistent(mut self) -> Self {
        self.persistent = true;
        self
    }

    /// An icon before the message.
    pub(crate) fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A quieter line under the message, truncated to fit.
    pub(crate) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl From<&str> for Toast {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

impl From<String> for Toast {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

/// A toast on screen, with its id and the window clock time it leaves.
pub(crate) struct Shown {
    pub(crate) id: u64,
    pub(crate) toast: Toast,
    expires: Option<f64>,
}

/// The toasts on screen, oldest first.
#[derive(Default)]
pub(crate) struct Toasts {
    next_id: u64,
    pub(crate) shown: Vec<Shown>,
    /// The pointer is over the stack, which keeps its toasts up until it leaves.
    pub(crate) hovered: bool,
    /// Keyboard focus is on a toast, which spreads the stack and keeps it up, as hovering does.
    pub(crate) focused: bool,
}

impl Toasts {
    /// Shows `toast`, animating it in, and makes sure the window wakes to take it away.
    pub(crate) fn show(&mut self, tx: &mut Tx, toast: impl Into<Toast>) {
        self.show_with_id(tx, toast);
    }

    pub(crate) fn show_with_id(&mut self, tx: &mut Tx, toast: impl Into<Toast>) -> u64 {
        let toast = toast.into();
        let lifetime = if toast.action.is_some() {
            ACTION_LIFETIME
        } else {
            LIFETIME
        };
        let expires = (!toast.persistent).then(|| {
            tx.wake_after(Duration::from_secs_f64(lifetime));
            tx.clock() + lifetime
        });
        self.next_id += 1;
        self.shown.push(Shown {
            id: self.next_id,
            toast,
            expires,
        });
        while self.shown.len() > MAX_VISIBLE {
            let oldest = self
                .shown
                .iter()
                .position(|shown| !shown.toast.persistent && shown.toast.action.is_none())
                .or_else(|| self.shown.iter().position(|shown| !shown.toast.persistent))
                .unwrap_or(0);
            self.shown.remove(oldest);
        }
        tx.animated();
        self.next_id
    }

    /// Runs toast `id`'s action and takes the toast away, if it is still up.
    pub(crate) fn run_action(state: &mut AppState, id: u64, tx: &mut Tx) {
        let Some(index) = state.toasts.shown.iter().position(|shown| shown.id == id) else {
            return;
        };
        let shown = state.toasts.shown.remove(index);
        tx.animated();
        if let Some(action) = shown.toast.action {
            (action.run)(state, tx);
        }
    }

    /// Takes one toast away, as clicking it does. Returns whether it was still shown.
    pub(crate) fn dismiss(&mut self, id: u64) -> bool {
        let before = self.shown.len();
        self.shown.retain(|shown| shown.id != id);
        self.shown.len() != before
    }

    /// Copies `url` and confirms it with a toast. Every copy of the page address goes through here.
    pub(crate) fn copy_url(&mut self, tx: &mut Tx, url: &str) {
        tx.copy(url);
        self.show(
            tx,
            Toast::new("Copied address").icon(&icons::COPY).detail(url),
        );
    }

    /// Notes whether the pointer is over the stack. Leaving it lets the toasts whose time is up go.
    pub(crate) fn hover(&mut self, hovered: bool, clock: f64) {
        self.hovered = hovered;
        if !hovered {
            self.settle(clock);
        }
    }

    /// Notes whether keyboard focus is on a toast. Leaving lets the toasts whose time is up go.
    pub(crate) fn focus(&mut self, focused: bool, clock: f64) {
        self.focused = focused;
        if !focused {
            self.settle(clock);
        }
    }

    /// The pointer or keyboard focus is on the stack: it spreads out and its toasts stay up.
    pub(crate) fn held(&self) -> bool {
        self.hovered || self.focused
    }

    /// Drops the toasts whose time is up at `clock`, unless the stack is held. Returns
    /// whether any left.
    pub(crate) fn settle(&mut self, clock: f64) -> bool {
        let before = self.shown.len();
        let held = self.held();
        self.shown
            .retain(|shown| held || shown.expires.is_none_or(|expires| clock < expires));
        self.shown.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_notice_survives_timeout_and_newer_messages() {
        let mut toasts = Toasts::default();
        let mut tx = Tx::default();
        let id = toasts.show_with_id(&mut tx, Toast::new("CPU rendering").persistent());
        for _ in 0..MAX_VISIBLE {
            toasts.show(&mut tx, "Saved");
        }
        toasts.settle(ACTION_LIFETIME);
        assert_eq!(messages(&toasts), ["CPU rendering"]);
        assert!(toasts.dismiss(id));
        assert!(toasts.shown.is_empty());
    }

    fn messages(toasts: &Toasts) -> Vec<&str> {
        toasts
            .shown
            .iter()
            .map(|shown| shown.toast.message.as_str())
            .collect()
    }

    #[test]
    fn leaves_once_its_time_is_up() {
        let mut toasts = Toasts::default();
        toasts.show(&mut Tx::default(), "Copied address");
        assert!(!toasts.settle(LIFETIME - 0.1));
        assert_eq!(messages(&toasts), ["Copied address"]);
        assert!(toasts.settle(LIFETIME));
        assert!(toasts.shown.is_empty());
    }

    #[test]
    fn keeps_only_the_newest_visible() {
        let mut toasts = Toasts::default();
        let mut tx = Tx::default();
        for n in 0..=MAX_VISIBLE {
            toasts.show(&mut tx, format!("toast {n}"));
        }
        assert_eq!(toasts.shown.len(), MAX_VISIBLE);
        assert_eq!(toasts.shown[0].toast.message, "toast 1");
    }

    #[test]
    fn notices_push_out_notices_before_an_undo() {
        let mut toasts = Toasts::default();
        let mut tx = Tx::default();
        toasts.show(
            &mut tx,
            Toast::new("Closed folder").action("Undo", |_, _| {}),
        );
        for n in 0..MAX_VISIBLE {
            toasts.show(&mut tx, format!("toast {n}"));
        }
        assert_eq!(toasts.shown.len(), MAX_VISIBLE);
        assert_eq!(toasts.shown[0].toast.message, "Closed folder");
        assert_eq!(toasts.shown[1].toast.message, "toast 1");
    }

    #[test]
    fn hovered_stack_holds_its_toasts_until_the_pointer_leaves() {
        let mut toasts = Toasts::default();
        toasts.show(&mut Tx::default(), "Copied address");
        toasts.hover(true, LIFETIME * 2.0);
        assert!(!toasts.settle(LIFETIME * 2.0));
        assert_eq!(toasts.shown.len(), 1);
        toasts.hover(false, LIFETIME * 2.0);
        assert!(toasts.shown.is_empty());
    }

    #[test]
    fn dismisses_one_by_id() {
        let mut toasts = Toasts::default();
        let mut tx = Tx::default();
        toasts.show(&mut tx, "one");
        toasts.show(&mut tx, "two");
        let first = toasts.shown[0].id;
        assert!(toasts.dismiss(first));
        assert!(!toasts.dismiss(first));
        assert_eq!(messages(&toasts), ["two"]);
    }
}
