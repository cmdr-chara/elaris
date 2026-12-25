// SPDX-License-Identifier: GPL-3.0-only

//! Browser-owned prompts. Only the native registry can issue a token for an install or permission.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, ScrollSpec, col, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Dialog};

use crate::app::AppState;
use crate::tab::Tab;
use crate::ui::theme::{self, Theme};

pub(super) fn dialog(
    tab: &Tab,
    prompt: &elaris::ladybird::ExtensionPrompt,
    theme: &Theme,
    scope: Option<&str>,
    layer: &mut Vec<El>,
) {
    use elaris::ladybird::ExtensionPromptKind;
    let (title, action) = match prompt.kind {
        ExtensionPromptKind::Install => ("Install extension?", "Install"),
        ExtensionPromptKind::Permission => ("Extension permissions", "Allow"),
        ExtensionPromptKind::Notice => ("Extensions", "OK"),
    };
    let id = tab.id();
    let visit = tab.extension_review.as_ref().map(|review| review.visit);
    let token = prompt.token;
    let respond = move |accepted| {
        move |state: &mut AppState| {
            if state.browser.page(id).is_some_and(|page| {
                page.extension_review.as_ref().map(|review| review.visit) == visit
            }) {
                state.answer_extension_prompt(id, token, accepted);
            }
        }
    };
    let kit = theme.dialog_kit();
    let mut actions = row().w_full().justify_end().gap(space::S2);
    if prompt.kind != ExtensionPromptKind::Notice {
        actions = actions.child(
            Button::new("Cancel")
                .on_press(respond(false))
                .build(&kit)
                .autofocus(),
        );
    }
    let dialog = Dialog::new(format!("extension-{}-{visit:?}-{token}", id.raw()), title);
    let dialog = match scope {
        Some(host) => dialog.scope(host),
        None => dialog,
    };
    dialog
        .open(true)
        .fit()
        .width(440.0)
        .click_outside(false)
        .on_close(respond(false))
        .child(
            col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .px(theme::DIALOG_INSET)
                .pb(theme::DIALOG_INSET)
                .gap(space::S3)
                .child(
                    col()
                        .w_full()
                        .shrink()
                        .min_h(0.0)
                        .scroll(ScrollSpec::default())
                        .gap(space::S3)
                        .children(parse(&prompt.message).iter().map(|block| block.view(theme))),
                )
                .child(
                    actions.child(
                        Button::new(action)
                            .variant(ButtonVariant::Submit)
                            .on_press(respond(true))
                            .build(&kit),
                    ),
                ),
        )
        .build(&kit, layer);
}

/// One paragraph of a prompt's message, which the bridge joins with blank lines.
#[derive(Debug, PartialEq, Eq)]
enum Block {
    /// What the prompt is about, with a line under it if there is one.
    Subject(String, Option<String>),
    /// A line that leads into what follows.
    Intro(String),
    /// A heading and what it covers.
    Group(String, Vec<String>),
    /// A closing remark.
    Notice(String),
}

fn parse(message: &str) -> Vec<Block> {
    let paragraphs: Vec<&str> = message.split("\n\n").collect();
    let last = paragraphs.len().saturating_sub(1);
    paragraphs
        .iter()
        .enumerate()
        .map(|(at, paragraph)| {
            let mut lines = paragraph.lines();
            let first = lines.next().unwrap_or_default().to_owned();
            let rest: Vec<&str> = lines.collect();
            let items: Vec<String> = rest
                .iter()
                .filter_map(|line| line.strip_prefix("\u{2022} "))
                .map(str::to_owned)
                .collect();
            if !items.is_empty() {
                Block::Group(first, items)
            } else if at == 0 {
                Block::Subject(first, rest.first().map(|line| (*line).to_owned()))
            } else if at == last && paragraphs.len() > 2 {
                Block::Notice(paragraph.to_string())
            } else {
                Block::Intro(paragraph.to_string())
            }
        })
        .collect()
}

impl Block {
    fn view(&self, theme: &Theme) -> El {
        match self {
            Self::Subject(title, detail) => col()
                .w_full()
                .gap(space::S1)
                .child(text(title).font(type_::LABEL).color(theme.text).wrap())
                .children(
                    detail
                        .iter()
                        .map(|line| text(line).font(type_::BODY).color(theme.text_muted).wrap()),
                ),
            Self::Intro(line) => text(line).font(type_::BODY).color(theme.text).wrap(),
            Self::Group(heading, items) => col()
                .w_full()
                .gap(space::S1)
                .child(
                    text(heading)
                        .font(type_::LABEL)
                        .color(theme.text_muted)
                        .wrap(),
                )
                .children(items.iter().map(|item| {
                    row()
                        .w_full()
                        .gap(space::S2)
                        .child(text("\u{2022}").font(type_::BODY).color(theme.text_muted))
                        .child(
                            col()
                                .grow(1.0)
                                .child(text(item).font(type_::BODY).color(theme.text).wrap()),
                        )
                })),
            Self::Notice(line) => text(line).font(type_::BODY).color(theme.text_muted).wrap(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_install_prompt_is_split_into_its_parts() {
        let message = "Add \u{201c}uBlock\u{201d}?\nVersion 1.7\n\nIt can:\n\nWebsites\n\u{2022} Read\n\u{2022} Change\n\nOther\n\u{2022} Menus\n\nCan\u{2019}t verify.";
        assert_eq!(
            parse(message),
            vec![
                Block::Subject(
                    "Add \u{201c}uBlock\u{201d}?".into(),
                    Some("Version 1.7".into())
                ),
                Block::Intro("It can:".into()),
                Block::Group("Websites".into(), vec!["Read".into(), "Change".into()]),
                Block::Group("Other".into(), vec!["Menus".into()]),
                Block::Notice("Can\u{2019}t verify.".into()),
            ]
        );
    }

    #[test]
    fn a_notice_prompt_keeps_its_text_as_one_intro() {
        assert_eq!(
            parse("Extensions\n\nNothing to do."),
            vec![
                Block::Subject("Extensions".into(), None),
                Block::Intro("Nothing to do.".into()),
            ]
        );
    }
}
