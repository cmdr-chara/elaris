// SPDX-License-Identifier: GPL-3.0-only

//! The card that page-driven prompts share, anchored to the top-left of the page: permission
//! requests and links that open another application.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, Icon, col, row, text};

use crate::ui::components::surface;
use crate::ui::components::widgets::block_pointer;
use crate::ui::theme::{self, Theme};

/// What leads a card's title.
#[derive(Clone, Copy)]
pub(super) enum Mark {
    None,
    /// A muted glyph beside the title.
    Glyph(&'static Icon),
    /// An accent glyph on a tile, for a request the user is asked to grant.
    Tile(&'static Icon),
}

pub(super) struct PromptCard<'a> {
    key: &'static str,
    label: &'static str,
    mark: Mark,
    title: String,
    detail: Option<String>,
    body: Vec<El>,
    theme: &'a Theme,
    origin: [f32; 2],
}

impl<'a> PromptCard<'a> {
    /// `key` identifies the card between builds and `label` names it for assistive technology;
    /// `origin` is where the page starts.
    pub(super) fn new(
        key: &'static str,
        label: &'static str,
        theme: &'a Theme,
        origin: [f32; 2],
    ) -> Self {
        Self {
            key,
            label,
            mark: Mark::None,
            title: String::new(),
            detail: None,
            body: Vec::new(),
            theme,
            origin,
        }
    }

    pub(super) fn mark(mut self, mark: Mark) -> Self {
        self.mark = mark;
        self
    }

    pub(super) fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// A muted line of explanation under the title.
    pub(super) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Content below the explanation, in order: options, fields, actions.
    pub(super) fn child(mut self, child: El) -> Self {
        self.body.push(child);
        self
    }

    pub(super) fn build(self) -> El {
        let theme = self.theme;
        let heading = text(self.title).font(type_::TITLE).color(theme.text).wrap();
        // The detail sits under the title, beside the mark, so the mark leads both lines.
        let mut words = col().grow(1.0).min_w(0.0).gap(space::S1).child(heading);
        if let Some(detail) = self.detail {
            words = words.child(
                text(detail)
                    .font(type_::LABEL)
                    .color(theme.text_muted)
                    .wrap(),
            );
        }
        let header = row().w_full().gap(space::S3);
        let header = match self.mark {
            Mark::None => header.child(words),
            Mark::Glyph(glyph) => header
                .child(elaris_ui::icon(glyph, theme::ICON).color(theme.text_muted))
                .child(words),
            Mark::Tile(glyph) => header
                .child(
                    col()
                        .center()
                        .w(theme::ICON_TILE)
                        .h(theme::ICON_TILE)
                        .radius(theme::FIND_RADIUS)
                        .fill(theme.overlay_control)
                        .child(elaris_ui::icon(glyph, theme::ICON).color(theme.accent)),
                )
                .child(words),
        };
        let card = surface::popover(
            block_pointer(col()),
            theme::FIND_RADIUS,
            theme.overlay_panel,
            theme,
        )
        .key(self.key)
        .absolute(
            self.origin[0] + theme::FIND_INSET,
            self.origin[1] + theme::FIND_INSET,
        )
        .w(theme::FIND_WIDTH)
        .max_w(theme::FIND_WIDTH)
        .px(theme::PROMPT_PADDING)
        .py(theme::PROMPT_PADDING)
        .gap(space::S3)
        .role("group")
        .label(self.label)
        .child(header);
        self.body.into_iter().fold(card, El::child)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elaris_ui::{Env, Runtime, el};

    #[test]
    fn card_contains_its_children() {
        let mut rt = Runtime::new(
            (),
            |_: &(), _| {
                let theme = theme::for_settings(&Default::default(), true);
                let theme: &'static Theme = Box::leak(Box::new(theme));
                let card = PromptCard::new("card", "Card", theme, [0.0, 0.0])
                    .mark(Mark::Tile(&crate::ui::icons::PASSKEY))
                    .title("Sign in to www.passkeys.io")
                    .detail("Scan this code with your phone's camera, or connect your security key and touch it.")
                    .child(el().key("qr").w(184.0).h(184.0))
                    .child(el().key("btn").w_full().h(28.0))
                    .build();
                el().child(card)
            },
            (800.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let card = rt.presented("card").unwrap().0;
        let qr = rt.presented("qr").unwrap().0;
        let btn = rt.presented("btn").unwrap().0;
        assert!(qr[1] + qr[3] <= card[1] + card[3]);
        assert!(btn[1] + btn[3] <= card[1] + card[3]);
        assert!(qr[0] + qr[2] <= card[0] + card[2]);
    }

    #[test]
    fn card_takes_clicks_instead_of_the_page_behind_it() {
        use elaris_ui::Pick;
        let mut rt = Runtime::new(
            (),
            |_: &(), _| {
                let theme = theme::for_settings(&Default::default(), true);
                let theme: &'static Theme = Box::leak(Box::new(theme));
                let card = PromptCard::new("card", "Card", theme, [0.0, 0.0])
                    .title("Allow notifications?")
                    .build();
                el().child(el().key("page").w_full().h_full().on_press(|_: &mut ()| {}))
                    .child(card)
            },
            (800.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let [x, y, w, h] = rt.presented("card").unwrap().0;
        let picked = rt
            .element_at_with(x + w - 2.0, y + h - 2.0, Pick::new().interactive(true))
            .and_then(|picked| picked.key().map(str::to_owned));
        assert_eq!(picked.as_deref(), Some("card"));
    }
}
