// SPDX-License-Identifier: GPL-3.0-only

//! The interface's shared control shapes: square icon buttons, and full-width rows that tabs and
//! sidebar buttons share.

use elaris_ui::tok::type_;
use elaris_ui::{
    Color, Cx, El, Icon, NativeControlSize, NativeSwitch, NativeValue, Transition, Tx, el, icon,
    row, text,
};
use elaris_ui_kit::{Button, ButtonVariant, Kit, Switch, list_nav::NavStep};

use super::hover_highlight;
use crate::app::AppState;
use crate::shortcuts::Shortcut;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

pub(in crate::ui) fn list_step(event: &elaris_ui::KeyEvent) -> Option<NavStep> {
    use elaris_ui::Key;

    if event.mods != elaris_ui::Mods::default() {
        return None;
    }
    match event.key {
        Key::Up => Some(NavStep::Up),
        Key::Down => Some(NavStep::Down),
        Key::Home => Some(NavStep::Home),
        Key::End => Some(NavStep::End),
        _ => None,
    }
}

pub(crate) trait CommandHint {
    fn command_hint(self, command: Shortcut) -> Self;
}

impl CommandHint for El {
    fn command_hint(self, command: Shortcut) -> Self {
        match command.hint() {
            Some(keys) => self.shortcut_hint(keys),
            None => self,
        }
    }
}

pub(crate) fn switch(
    state: &AppState,
    cx: &mut Cx<AppState>,
    kit: &Kit,
    key: String,
    label: &str,
    read: impl Fn(&AppState) -> bool + Copy + 'static,
    set: impl Fn(&mut AppState, bool, &mut Tx) + Clone + 'static,
) -> El {
    let value = read(state);
    let toggle = set.clone();
    let fallback = Switch::new(value)
        .label(label)
        .hide_label()
        .on_toggle_tx(move |state: &mut AppState, tx| toggle(state, !read(state), tx))
        .build(kit);
    cx.native_view(
        key,
        NativeSwitch::new(value)
            .accent(kit.c.bg_accent)
            .control_size(NativeControlSize::Regular)
            .accessibility_label(label)
            .fallback(fallback),
    )
    .on_native_value_change_tx(move |state: &mut AppState, value, tx| {
        if let NativeValue::Boolean(next) = value
            && next != read(state)
        {
            set(state, next, tx);
        }
    })
}

pub(crate) fn percent_slider<S: 'static>(
    cx: &mut Cx<S>,
    theme: &Theme,
    key: &'static str,
    label: &str,
    value: u8,
    fallback: El,
    set: impl Fn(&mut S, u8, &mut Tx) + 'static,
) -> El {
    let fallback = fallback
        .role("slider")
        .label(label)
        .range_value(f64::from(value), 0.0, 100.0)
        .range_step(1.0)
        .a11y_value(format!("{value}%"))
        .focusable(true)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus);
    #[cfg(elaris_ui = "macos")]
    {
        let slider = elaris_ui::SwiftView::slider(label, f64::from(value), 0.0..=100.0)
            .keyboard_step(1.0)
            .color_scheme(theme.glass_scheme())
            .tint(theme.accent)
            .fallback(fallback);
        cx.native_view(key, slider)
            .on_native_value_change_tx(move |state: &mut S, next, tx| {
                if let NativeValue::Number(next) = next {
                    tx.instant();
                    set(state, next.round() as u8, tx);
                }
            })
    }
    #[cfg(not(elaris_ui = "macos"))]
    {
        let _ = (cx, set);
        fallback.key(key)
    }
}

/// Text action button shared by settings and modal footers.
pub(crate) fn settings_button(label: impl Into<String>) -> Button {
    Button::new(label).variant(ButtonVariant::Neutral)
}

pub(crate) fn editor_cancel() -> Button {
    settings_button("Cancel").shortcut("Esc")
}

pub(crate) fn editor_submit(label: &'static str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Submit)
        .shortcut("Enter")
}

/// Shared selection and pointer feedback for keyboard-driven result lists.
pub(crate) fn result_row(theme: &Theme, selected: bool, radius: f32) -> El {
    let entry = row()
        .w_full()
        .center_y()
        .radius(radius)
        .continuous_corners()
        .hover(theme.hover);
    row_selection(entry, theme, selected)
}

pub(crate) fn row_selection(entry: El, theme: &Theme, selected: bool) -> El {
    if selected {
        // Define the edge rather than deepening the fill under muted text and keycaps.
        entry
            .fill(theme.overlay_selected)
            .border(1.0, theme.overlay_border)
    } else {
        entry
    }
}

/// A square button showing `glyph`, labelled for assistive technology and its tooltip.
pub(crate) fn icon_button(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    theme: &Theme,
) -> El {
    hover_highlight::attach(icon_button_style(key, label, glyph, size, theme))
}

pub(crate) fn icon_button_style(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    theme: &Theme,
) -> El {
    icon_button_frame(key, label, size, theme).child(icon(glyph, theme::ICON).color(theme.icon))
}

/// A compact icon button for controls in the horizontal tab strip.
pub(crate) fn compact_icon_button_style(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    icon_size: f32,
    theme: &Theme,
) -> El {
    icon_button_frame(key, label, size, theme)
        .radius(theme::HORIZONTAL_TAB_RADIUS)
        .child(icon(glyph, icon_size).color(theme.icon))
}

/// `control` as a Tab stop the keyboard reaches and a click does not focus, as AppKit's buttons
/// are, so the page keeps focus when a toolbar or sidebar control is pressed.
pub(crate) fn keyboard_reachable(control: El) -> El {
    control.focusable(true).keyboard_focus_only()
}

/// An icon button's surface without its glyph, for a caller that stacks its own.
pub(crate) fn icon_button_frame(key: &str, label: &str, size: f32, theme: &Theme) -> El {
    keyboard_reachable(el())
        .key(key)
        .size(size, size)
        .center()
        .radius(theme::ICON_BUTTON_RADIUS)
        .hover(theme.hover)
        .press(theme.press)
        .press_scale(theme::PRESS_SCALE)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .label(label)
        .help(label)
}

/// `glyph`, or the confirmation tick once `confirmed`: the tick draws itself on as the glyph
/// shrinks and blurs away. `key` names both so each keeps its own transition.
pub(crate) fn confirm_glyph(
    key: &str,
    glyph: &'static Icon,
    size: f32,
    confirmed: bool,
    theme: &Theme,
    reduced: bool,
) -> El {
    if confirmed {
        elaris_ui::canvas(
            elaris_ui::Shape::new()
                .stroke(icons::TICK.to_vec(), theme::TICK_STROKE, theme.icon)
                .view_box(theme::ICON, theme::ICON),
        )
        .key(format!("{key}-tick"))
        .size(size, size)
        .transition(if reduced {
            Transition::none()
        } else {
            Transition::asymmetric(Transition::draw(), theme::glyph_morph(false))
        })
    } else {
        icon(glyph, size)
            .key(format!("{key}-glyph"))
            .color(theme.icon)
            .transition(theme::glyph_morph(reduced))
    }
}

/// A standalone icon button that stays legible over webpage content.
pub(crate) fn floating_icon_button(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    theme: &Theme,
) -> El {
    icon_button(key, label, glyph, size, theme)
        .role("button")
        .focusable(true)
        .fill(theme.overlay_panel)
        .border(1.0, theme.overlay_border)
}

/// A full-width row with an icon and a label, for a tab or a button shaped like one. Callers
/// add what follows the label.
pub(crate) fn row_button(
    key: &str,
    leading: impl Into<Option<El>>,
    label: &str,
    color: Color,
    theme: &Theme,
) -> El {
    row_button_titled(key, leading, label, row_title(label, color), theme)
}

/// The one-line label a [`row_button`] shows.
pub(crate) fn row_title(label: &str, color: Color) -> El {
    text(label)
        .key("label")
        .font(type_::BODY)
        .color(color)
        .single_line()
        .truncate()
}

/// A [`row_title`] for a row that may be the current one. The current row's title is heavier, so
/// the row stands out without relying on its colour or fill alone.
pub(crate) fn current_row_title(label: &str, current: bool, color: Color) -> El {
    row_title(label, color).font(theme::row_type(current))
}

/// A [`row_button`] showing `title` for its label, such as the label with a note under it.
pub(crate) fn row_button_titled(
    key: &str,
    leading: impl Into<Option<El>>,
    label: &str,
    title: El,
    theme: &Theme,
) -> El {
    let row = keyboard_reachable(row())
        .key(key)
        .w_full()
        .h(theme::ROW_HEIGHT)
        .pl(theme::ROW_PADDING)
        .pr(theme::ROW_PADDING / 2.0)
        .gap(theme::ROW_GAP)
        .center_y()
        .radius(theme::ROW_RADIUS)
        .continuous_corners()
        .hover(theme.hover)
        .press(theme.press)
        .press_scale(theme::PRESS_SCALE)
        // Drawn inside the row, since the sidebar clips the tab list at its edges.
        .focus_ring(theme::FOCUS_WIDTH, -theme::FOCUS_WIDTH, theme.focus)
        .label(label)
        .children(leading.into())
        .child(title.grow(1.0));
    hover_highlight::attach(row)
}
