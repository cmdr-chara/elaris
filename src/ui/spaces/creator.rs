// SPDX-License-Identifier: GPL-3.0-only

//! The page that makes a space: it covers the sidebar, tinted the colour being chosen, with the
//! space's name and icon, the profile it lives in, its theme and the search engine it uses.
//! Pulling past the last space opens it, and so does "New Space" in the dock's menu.

use elaris_ui::tok::{space, type_};
use elaris_ui::{Align, El, Transition, col, el, icon, row, text};
use elaris_ui_kit::ButtonVariant;

use super::fields;
use crate::app::AppState;
use crate::ui::components::{controls, identity, widgets};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

const KEY: &str = "space-creator";

/// The page over the sidebar, while a space is being made.
pub(in crate::ui) fn view(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) -> Option<El> {
    let editor = state
        .spaces_ui
        .editor
        .as_ref()
        .filter(|_| state.making_space())?;
    let reduced = state.reduced_motion();
    let spaces = state.browser.spaces();
    let preview = fields::preview(editor, spaces.next_id()?);
    let look = super::look_of(&preview, spaces.len());
    let accent = theme::accent_color(look.accent);
    let ready = !editor.name.text.trim().is_empty();
    // What a row inside a card has: the sidebar less the page's and the card's padding.
    let room = state.sidebar.width
        - 2.0 * (theme::SPACE_CREATOR_PADDING + theme::SPACE_CREATOR_ROW_PADDING);

    let field = widgets::field_frame(theme, fields::name(theme, editor));
    let badge = el()
        .key("space-creator-look")
        .role("button")
        .label("Choose an icon and colour")
        .help("Choose an icon and colour")
        .focusable(true)
        .size(theme::SPACE_CREATOR_BADGE, theme::SPACE_CREATOR_BADGE)
        .radius(theme::SPACE_CREATOR_ROW_RADIUS)
        .fill(accent.alpha(theme::SPACE_TINT_TOP))
        .border(1.0, accent.alpha(theme::SPACE_DIM_OPACITY))
        .center()
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .hover(theme.hover)
        .press(theme.press)
        .on_press(AppState::toggle_space_look)
        .child(icon(look.icon.unwrap_or(&icons::PLUS), theme::ICON).color(theme.text));
    let name_row = row()
        .w_full()
        .center_y()
        .gap(space::S2)
        .child(badge)
        .child(col().grow(1.0).min_w(0.0).child(field));

    let profile = state
        .window_profile_info()
        .map_or("Default", |profile| profile.name.as_str());
    let profile_row = card(theme).child(
        row()
            .w_full()
            .center_y()
            .gap(space::S2)
            .child(icon(&icons::PERSON, theme::ICON).color(theme.text_muted))
            .child(title("Profile", theme))
            .child(el().grow(1.0))
            .child(chip(profile, theme))
            .child(info(
                "Spaces in a window share its profile's cookies and sign-ins. \
                     Make another profile to keep sites apart.",
                theme,
            )),
    );

    let theme_row = {
        let open = editor.look_open;
        let header = row()
            .key("space-creator-look")
            .role("button")
            .label("Colour and icon")
            .focusable(true)
            .w_full()
            .h(theme::SPACE_CREATOR_ROW_HEIGHT)
            .center_y()
            .gap(space::S2)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .on_press(AppState::toggle_space_look)
            .child(icon(&icons::PALETTE, theme::ICON).color(theme::accent_color(look.accent)))
            .child(title("Colour & icon", theme))
            .child(el().grow(1.0))
            .child(
                icon(
                    if open {
                        &icons::CHEVRON_UP
                    } else {
                        &icons::CHEVRON_DOWN
                    },
                    theme::ICON,
                )
                .color(theme.text_muted),
            );
        let mut card = card(theme).child(header);
        if open {
            card = card.child(fields::appearance(
                &preview.name,
                &look,
                theme,
                reduced,
                Some(room),
            ));
        }
        card
    };

    let appearance_row = card(theme)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(icon(&icons::PALETTE, theme::ICON).color(theme.text_muted))
                .child(title("Theme", theme))
                .child(el().grow(1.0))
                .child(info(
                    "How the window looks while this space is open. Default follows the \
                     window\u{2019}s theme; write your own in theme.toml.",
                    theme,
                )),
        )
        .child(fields::theme_picker(state, theme));

    let engine_row = card(theme)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(icon(&icons::SEARCH, theme::ICON).color(theme.text_muted))
                .child(title("Search engine", theme))
                .child(el().grow(1.0))
                .child(info(
                    "Searches typed in the address bar while this space is open use this engine.",
                    theme,
                )),
        )
        .child(fields::engine_picker(state, theme, room, false, overlays));

    let create = controls::editor_submit("Create Space")
        .on_press_tx(AppState::save_space_editor)
        .build(&theme.kit(theme.window))
        .key("space-save")
        .w_full()
        .opacity(if ready { 1.0 } else { theme.disabled_opacity });
    let cancel = controls::editor_cancel()
        .variant(ButtonVariant::Ghost)
        .on_press(AppState::close_space_editor)
        .build(&theme.kit(theme.window))
        .key("space-cancel")
        .w_full();

    let page = col()
        .key(KEY)
        .role("dialog")
        .label("Create a Space")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .px(theme::SPACE_CREATOR_PADDING - space::S1)
        .pt(theme::HEADER_HEIGHT + theme::SPACE_CREATOR_PADDING)
        // The sidebar's bottom row stays below it, with the dock still in reach.
        .pb(theme::ICON_BUTTON + 2.0 * theme::SIDEBAR_FOOT_PADDING + theme::SPACE_CREATOR_GAP)
        .gap(theme::SPACE_CREATOR_GAP)
        .on_escape(|state: &mut AppState, _| state.dismiss_space_editor())
        .transition(if reduced {
            Transition::opacity()
        } else {
            Transition::asymmetric(
                Transition::offset(theme::SPACE_CREATOR_ARRIVAL, 0.0)
                    .combined(Transition::opacity()),
                Transition::opacity(),
            )
        });
    // On a short window the sections scroll, with the buttons kept in reach below them.
    let sections = col()
        .key("space-creator-sections")
        .px(space::S1)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(theme::SPACE_CREATOR_GAP)
        .scroll(elaris_ui::ScrollSpec {
            stick_bottom: false,
        })
        .child(cards(theme, preview.id, &look))
        .child(
            text("Create a Space")
                .role("heading")
                .font(theme::SPACE_CREATOR_TITLE)
                .color(theme.text)
                .align(Align::Center)
                .w_full(),
        )
        .child(name_row)
        .child(theme_row)
        .child(appearance_row)
        .child(engine_row)
        .child(profile_row);
    let actions = col()
        .w_full()
        .px(space::S1)
        .gap(space::S1)
        .child(create)
        .child(cancel);
    Some(page.child(sections).child(actions))
}

/// Three cards fanned out, as the page's emblem.
fn cards(theme: &Theme, id: elaris_session::spaces::SpaceId, look: &identity::Resolved) -> El {
    let accent = theme::accent_color(look.accent);
    let card = |at: usize, glyph: &'static elaris_ui::Icon| {
        let lift = if at == 1 {
            -theme::SPACE_CREATOR_LIFT
        } else {
            0.0
        };
        let turn = (at as f32 - 1.0) * theme::SPACE_CREATOR_FAN;
        el().key(format!("space-creator-card-{at}"))
            .absolute(
                at as f32 * theme::SPACE_CREATOR_CARD_STEP,
                theme::SPACE_CREATOR_LIFT + lift,
            )
            .size(theme::SPACE_CREATOR_CARD_W, theme::SPACE_CREATOR_CARD_H)
            .radius(theme::SPACE_CREATOR_CARD_RADIUS)
            .fill(if at == 1 {
                theme.text.mix(accent, theme::SPACE_TINT_TOP)
            } else {
                theme.text
            })
            .shadow(
                theme::SPACE_EDGE_SHADOW_Y,
                theme::SPACE_EDGE_SHADOW_BLUR,
                theme.overlay_shadow,
            )
            .rotate(turn)
            .center()
            .child(icon(glyph, theme::SPACE_CREATOR_CARD_GLYPH).color(theme.window))
    };
    let width = 2.0 * theme::SPACE_CREATOR_CARD_STEP + theme::SPACE_CREATOR_CARD_W;
    let height = theme::SPACE_CREATOR_CARD_H + theme::SPACE_CREATOR_LIFT * 2.0;
    row().w_full().justify_center().child(
        el().w(width)
            .h(height)
            .inert()
            .a11y_hidden()
            .child(card(0, &icons::FOLDER))
            .child(card(2, &icons::STAR))
            .child(
                card(1, look.icon.unwrap_or(&icons::PERSON))
                    .matched(crate::ui::sidebar::spaces::creation_match(id)),
            ),
    )
}

/// A rounded well that groups one setting's controls.
fn card(theme: &Theme) -> El {
    col()
        .w_full()
        .px(theme::SPACE_CREATOR_ROW_PADDING)
        .py(theme::SPACE_CREATOR_ROW_PADDING / 2.0)
        .gap(space::S2)
        .radius(theme::SPACE_CREATOR_ROW_RADIUS)
        .fill(theme.hover)
}

fn title(label: &'static str, theme: &Theme) -> El {
    text(label).font(type_::TITLE).color(theme.text)
}

/// The profile's name in a pill, as a read-only value.
fn chip(label: &str, theme: &Theme) -> El {
    row()
        .px(space::S2)
        .h(theme::SPACE_CREATOR_CHIP_HEIGHT)
        .center_y()
        .gap(space::S1)
        .radius(theme::SPACE_CREATOR_CHIP_HEIGHT / 2.0)
        .fill(theme.press)
        .shrink()
        .min_w(0.0)
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(theme.text)
                .truncate(),
        )
}

/// A small "i" whose help explains the setting beside it.
fn info(help: &'static str, theme: &Theme) -> El {
    el().role("img")
        .label(help)
        .help(help)
        .child(icon(&icons::INFO, theme::ICON).color(theme.text_muted))
}
