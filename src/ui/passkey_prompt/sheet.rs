// SPDX-License-Identifier: GPL-3.0-only

//! The sheet a passkey step is drawn on: centred over the page on a dimmed backdrop, naming the
//! site, with what the step shows and asks below. It scales in on a spring and out without one.

use elaris_ui::tok::{space, type_};
use elaris_ui::{Align, El, KeyEvent, MotionIntent, Transition, Tx, col, el, row, text};
use elaris_ui_kit::Kit;

use crate::app::AppState;
use crate::ui::components::widgets::block_pointer;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

pub(super) struct Sheet<'a> {
    theme: &'a Theme,
    site: &'a str,
    title: String,
    detail: Option<(String, bool)>,
    hero: Option<El>,
    body: Vec<El>,
}

impl<'a> Sheet<'a> {
    pub(super) fn new(theme: &'a Theme, site: &'a str, title: impl Into<String>) -> Self {
        Self {
            theme,
            site,
            title: title.into(),
            detail: None,
            hero: None,
            body: Vec::new(),
        }
    }

    /// A line under the title saying what to do.
    pub(super) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some((detail.into(), false));
        self
    }

    /// A line under the title about something the user has to fix first.
    pub(super) fn warning(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some((detail.into(), true));
        self
    }

    /// What the step shows above its words: a QR code, the ring, a security key.
    pub(super) fn hero(mut self, hero: El) -> Self {
        self.hero = Some(hero);
        self
    }

    /// Content below the words, in order: options, fields, actions.
    pub(super) fn child(mut self, child: El) -> Self {
        self.body.push(child);
        self
    }

    /// The backdrop and the sheet over what starts at `origin`, as two layers: the backdrop fades
    /// while the sheet scales. With a `scope`, the sheet blocks only the container of that key.
    pub(super) fn build(
        self,
        kit: &Kit,
        origin: [f32; 2],
        scope: Option<&str>,
        on_key: impl Fn(&mut AppState, &KeyEvent, &mut Tx) -> bool + 'static,
    ) -> [El; 2] {
        let theme = self.theme;
        let over_page = |e: El| e.pin(Some(origin[0]), Some(origin[1]), Some(0.0), Some(0.0));
        let backdrop = block_pointer(over_page(el()))
            .key("passkey-backdrop")
            .fill(kit.c.scrim)
            .transition(Transition::opacity().springs(theme::PASSKEY_SHEET_SPRINGS))
            .a11y_hidden();

        let site = row()
            .gap(space::S1)
            .items_center()
            .child(elaris_ui::icon(&icons::PASSKEY, theme::ICON).color(theme.text_muted))
            .child(
                text(self.site)
                    .font(type_::LABEL)
                    .color(theme.text_muted)
                    .truncate(),
            );
        let mut words = col().w_full().items_center().gap(space::S1).child(
            text(self.title)
                .font(theme::PASSKEY_SITE_FONT)
                .color(theme.text)
                .align(Align::Center)
                .wrap()
                .w_full(),
        );
        if let Some((detail, warns)) = self.detail {
            // Keyed by what it says, so a new instruction cross-fades in rather than snapping.
            words = words.child(
                text(detail.clone())
                    .key(format!("passkey-detail-{detail}"))
                    .font(type_::BODY)
                    .color(if warns {
                        theme.danger
                    } else {
                        theme.text_muted
                    })
                    .align(Align::Center)
                    .wrap()
                    .w_full()
                    .transition(Transition::opacity().springs(theme::PASSKEY_STAGE_SPRINGS))
                    .enter_delay(theme::PASSKEY_STAGE_ENTER_DELAY),
            );
        }
        // The content clips to the sheet's corners, since what a step takes away fades where it
        // was, which can be past the sheet's new edge. The surface around it keeps its shadow.
        let mut content = col()
            .key("passkey-content")
            .w_full()
            .padding(theme::PASSKEY_SHEET_PADDING)
            .gap(theme::PASSKEY_SHEET_GAP)
            .items_center()
            .clip_rounded(theme::DIALOG_RADIUS)
            // In a page too short for it, the sheet keeps inside and its content scrolls.
            .shrink()
            .min_h(0.0)
            .scroll(elaris_ui::ScrollSpec::default())
            .child(site);
        if let Some(hero) = self.hero {
            content = content.child(hero);
        }
        content = self.body.into_iter().fold(content.child(words), El::child);
        let surface = col()
            .key("passkey-sheet")
            .role("dialog")
            .label(format!("Passkey for {}", self.site))
            .w(theme::PASSKEY_SHEET_WIDTH)
            .max_w(theme::PASSKEY_SHEET_WIDTH)
            .shrink()
            .min_h(0.0)
            .radius(theme::DIALOG_RADIUS)
            .continuous_corners()
            .fill(theme.overlay_panel)
            .border(theme::OMNIBOX_BORDER_WIDTH, theme.overlay_border)
            .token_motion(theme::PASSKEY_STAGE_MOTION)
            .child(content);
        let sheet = block_pointer(kit.elevate(surface, &kit.elevation.overlay)).modal_trap();
        let sheet = match scope {
            Some(host) => sheet.modal_scope(host),
            None => sheet,
        };
        let sheet = sheet.on_key_preview(on_key);
        let layer = over_page(col())
            .key("passkey-layer")
            .center()
            .padding(theme::PASSKEY_SHEET_PADDING)
            .child(sheet)
            .transition(
                Transition::scale(theme::PASSKEY_SHEET_SCALE).springs(theme::PASSKEY_SHEET_SPRINGS),
            )
            .motion_intent(MotionIntent::OVERSHOOT);
        [backdrop, layer]
    }
}
