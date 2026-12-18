// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::tok::type_;
use elaris_ui::{Align, El, Side, col, row, text};

use super::Apply;
use super::surface::{Anchored, dismissal, reveal, surface};
use crate::app::AppState;
use crate::ui::theme::{self, Theme};

/// A popover: a panel beside its trigger with a title and a body. The title and body rise in
/// one after the other, as menu rows do.
pub(crate) struct Popover {
    key: String,
    trigger: Option<El>,
    at: Option<([f32; 4], f32)>,
    return_to: Option<String>,
    title: Option<String>,
    label: Option<String>,
    body: Option<El>,
    open: bool,
    side: Side,
    align: Align,
    dismiss: Option<(El, Apply)>,
}

impl Popover {
    pub(crate) fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            trigger: None,
            at: None,
            return_to: None,
            title: None,
            label: None,
            body: None,
            open: false,
            side: Side::Bottom,
            align: Align::Start,
            dismiss: None,
        }
    }

    pub(crate) fn trigger(mut self, trigger: El) -> Self {
        self.trigger = Some(trigger);
        self
    }

    /// Opens at a window point, such as where a context menu was, rather than beside a trigger,
    /// and hands focus to the control keyed `return_to` when it closes.
    pub(crate) fn at(self, x: f32, y: f32, return_to: impl Into<String>) -> Self {
        self.beside([x, y, 0.0, 0.0], 0.0, return_to)
    }

    /// Opens beside a window rect `[x, y, w, h]`, `gap` away on the [`Popover::placement`]
    /// side, and hands focus to the control keyed `return_to` when it closes.
    pub(crate) fn beside(mut self, rect: [f32; 4], gap: f32, return_to: impl Into<String>) -> Self {
        self.at = Some((rect, gap));
        self.return_to = Some(return_to.into());
        self
    }

    pub(crate) fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Names a popover that has no title for assistive technology.
    pub(crate) fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub(crate) fn child(mut self, body: El) -> Self {
        self.body = Some(body);
        self
    }

    pub(crate) fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub(crate) fn placement(mut self, side: Side, align: Align) -> Self {
        self.side = side;
        self.align = align;
        self
    }

    pub(crate) fn on_close<S: 'static>(mut self, close: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.dismiss = Some(dismissal(&self.key, close));
        self
    }

    /// [`Popover::on_close`] whose Escape also closes it once focus has left it, as a menu's does.
    pub(crate) fn on_close_anywhere<S: 'static>(
        self,
        close: impl Fn(&mut S) + Clone + 'static,
    ) -> Self {
        let mut popover = self.on_close(close.clone());
        if let Some((scrim, inside)) = popover.dismiss.take() {
            let anywhere: Apply =
                Box::new(move |panel| inside(panel).on_escape(move |state, _| close(state)));
            popover.dismiss = Some((scrim, anywhere));
        }
        popover
    }

    pub(crate) fn build(mut self, state: &AppState, theme: &Theme, layer: &mut Vec<El>) -> El {
        let reduced = state.reduced_motion();
        let stagger = theme::OVERLAY_ROW_STAGGER;
        let title = self.title.take();
        let label = self.label.take();
        let body = self.body.take();
        let key = self.key.clone();
        let side = self.side;
        let anchored = Anchored {
            key: self.key.clone(),
            trigger: self.trigger.take(),
            open: self.open,
            at: self.at,
            side: self.side,
            align: self.align,
            dismiss: self.dismiss.take(),
            return_to: self.return_to.take(),
        };
        anchored.attach(layer, |origin| {
            let mut content = col()
                .key("content")
                .items_stretch()
                .gap(theme::MENU_SEPARATOR_GAP);
            if let Some(title) = title {
                content = content.child(
                    row()
                        .key("title")
                        .h(theme::MENU_ROW_HEIGHT)
                        .px(theme::MENU_ROW_PADDING)
                        .center_y()
                        .enter_delay(if reduced || side != Side::Top {
                            0.0
                        } else {
                            stagger
                        })
                        .transition(theme::overlay_row_transition(reduced, side))
                        .animated_changes()
                        .child(
                            text(title)
                                .font(type_::TITLE)
                                .color(theme.text)
                                .wrap()
                                .role("heading"),
                        ),
                );
            }
            if let Some(body) = body {
                content = content.child(
                    col()
                        .key("body")
                        .px(theme::MENU_ROW_PADDING)
                        .enter_delay(if reduced || side == Side::Top {
                            0.0
                        } else {
                            stagger
                        })
                        .transition(theme::overlay_row_transition(reduced, side))
                        .animated_changes()
                        .child(body),
                );
            }
            let panel = surface(
                &key,
                "dialog",
                theme::MENU_MIN_WIDTH,
                reveal(reduced, origin),
                theme.overlay_panel,
                theme,
                content,
            );
            match label {
                Some(label) => panel.label(label),
                None => panel,
            }
        })
    }
}
