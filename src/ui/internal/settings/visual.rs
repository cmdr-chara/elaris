// SPDX-License-Identifier: GPL-3.0-only

//! Visual options: a row of small drawings, one of which is chosen. Also the miniature browser
//! windows those drawings are made of, drawn from the current settings so each choice shows how
//! it would look here.

use elaris_core::settings::{
    AddressBarPosition, LayoutPreset, NewTabPosition, PageStyle, SidebarSide, TabLayout,
};
use elaris_ui::tok::{radius, space, type_};
use elaris_ui::{El, Spring, col, el, icon, row, text};

use crate::app::AppState;
use crate::ui::components::widgets::{preview_choice, row_title};
use crate::ui::icons;
use crate::ui::internal::PageContext;
use crate::ui::theme::{self, Theme};

use super::entry::Entry;
use super::row::marked;

const HEIGHT: f32 = 3.0 * theme::HORIZONTAL_STRIP_HEIGHT + theme::NAV_GAP;
const INSET: f32 = theme::ROW_PADDING;
const GAP: f32 = theme::NAV_GAP;

/// One choice, drawn as `sketch` over its label. `index` and `count` place it in its group for
/// assistive technology; the caller adds the press handler.
pub(super) fn option(
    theme: &Theme,
    key: String,
    label: &str,
    selected: bool,
    (index, count): (usize, usize),
    sketch: El,
) -> El {
    preview_choice(theme, key, label, selected, (index, count), sketch)
        .w(0.0)
        .grow(1.0)
}

/// The choices side by side, wrapping when the pane is narrow. Tab reaches the chosen one and
/// the arrow keys pick its neighbours.
pub(super) fn group(key: &str, label: &str, options: impl IntoIterator<Item = El>) -> El {
    row()
        .key(key)
        .role("radiogroup")
        .label(label)
        .focus_group()
        .w_full()
        .gap(theme::SETTINGS_OPTION_GAP)
        .children(options)
}

/// `entry`'s row for a picture choice: its title, description and an optional `note`, with the
/// `options` beneath at the row's full width.
pub(super) fn setting(cx: &PageContext, entry: &Entry, note: Option<&str>, options: El) -> El {
    let theme = cx.theme;
    let copy = col()
        .w_full()
        .gap(theme::PAGE_ROW_COPY_GAP)
        .child(row_title(entry.title, theme))
        .child(
            text(entry.description)
                .font(type_::BODY)
                .color(theme.text_muted)
                .wrap(),
        )
        .children(note.map(|note| text(note).font(type_::BODY).color(theme.text_muted).wrap()));
    marked(
        cx,
        entry.key(),
        col()
            .w_full()
            .gap(theme::PAGE_ROW_PADDING)
            .child(copy)
            .child(options),
    )
}

/// `entry`'s row with a picture per choice, `(value, label, sketch)`, the one equal to `current`
/// chosen. Pressing a picture applies `pick`; with a `motion`, the window springs to its new shape.
/// Each picture is keyed `{entry id}-{label}`, in lowercase with dashes.
pub(super) fn pictures<T: Copy + PartialEq + 'static>(
    cx: &PageContext,
    entry: &Entry,
    note: Option<&str>,
    current: Option<T>,
    choices: Vec<(T, &str, El)>,
    pick: fn(&mut AppState, T),
    motion: Option<Spring>,
) -> El {
    let count = choices.len();
    let mut options = choices
        .into_iter()
        .enumerate()
        .map(|(index, (value, label, sketch))| {
            option(
                cx.theme,
                format!("{}-{}", entry.id, label.to_lowercase().replace(' ', "-")),
                label,
                current == Some(value),
                (index, count),
                sketch,
            )
            .on_press_tx(move |state: &mut AppState, tx| {
                pick(state, value);
                if let Some(motion) = motion {
                    tx.animated();
                    tx.motion(motion);
                }
            })
        });
    let key = format!("{}-options", entry.id);
    let pane = cx.width
        - if cx.side_nav {
            theme::SETTINGS_SIDEBAR_WIDTH
        } else {
            0.0
        };
    let choices = if count > 3 && pane < theme::PAGE_CONTENT_WIDTH {
        let first = row()
            .w_full()
            .gap(theme::SETTINGS_OPTION_GAP)
            .children(options.by_ref().take(3));
        let second = row()
            .w_full()
            .gap(theme::SETTINGS_OPTION_GAP)
            .children(options);
        group(
            &key,
            entry.title,
            [col()
                .w_full()
                .gap(theme::PAGE_ROW_PADDING)
                .child(first)
                .child(second)],
        )
    } else {
        group(&key, entry.title, options)
    };
    setting(cx, entry, note, choices)
}

fn frame(theme: &Theme, window: El) -> El {
    el().key("sketch")
        .w_full()
        .h(HEIGHT)
        .fill(theme.hover)
        .border(1.0, theme.separator)
        .radius(radius::MD)
        .clip_rounded(radius::MD)
        .a11y_hidden()
        .child(
            window
                .fill(theme.window.alpha(1.0))
                .border(1.0, theme.separator),
        )
}

fn controls(theme: &Theme, size: f32) -> El {
    row().center().gap(size / 2.0).children((0..3).map(|_| {
        el().size(size, size)
            .radius(size / 2.0)
            .fill(theme.window_control)
    }))
}

fn page(theme: &Theme, style: PageStyle, split: bool) -> El {
    let card = style == PageStyle::Card;
    let pane = || {
        el().w(0.0)
            .grow(1.0)
            .h_full()
            .fill(theme.page)
            .radius(if card { radius::MD } else { 0.0 })
    };
    row()
        .w(0.0)
        .grow(1.0)
        .h_full()
        .padding(if card { space::S1 } else { 0.0 })
        .gap(if card { GAP } else { 1.0 })
        .child(pane())
        .children(split.then(pane))
}

fn below_toolbar(theme: &Theme, style: PageStyle, split: bool) -> El {
    page(theme, style, split).w_full().h(0.0)
}

pub(super) fn tab_style_sketch(theme: &Theme, connected: bool) -> El {
    const ZOOM: f32 = 1.2;
    let controls = controls(theme, theme::ICON - 2.0).w(3.0 * theme::ICON_BUTTON);
    let tab = row()
        .h(theme::HORIZONTAL_TAB_HEIGHT)
        .center_y()
        .radius(theme::HORIZONTAL_TAB_RADIUS)
        .px(theme::ROW_PADDING)
        .gap(theme::ROW_GAP)
        .child(icon(&icons::PAGE, theme::ICON).color(theme.text))
        .child(
            text("New Tab")
                .font(theme::row_type(true))
                .color(theme.text)
                .nowrap(),
        )
        .child(icon(&icons::CLOSE, theme::COMPACT_CLOSE_ICON).color(theme.icon));
    let strip = row()
        .w_full()
        .h(theme::HORIZONTAL_STRIP_HEIGHT)
        .center_y()
        .child(controls)
        .child(crate::ui::horizontal_tabs::active_tab(
            connected, tab, theme,
        ))
        .child(
            el().w(theme::HEADER_HEIGHT)
                .center()
                .child(icon(&icons::PLUS, theme::ICON).color(theme.icon)),
        );
    let field = row()
        .h(theme::HORIZONTAL_FIELD_HEIGHT)
        .grow(1.0)
        .center_y()
        .px(theme::ROW_PADDING)
        .gap(theme::ROW_GAP)
        .radius(theme::HORIZONTAL_TAB_RADIUS)
        .fill(if connected {
            theme.address_field.alpha(1.0)
        } else {
            theme.tab_active.alpha(1.0)
        })
        .child(icon(&icons::SITE_CONTROLS, theme::ICON).color(theme.icon))
        .child(
            text("Search")
                .font(theme::row_type(false))
                .color(theme.text_muted)
                .nowrap(),
        );
    let mut navigation = row()
        .w_full()
        .center_y()
        .pl(theme::NAV_GAP)
        .gap(theme::NAV_GAP)
        .children(
            [&icons::BACK, &icons::FORWARD, &icons::RELOAD].map(|glyph| {
                el().size(theme::ICON_BUTTON, theme::ICON_BUTTON)
                    .center()
                    .child(
                        icon(glyph, theme::ICON)
                            .color(theme.icon)
                            .opacity(theme.disabled_opacity),
                    )
            }),
        )
        .child(field);
    if connected {
        navigation = navigation
            .py(theme::NAV_GAP)
            .fill(theme.tab_active.alpha(1.0));
    }
    let window = col()
        .absolute(theme::CLOSE_BUTTON, theme::ICON)
        .origin(0.0, 0.0)
        .scale(ZOOM)
        .size(
            2.0 * theme::HORIZONTAL_TAB_MAX,
            3.0 * theme::HORIZONTAL_STRIP_HEIGHT,
        )
        .radius(radius::LG)
        .child(strip)
        .child(navigation.pb(theme::NAV_GAP))
        .child(el().w_full().grow(1.0).fill(theme.page));
    frame(theme, window)
}

fn mini_address(theme: &Theme) -> El {
    row()
        .h(space::S3)
        .center_y()
        .px(space::S1)
        .radius(radius::SM)
        .fill(theme.tab_active.alpha(1.0))
        .child(icon(&icons::SEARCH, space::S2).color(theme.icon))
}

fn mini_tab(theme: &Theme, active: bool) -> El {
    row()
        .h(space::S3)
        .center_y()
        .px(space::S1)
        .gap(space::S1)
        .radius(space::S1)
        .fill(if active {
            theme.accent.alpha(theme::PAGE_HIGHLIGHT_ALPHA)
        } else {
            theme.hover
        })
        .child(
            el().size(space::S1, space::S1)
                .radius(space::S1)
                .fill(if active {
                    theme.accent
                } else {
                    theme.control_border
                }),
        )
        .child(el().h(space::S1 / 2.0).grow(1.0).fill(theme.control_border))
}

fn mini_window(theme: &Theme, body: El) -> El {
    frame(
        theme,
        body.pin(Some(INSET), Some(INSET), Some(INSET), Some(INSET))
            .padding(space::S1)
            .radius(radius::SM),
    )
}

fn mini_sidebar(
    theme: &Theme,
    side: SidebarSide,
    address: AddressBarPosition,
    style: PageStyle,
    tabs: El,
) -> El {
    let rail = col()
        .w(2.0 * space::S6)
        .gap(space::S1)
        .child(controls(theme, space::S1).h(space::S3))
        .children((address == AddressBarPosition::Sidebar).then(|| mini_address(theme)))
        .child(tabs);
    let content = col()
        .w(0.0)
        .grow(1.0)
        .children((address == AddressBarPosition::CompactToolbar).then(|| mini_address(theme)))
        .child(below_toolbar(theme, style, false));
    let columns = match side {
        SidebarSide::Left => [rail, content],
        SidebarSide::Right => [content, rail],
    };
    mini_window(
        theme,
        col()
            .children((address == AddressBarPosition::Toolbar).then(|| mini_address(theme)))
            .child(row().grow(1.0).h(0.0).gap(space::S1).children(columns)),
    )
}

fn tabs(theme: &Theme) -> El {
    col()
        .gap(space::S1)
        .children([true, false, false].map(|active| mini_tab(theme, active)))
}

pub(in crate::ui) fn layout_sketch(
    theme: &Theme,
    preset: &LayoutPreset,
    side: SidebarSide,
    style: PageStyle,
) -> El {
    match preset.tab_layout {
        TabLayout::Vertical => mini_sidebar(theme, side, preset.address_bar, style, tabs(theme)),
        TabLayout::Horizontal => {
            let strip = row()
                .center_y()
                .gap(space::S1)
                .child(controls(theme, space::S1).h(space::S3));
            let mut window = col().gap(space::S1);
            if preset.show_tab_strip_when_empty {
                window = window
                    .child(
                        strip
                            .child(mini_tab(theme, true).grow(1.0))
                            .child(mini_tab(theme, false).grow(1.0)),
                    )
                    .child(mini_address(theme));
            } else {
                window = window.child(
                    strip
                        .children(
                            preset
                                .compact_tabs
                                .then(|| mini_tab(theme, true).w(space::S6)),
                        )
                        .child(mini_address(theme).grow(1.0)),
                );
            }
            mini_window(theme, window.child(below_toolbar(theme, style, false)))
        }
    }
}

pub(super) fn page_style_sketch(theme: &Theme, style: PageStyle) -> El {
    mini_sidebar(
        theme,
        SidebarSide::Left,
        AddressBarPosition::Sidebar,
        style,
        tabs(theme),
    )
}

pub(super) fn sidebar_sketch(
    state: &AppState,
    theme: &Theme,
    side: SidebarSide,
    address: AddressBarPosition,
) -> El {
    mini_sidebar(theme, side, address, state.settings.page_style, tabs(theme))
}

pub(super) fn new_tab_sketch(state: &AppState, theme: &Theme, position: NewTabPosition) -> El {
    let new_tab = || {
        row()
            .center()
            .h(space::S3)
            .child(icon(&icons::PLUS, theme::ICON).color(theme.accent))
    };
    let rail = col()
        .gap(space::S1)
        .children((position == NewTabPosition::Top).then(new_tab))
        .child(mini_tab(theme, true))
        .child(mini_tab(theme, false))
        .children((position == NewTabPosition::Bottom).then(new_tab));
    mini_sidebar(
        theme,
        state.settings.sidebar_side,
        state.settings.address_bar,
        state.settings.page_style,
        rail,
    )
}

pub(super) fn sidebar_pinned_sketch(state: &AppState, theme: &Theme, grid: bool) -> El {
    let pins = [&icons::STAR, &icons::HISTORY, &icons::DOWNLOAD];
    let pinned = if grid {
        row().w_full().gap(space::S1).children(pins.map(|glyph| {
            row()
                .h(space::S3)
                .w(0.0)
                .grow(1.0)
                .center()
                .child(icon(glyph, space::S2).color(theme.icon))
                .radius(space::S1)
                .fill(theme.address_field)
        }))
    } else {
        col().children(pins.map(|glyph| {
            row()
                .h(space::S2 + space::S1 / 2.0)
                .center_y()
                .gap(space::S1)
                .child(icon(glyph, space::S2).color(theme.icon))
                .child(el().h(space::S1 / 2.0).grow(1.0).fill(theme.control_border))
        }))
    };
    let rail = col()
        .gap(space::S1)
        .child(pinned)
        .child(el().w_full().h(1.0).fill(theme.separator))
        .child(mini_tab(theme, true));
    mini_sidebar(
        theme,
        state.settings.sidebar_side,
        state.settings.address_bar,
        state.settings.page_style,
        rail,
    )
}

pub(super) fn pinned_sketch(state: &AppState, theme: &Theme, full: bool) -> El {
    let pins = [&icons::STAR, &icons::HISTORY].map(|glyph| {
        let pin = row()
            .h(space::S3)
            .center_y()
            .gap(space::S1)
            .child(icon(glyph, space::S2).color(theme.icon));
        if full {
            pin.grow(1.0)
                .child(el().h(space::S1 / 2.0).grow(1.0).fill(theme.control_border))
        } else {
            pin
        }
    });
    let strip = row()
        .gap(space::S2)
        .center_y()
        .child(controls(theme, space::S1))
        .children(pins)
        .child(mini_tab(theme, true).grow(1.0));
    let window = if state.compact_tabs() {
        col().child(strip.child(mini_address(theme).grow(1.0)))
    } else {
        col().gap(space::S1).child(strip).child(mini_address(theme))
    };
    mini_window(
        theme,
        window.child(below_toolbar(theme, state.settings.page_style, false)),
    )
}

pub(super) fn empty_address_sketch(state: &AppState, theme: &Theme, full_width: bool) -> El {
    let spacer = || (!full_width).then(|| el().w(0.0).grow(0.5));
    let bar = row()
        .children(spacer())
        .child(mini_address(theme).w(0.0).grow(1.0))
        .children(spacer());
    mini_window(
        theme,
        col()
            .child(bar)
            .child(below_toolbar(theme, state.settings.page_style, false)),
    )
}

pub(super) fn hidden_sidebar_sketch(state: &AppState, theme: &Theme, keep_toolbar: bool) -> El {
    mini_window(
        theme,
        col()
            .children(keep_toolbar.then(|| mini_address(theme)))
            .child(below_toolbar(theme, state.settings.page_style, false)),
    )
}

pub(super) fn split_titles_sketch(state: &AppState, theme: &Theme, all: bool) -> El {
    let heading = row()
        .center()
        .gap(space::S1)
        .h(space::S6)
        .radius(radius::SM)
        .fill(theme.tab_active.alpha(1.0))
        .child(icon(&icons::HISTORY, space::S3).color(theme.icon))
        .child(text("History").font(type_::LABEL).color(theme.text))
        .child(el().w(1.0).h(theme::ICON).fill(theme.separator))
        .child(icon(&icons::STAR, space::S3).color(theme.icon))
        .children(
            (all && !state.compact_tabs())
                .then(|| text("Saved").font(type_::LABEL).color(theme.text)),
        );
    mini_window(
        theme,
        col()
            .child(heading)
            .child(below_toolbar(theme, state.settings.page_style, true)),
    )
}
