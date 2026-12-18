// SPDX-License-Identifier: GPL-3.0-only

//! Visual options: a row of small drawings, one of which is chosen. Also the miniature browser
//! windows those drawings are made of, drawn from the current settings so each choice shows how
//! it would look here.

use elaris_core::settings::{
    AddressBarPosition, LayoutPreset, NewTabPosition, PageStyle, SidebarSide,
};
use elaris_ui::tok::{radius, space, type_};
use elaris_ui::{El, Spring, canvas, col, el, row, text};

use crate::app::AppState;
use crate::ui::components::widgets::row_title;
use crate::ui::icons;
use crate::ui::internal::PageContext;
use crate::ui::theme::{self, Theme};

use super::entry::Entry;
use super::row::marked;

/// A miniature window's outer size, and the gap between its parts.
/// The widest a sketch grows; narrower panes share the width between the options.
const SKETCH_MAX_WIDTH: f32 = 148.0;
const SKETCH_HEIGHT: f32 = 64.0;
const GAP: f32 = 3.0;
const INSET: f32 = 4.0;
const CORNER: f32 = radius::MD;
/// The height of the toolbar bar and a tab, and the width of a sidebar.
const BAR: f32 = 8.0;
const SIDEBAR: f32 = 26.0;
/// A sidebar whose rows are the point of the drawing, such as its New Tab button.
const WIDE_SIDEBAR: f32 = 44.0;
/// A pane's icon and title line in a sketched split.
const DOT: f32 = 5.0;
const LINE: f32 = 3.0;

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
    let tick = canvas(
        elaris_ui::Shape::new()
            .stroke(icons::TICK.to_vec(), theme::TICK_STROKE, theme.accent)
            .view_box(theme::ICON, theme::ICON),
    )
    .size(theme::ICON, theme::ICON)
    .opacity(if selected { 1.0 } else { 0.0 })
    .a11y_hidden();
    // A thicker accent border and a tick, so selection never rests on colour alone.
    let frame = col()
        .key("frame")
        .w_full()
        .radius(CORNER + theme::SELECTED_BORDER)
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
        .child(sketch);
    col()
        .key(key)
        .w(0.0)
        .grow(1.0)
        .max_w(SKETCH_MAX_WIDTH + 2.0 * theme::SELECTED_BORDER)
        .role("radio")
        .label(label)
        .checked(selected)
        .position_in_set(index + 1, count)
        .focusable(true)
        .focus_selected(selected)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .radius(CORNER)
        .gap(space::S2)
        .child(frame)
        .child(
            row()
                .gap(space::S1)
                .center_y()
                .px(theme::SELECTED_BORDER)
                .child(
                    text(label)
                        .font(type_::LABEL)
                        .color(if selected {
                            theme.text
                        } else {
                            theme.text_muted
                        })
                        .a11y_hidden(),
                )
                .child(tick),
        )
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
        .gap(theme::PAGE_ROW_GAP)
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
    let options = choices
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
    setting(
        cx,
        entry,
        note,
        group(&format!("{}-options", entry.id), entry.title, options),
    )
}

/// The address bar, or any field: a pill.
fn bar(theme: &Theme) -> El {
    el().h(BAR).w_full().radius(BAR / 2.0).fill(theme.hover)
}

/// A tab in a sidebar, raised when `active`.
fn sidebar_tab(theme: &Theme, active: bool) -> El {
    el().w_full().h(BAR).radius(radius::SM).fill(if active {
        theme.tab_active
    } else {
        theme.hover
    })
}

/// The sidebar's usual tabs: the active one and another.
fn sidebar_tabs(theme: &Theme) -> [El; 2] {
    [sidebar_tab(theme, true), sidebar_tab(theme, false)]
}

fn toolbar(theme: &Theme) -> El {
    row().w_full().padding(GAP).child(bar(theme))
}

/// The miniature window around `body`.
fn frame(body: El, theme: &Theme) -> El {
    body.key("sketch")
        .w_full()
        .h(SKETCH_HEIGHT)
        .fill(theme.window)
        .radius(CORNER)
        .clip_rounded(CORNER)
        .a11y_hidden()
}

/// A vertical window: a `width` sidebar on `side` holding `tabs`, under the address bar when it
/// lives there, beside `page`. A toolbar spans the top when the address bar lives there.
fn vertical(
    theme: &Theme,
    side: SidebarSide,
    address: AddressBarPosition,
    width: f32,
    tabs: impl IntoIterator<Item = El>,
    page: El,
) -> El {
    let sidebar = col()
        .w(width)
        .h_full()
        .padding(GAP)
        .gap(GAP)
        .children((address == AddressBarPosition::Sidebar).then(|| bar(theme)))
        .children(tabs);
    let mut page = page.w(0.0).grow(1.0).h_full();
    if address == AddressBarPosition::CompactToolbar {
        page = page.child(
            row()
                .absolute(0.0, INSET)
                .w_full()
                .px(SIDEBAR)
                .child(bar(theme)),
        );
    }
    let body = match side {
        SidebarSide::Left => row().child(sidebar).child(page),
        SidebarSide::Right => row().child(page).child(sidebar),
    };
    let top = (address == AddressBarPosition::Toolbar).then(|| toolbar(theme));
    frame(col().children(top).child(body.w_full().grow(1.0)), theme)
}

/// A miniature Elaris window arranged as `preset` says, its sidebar on `side` and its page a card
/// or edge to edge. Parts are flat blocks: where things sit is the whole message.
pub(super) fn layout_sketch(
    theme: &Theme,
    preset: &LayoutPreset,
    side: SidebarSide,
    page: PageStyle,
) -> El {
    vertical(
        theme,
        side,
        preset.address_bar,
        SIDEBAR,
        sidebar_tabs(theme),
        page_area(theme, page, 1),
    )
}

/// A small window with a sidebar beside the page, as the Page style choice draws it.
pub(super) fn page_style_sketch(theme: &Theme, style: PageStyle) -> El {
    frame(
        row()
            .child(el().w(SIDEBAR).h_full())
            .child(page_area(theme, style, 1).w(0.0).grow(1.0).h_full()),
        theme,
    )
}

/// The vertical sidebar on `side`, with the address bar at `address`.
pub(super) fn sidebar_sketch(
    state: &AppState,
    theme: &Theme,
    side: SidebarSide,
    address: AddressBarPosition,
) -> El {
    vertical(
        theme,
        side,
        address,
        SIDEBAR,
        sidebar_tabs(theme),
        page_area(theme, state.settings.page_style, 1),
    )
}

/// The vertical sidebar's tabs with New Tab above them, below them, or nowhere.
pub(super) fn new_tab_sketch(state: &AppState, theme: &Theme, position: NewTabPosition) -> El {
    let new_tab = || {
        row()
            .w_full()
            .h(BAR)
            .gap(GAP)
            .center_y()
            .child(elaris_ui::icon(&icons::PLUS, BAR).color(theme.text_muted))
            .child(
                el().w(0.0)
                    .grow(1.0)
                    .h(LINE)
                    .radius(LINE / 2.0)
                    .fill(theme.hover),
            )
    };
    let top = (position == NewTabPosition::Top).then(new_tab);
    let bottom = (position == NewTabPosition::Bottom).then(|| [el().w_full().grow(1.0), new_tab()]);
    let tabs = top
        .into_iter()
        .chain([
            sidebar_tab(theme, true),
            sidebar_tab(theme, false),
            sidebar_tab(theme, false),
        ])
        .chain(bottom.into_iter().flatten());
    vertical(
        theme,
        state.settings.sidebar_side,
        state.settings.address_bar,
        WIDE_SIDEBAR,
        tabs,
        page_area(theme, state.settings.page_style, 1),
    )
}

/// The window with its sidebar hidden: a toolbar kept above the page, or the page alone.
pub(super) fn hidden_sidebar_sketch(state: &AppState, theme: &Theme, keep_toolbar: bool) -> El {
    frame(
        col().children(keep_toolbar.then(|| toolbar(theme))).child(
            page_area(theme, state.settings.page_style, 1)
                .w_full()
                .grow(1.0),
        ),
        theme,
    )
}

/// A two-pane split between two tabs in the sidebar: every pane titled, or the focused one
/// alone, the other folded to its icon.
pub(super) fn split_titles_sketch(state: &AppState, theme: &Theme, all: bool) -> El {
    let pane = |titled: bool| {
        let pane = row()
            .h_full()
            .px(GAP)
            .gap(GAP)
            .center_y()
            .child(el().size(DOT, DOT).radius(1.0).fill(theme.text_muted));
        if titled {
            pane.w(0.0).grow(1.0).child(
                el().w(0.0)
                    .grow(1.0)
                    .h(LINE)
                    .radius(LINE / 2.0)
                    .fill(theme.hover),
            )
        } else {
            pane
        }
    };
    let split = row()
        .h(BAR + 2.0)
        .radius(radius::SM)
        .fill(theme.tab_active)
        .center_y()
        .child(pane(true))
        .child(el().w(1.0).h(BAR - 2.0).fill(theme.separator))
        .child(pane(all));
    let page = page_area(theme, state.settings.page_style, 2);
    vertical(
        theme,
        state.settings.sidebar_side,
        state.settings.address_bar,
        WIDE_SIDEBAR + SIDEBAR / 2.0,
        [
            sidebar_tab(theme, false),
            split.w_full(),
            sidebar_tab(theme, false),
        ],
        page,
    )
}

/// The page, split into `panes`: up to three side by side, four in a two by two grid. As cards
/// they are inset with rounded corners; edge to edge, they fill the area up to hairlines. The
/// caller sizes it.
fn page_area(theme: &Theme, style: PageStyle, panes: usize) -> El {
    let (inset, gap, corner) = match style {
        PageStyle::Card => (INSET, GAP, CORNER - INSET),
        PageStyle::EdgeToEdge => (0.0, 1.0, 0.0),
    };
    let pane = || {
        el().w(0.0)
            .grow(1.0)
            .h_full()
            .radius(corner)
            .fill(theme.page)
    };
    let line = |count: usize| {
        row()
            .w_full()
            .grow(1.0)
            .gap(gap)
            .children((0..count).map(|_| pane()))
    };
    let area = col().padding(inset).gap(gap);
    if panes == 4 {
        area.child(line(2)).child(line(2))
    } else {
        area.child(line(panes))
    }
}
