// SPDX-License-Identifier: GPL-3.0-only

//! Building blocks shared by native pages: categories, sections, grouped rows and inline states.
//!
//! Pages compose these instead of styling their own surfaces, so every page keeps the same
//! edges, spacing and type. All measurements come from the `PAGE_*` tokens in the theme.

use elaris_ui::tok::{space, type_};
use elaris_ui::{
    Align, El, GrowthSpec, Icon, Key, ScrollSpec, TextEdit, Tx, col, el, icon, row, text,
    text_input,
};
use elaris_ui_kit::{Kit, ScrollBar};

use crate::app::AppState;
use crate::ui::theme::{self, Theme};

use crate::ui::components::rule::hairline;
use crate::ui::internal::PageContext;

pub(crate) fn preview_choice(
    theme: &Theme,
    key: String,
    label: &str,
    selected: bool,
    (index, count): (usize, usize),
    preview: El,
) -> El {
    let tick = selected.then(|| {
        el().size(theme::ICON, theme::ICON)
            .radius(theme::ICON / 2.0)
            .fill(theme.accent)
            .center()
            .child(
                icon(&crate::ui::icons::CHECK, theme::ICON - space::S1)
                    .color(elaris_ui::Color::WHITE),
            )
            .a11y_hidden()
    });
    let radius = theme::FIELD_RADIUS + theme::SELECTED_BORDER;
    let frame = col()
        .key("frame")
        .w_full()
        .radius(radius)
        .continuous_corners()
        .padding(theme::SELECTED_BORDER)
        .border(
            theme::SELECTED_BORDER,
            if selected {
                theme.accent
            } else {
                elaris_ui::Color::TRANSPARENT
            },
        )
        .child(preview);
    col()
        .key(key)
        .role("radio")
        .label(label)
        .checked(selected)
        .position_in_set(index + 1, count)
        .focusable(true)
        .focus_selected(selected)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .radius(radius)
        .hover(theme.hover)
        .press(theme.press)
        .gap(space::S1)
        .child(frame)
        .child(
            row().w_full().center().gap(space::S1).children(tick).child(
                text(label)
                    .font(type_::LABEL)
                    .color(if selected {
                        theme.text
                    } else {
                        theme.text_muted
                    })
                    .shrink()
                    .min_w(0.0)
                    .single_line()
                    .truncate()
                    .a11y_hidden(),
            ),
        )
}

/// Makes a floating panel take the clicks that land on it. Elements only catch the pointer
/// through a handler, so without one a click on a popover's padding or text would fall through
/// to the web page behind it.
pub(crate) fn block_pointer(panel: El) -> El {
    panel.on_background_press(|_: &mut AppState| {})
}

/// A titled block of a native page: a heading above its grouped content.
pub(crate) fn section(key: impl Into<String>, title: &str, theme: &Theme, content: El) -> El {
    col()
        .key(key)
        .w_full()
        .gap(theme::PAGE_SECTION_TITLE_GAP)
        .child(
            text(title)
                .font(theme::PAGE_SECTION_TITLE)
                .color(theme.text)
                .role("heading")
                .px(theme::PAGE_GROUP_PADDING),
        )
        .child(content)
}

/// The rounded surface that groups a native page's rows.
pub(crate) fn group(theme: &Theme) -> El {
    surface(theme).clip_rounded(theme::PAGE_GROUP_RADIUS)
}

/// A [`group`]'s rounded surface without its clip, for content that flies out of it, such as a
/// matched element returning from a dialog.
pub(crate) fn surface(theme: &Theme) -> El {
    col()
        .w_full()
        .fill(theme.settings_surface)
        .radius(theme::PAGE_GROUP_RADIUS)
        .continuous_corners()
}

/// A [`group`] of padded rows divided by inset hairlines. The group's height eases as rows come
/// and go, so a row that a setting shows or hides resizes the surface around it.
pub(crate) fn rows(theme: &Theme, rows: impl IntoIterator<Item = El>) -> El {
    group(theme)
        .growth(GrowthSpec::default())
        .children(padded_rows(theme, rows))
}

/// The padded rows and hairlines between them that [`rows`] holds, for a group built another way.
pub(crate) fn padded_rows(theme: &Theme, rows: impl IntoIterator<Item = El>) -> Vec<El> {
    let mut out = Vec::new();
    for (index, content) in rows.into_iter().enumerate() {
        if index > 0 {
            out.push(separator(theme));
        }
        out.push(
            col()
                .w_full()
                .min_h(theme::PAGE_ROW_MIN_HEIGHT)
                .justify_center()
                .px(theme::PAGE_GROUP_PADDING)
                .py(theme::PAGE_ROW_PADDING)
                .child(content),
        );
    }
    out
}

/// A hairline between rows of a [`group`], inset to line up with the rows' content.
pub(crate) fn separator(theme: &Theme) -> El {
    el().w_full()
        .h(1.0)
        .px(theme::PAGE_GROUP_PADDING)
        .child(hairline(theme.separator))
}

/// A labelled control: title and wrapping description, with the control trailing.
pub(crate) fn setting(cx: &PageContext, title: &str, description: &str, control: El) -> El {
    setting_with(cx, title, row_description(description, cx.theme), control)
}

fn row_description(description: &str, theme: &Theme) -> El {
    text(description)
        .font(type_::BODY)
        .color(theme.text_muted)
        .wrap()
}

pub(crate) fn inline_preference(
    cx: &PageContext,
    title: &str,
    description: &str,
    control: El,
) -> El {
    inline_setting(
        cx,
        setting_copy(cx, title, row_description(description, cx.theme)),
        control,
    )
}

/// Switches stay beside their labels even in narrow panes.
pub(crate) fn switch_setting(cx: &PageContext, title: &str, description: &str, switch: El) -> El {
    if description.is_empty() {
        let copy = row_title(title, cx.theme).grow(1.0).min_w(0.0).wrap();
        inline_setting(cx, copy, switch)
    } else {
        inline_preference(cx, title, description, switch.description(description))
    }
}

pub(crate) fn inline_setting(cx: &PageContext, copy: El, control: El) -> El {
    row()
        .w_full()
        .gap(if cx.compact {
            space::S2
        } else {
            theme::PAGE_ROW_GAP
        })
        .justify_between()
        .center_y()
        .child(copy)
        .child(control)
}

fn setting_copy(cx: &PageContext, title: &str, detail: El) -> El {
    col()
        .key("setting-copy")
        .grow(1.0)
        .min_w(0.0)
        .gap(theme::PAGE_ROW_COPY_GAP)
        .child(row_title(title, cx.theme).wrap())
        .child(detail)
}

/// A [`setting`] whose secondary line is custom, such as a truncated path.
///
/// In a compact pane the control drops under the copy, on the same leading edge.
pub(crate) fn setting_with(cx: &PageContext, title: &str, detail: El, control: El) -> El {
    let copy = setting_copy(cx, title, detail);
    if cx.compact {
        col()
            .w_full()
            .gap(theme::PAGE_ROW_PADDING)
            .child(copy)
            .child(row().w_full().child(control.shrink().min_w(0.0)))
    } else {
        inline_setting(cx, copy, control)
    }
}

pub(crate) fn row_title(title: &str, theme: &Theme) -> El {
    text(title).font(theme::PAGE_ROW_TITLE).color(theme.text)
}

pub(crate) fn stacked_copy(title: El, detail: impl Into<String>, theme: &Theme) -> El {
    col().min_w(0.0).gap(space::S1 / 2.0).child(title).child(
        text(detail)
            .font(type_::LABEL)
            .color(theme.text_muted)
            .single_line()
            .truncate()
            .shrink(),
    )
}

pub(crate) fn editor(
    theme: &Theme,
    input: &TextEdit,
    key: &str,
    label: &str,
    placeholder: &str,
    edit: impl Fn(&mut AppState) -> &mut TextEdit + 'static,
) -> El {
    text_input(input, type_::BODY)
        .key(key)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .placeholder(placeholder, theme.text_muted)
        .label(label)
        .on_edit(edit)
}

/// Search pages own their navigation and filtering. The field owns labelling,
/// keyboard focus and the clear affordance.
pub(crate) fn search_editor(
    theme: &Theme,
    input: &TextEdit,
    key: &str,
    label: &str,
    edit: fn(&mut AppState) -> &mut TextEdit,
) -> El {
    editor(theme, input, key, label, label, edit)
}

pub(crate) fn search_field(
    theme: &Theme,
    field: El,
    key: &'static str,
    clear_key: &str,
    populated: bool,
    clear: fn(&mut AppState, &mut Tx),
) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .h(theme::FIELD_HEIGHT)
        .center_y()
        .gap(space::S2)
        .px(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .continuous_corners()
        .fill(theme.overlay_control)
        .focus_within_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .child(
            icon(&crate::ui::icons::SEARCH, theme::ICON)
                .color(theme.icon)
                .a11y_hidden(),
        )
        .child(field)
        .children(populated.then(|| {
            super::controls::icon_button_style(
                clear_key,
                "Clear search",
                &crate::ui::icons::CLOSE,
                theme::CLOSE_BUTTON,
                theme,
            )
            .role("button")
            .focusable(true)
            .on_press_tx(move |state: &mut AppState, tx| {
                clear(state, tx);
                tx.focus(key, true);
            })
        }))
}

/// A single-line text field filling its row. `edit` finds its text in the state; Return runs
/// `submit`.
pub(crate) fn text_field(
    theme: &Theme,
    input: &TextEdit,
    key: &str,
    label: &str,
    placeholder: &str,
    edit: fn(&mut AppState) -> &mut TextEdit,
    submit: fn(&mut AppState, &mut Tx),
) -> El {
    let field = editor(theme, input, key, label, placeholder, edit).on_input_key(
        move |state: &mut AppState, event, tx| {
            let enter = event.key == Key::Enter;
            if enter {
                submit(state, tx);
            }
            enter
        },
    );
    field_frame(theme, field)
}

pub(crate) fn field_frame(theme: &Theme, field: El) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .h(theme::FIELD_HEIGHT)
        .center_y()
        .px(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .fill(theme.address_field)
        .border(1.0, theme.control_border)
        .focus_within_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .child(field)
}

/// Buttons laid side by side as one trailing control.
pub(crate) fn actions(buttons: impl IntoIterator<Item = El>) -> El {
    row().gap(space::S2).center_y().children(buttons)
}

pub(crate) fn dialog_kit(theme: &Theme, compact: bool) -> Kit {
    let mut kit = theme.dialog_kit();
    if compact && let Some(dialog) = &mut kit.metrics.dialog {
        dialog.padding = space::S3;
    }
    kit
}

pub(crate) fn dialog_inset(kit: &Kit) -> f32 {
    kit.metrics
        .dialog
        .as_ref()
        .map_or(theme::DIALOG_INSET, |dm| dm.padding)
}

pub(crate) fn dialog_fields(key: &str, content: El, kit: &Kit) -> El {
    col()
        .key(key)
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .px(dialog_inset(kit))
        .pt(space::S1)
        .child(content)
        .scroll_bar(kit)
}

pub(crate) fn dialog_footer(kit: &Kit) -> El {
    let inset = dialog_inset(kit);
    row()
        .w_full()
        .pt((inset - space::S1).max(0.0))
        .px(inset)
        .pb(inset)
        .gap(space::S2)
        .justify_end()
}

/// A centred inline state inside a page's content column: empty, unavailable or unknown.
/// Append a button with `.child(..)` to offer a way forward.
/// A page's loading state: one quiet line that screen readers announce.
pub(crate) fn loading(text_: &str, theme: &Theme) -> El {
    text(text_.to_owned())
        .font(type_::BODY)
        .color(theme.text_muted)
        .role("status")
        .px(theme::PAGE_GROUP_PADDING)
        .py(theme::PAGE_SECTION_GAP)
}

pub(crate) fn message(glyph: &'static Icon, title: &str, detail: &str, theme: &Theme) -> El {
    message_layout(glyph, title, detail, theme, false)
}

pub(crate) fn list_message(
    glyph: &'static Icon,
    title: &str,
    detail: &str,
    cx: &PageContext,
) -> El {
    message_layout(glyph, title, detail, cx.theme, cx.narrow())
}

fn message_layout(
    glyph: &'static Icon,
    title: &str,
    detail: &str,
    theme: &Theme,
    narrow: bool,
) -> El {
    let (horizontal, vertical, font) = if narrow {
        (space::S1, space::S2, theme::PAGE_SECTION_TITLE)
    } else {
        (
            theme::PAGE_GROUP_PADDING,
            theme::PAGE_SECTION_GAP,
            theme::PAGE_CATEGORY_TITLE,
        )
    };
    col()
        .w_full()
        .items_center()
        .gap(space::S2)
        .px(horizontal)
        .py(vertical)
        .children((!narrow).then(|| {
            row()
                .size(theme::PAGE_HEADER_ICON, theme::PAGE_HEADER_ICON)
                .center()
                .child(
                    icon(glyph, theme::PAGE_HEADER_ICON - space::S2)
                        .color(theme.accent)
                        .a11y_hidden(),
                )
        }))
        .child(
            text(title)
                .font(font)
                .color(theme.text)
                .align(Align::Center)
                .w_full()
                .wrap()
                .role("heading"),
        )
        .child(
            text(detail)
                .max_w(theme::PAGE_DIALOG_WIDTH)
                .font(type_::BODY)
                .color(theme.text_muted)
                .align(Align::Center)
                .w_full()
                .wrap(),
        )
}

#[test]
fn switches_ignore_page_transparency() {
    for dark in [false, true] {
        let colors = |glass| {
            let theme = theme::palette(dark, glass, 20);
            let c = theme.kit(theme.settings_surface).c;
            [c.knob, c.knob_on, c.bg_accent, c.layer_04]
        };
        let solid = colors(false);
        assert_eq!(solid, colors(true));
        assert!(solid.iter().all(|color| color.a == 1.0));
    }
}
