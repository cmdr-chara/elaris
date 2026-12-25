// SPDX-License-Identifier: GPL-3.0-only

//! The toolbar's buttons in the two areas the settings keep, and Customize Toolbar: the page
//! area becomes a workbench of every button, dragged onto the toolbar or back off it.

mod extensions;

use elaris_ui::tok::{space, type_};
use elaris_ui::{
    DragPayload, El, Icon, PayloadHover, PointerEvent, ScrollSpec, Tx, col, el, icon, row, text,
};
use elaris_ui_kit::{Button, ButtonVariant};

use crate::app::{self, AppState};
use crate::shortcuts::Shortcut;
use crate::ui::components::controls::{self, CommandHint};
use crate::ui::icons;
use crate::ui::sidebar::{header, spaces};
use crate::ui::theme::{self, Theme};
use elaris_core::settings::{Toolbar, ToolbarArea, ToolbarItem, ToolbarSlot};

/// Customize Toolbar, while open in a window.
#[derive(Debug, Default)]
pub(crate) struct Customizing {
    /// The sidebar was hidden when customizing began, so it hides again at the end.
    pub(crate) sidebar_was_hidden: bool,
    /// The button being dragged, and the pointer in window points once a target has seen it.
    dragging: Option<(Dragged, Option<[f32; 2]>)>,
    /// Where a drop would place the dragged button.
    drop: Option<Target>,
}

impl Customizing {
    pub(crate) fn new(sidebar_was_hidden: bool) -> Self {
        Self {
            sidebar_was_hidden,
            ..Self::default()
        }
    }
}

/// A button on its way somewhere, and the place it left: `None` from the workbench.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dragged {
    item: ToolbarItem,
    from: Option<ToolbarSlot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Slot(ToolbarSlot),
    Center(ToolbarArea),
}

impl Target {
    fn place(self, toolbar: &mut Toolbar, dragged: Dragged) {
        match self {
            Self::Slot(slot) => toolbar.place(dragged.item, dragged.from, slot),
            Self::Center(area) => {
                // Split the flexible gap around the button using the existing saved layout.
                let items = match area {
                    ToolbarArea::Start => &mut toolbar.start,
                    ToolbarArea::End => &mut toolbar.end,
                };
                let Some(index) = items.iter().position(|item| *item == ToolbarItem::Spacer) else {
                    return;
                };
                items.insert(index, ToolbarItem::Spacer);
                toolbar.place(dragged.item, dragged.from, (area, index + 1));
            }
        }
    }
}

/// The rows an area sits in: the vertical layout's header and sidebar, where spacers share the
/// room left over, or a horizontal toolbar, which has none to spare and keeps a spacer narrow.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Bar {
    Vertical,
    Horizontal,
}

/// The workbench's groups of tiles, in order.
const GROUPS: [(&str, &[ToolbarItem]); 4] = [
    (
        "Navigation",
        &[ToolbarItem::Back, ToolbarItem::Forward, ToolbarItem::Reload],
    ),
    (
        "Tabs and pages",
        &[
            ToolbarItem::NewTab,
            ToolbarItem::Bookmarks,
            ToolbarItem::History,
        ],
    ),
    (
        "Tools",
        &[
            ToolbarItem::Downloads,
            ToolbarItem::Extensions,
            ToolbarItem::Profile,
            ToolbarItem::Menu,
            ToolbarItem::Settings,
        ],
    ),
    (
        "Layout",
        &[
            ToolbarItem::SidebarToggle,
            ToolbarItem::Spaces,
            ToolbarItem::Spacer,
        ],
    ),
];

const TILE: f32 = 88.0;
const DROP_LINE: f32 = 2.0;
/// The narrowest a spacer gets outside Customize Toolbar, and its width in a horizontal toolbar.
const SPACER: f32 = theme::HEADER_GROUP_GAP - theme::NAV_GAP;

/// One area's buttons in a row, or `None` for an empty area outside Customize Toolbar. While
/// customizing, the buttons drag and take drops, the row takes drops past its buttons, and an
/// empty area keeps a slot to drop into. `layer` holds the bookmarks menu.
pub(in crate::ui) fn area(
    state: &AppState,
    theme: &Theme,
    area: ToolbarArea,
    bar: Bar,
    layer: &mut Vec<El>,
) -> Option<El> {
    area_with_glass(state, theme, area, bar, layer, None)
}

pub(in crate::ui) fn area_with_glass(
    state: &AppState,
    theme: &Theme,
    area: ToolbarArea,
    bar: Bar,
    layer: &mut Vec<El>,
    mut glass_cx: Option<&mut elaris_ui::Cx<AppState>>,
) -> Option<El> {
    let items = area_items(state, area, bar);
    let reserved = reserved(state, area);
    let Some(customizing) = &state.toolbar_customize else {
        let mut pins = visible_pins(state, false);
        let shown = shown(state, area, bar);
        let size = RowSize::measure(shown.iter().map(|&(_, item)| item));
        // A hidden sidebar's toolbar keeps the dock its start area had.
        let docks = bar == Bar::Vertical || (state.collapsed_bar() && area == ToolbarArea::Start);
        let minimum_dock = minimum_dock_width(state, bar);
        let spacer = size.spacer_width(reserved, &[SPACER], minimum_dock, bar);
        let dock_width = if docks && size.docks > 0 {
            let count = state.browser.spaces().len() as f32;
            // A Start row outside the sidebar is not constrained by the remembered sidebar width.
            let budget = if area == ToolbarArea::Start && !header::start_in_sidebar(state) {
                None
            } else {
                Some(state.sidebar.width - reserved.unwrap_or_else(|| row_padding(state)))
            };
            size.dock_width(budget, spacer, minimum_dock, count * theme::SPACE_CELL_MAX)
        } else {
            theme::ICON_BUTTON
        };
        let parts: Vec<_> = shown
            .into_iter()
            .map(|(index, item)| {
                if item == ToolbarItem::Extensions && bar == Bar::Vertical {
                    let index = pins.next().expect("visible toolbar pin");
                    return (item, pinned_extension_button(state, theme, index));
                }
                if item == ToolbarItem::Spaces && docks {
                    return (
                        item,
                        spaces::dock(state, theme, dock_width, glass_cx.as_deref_mut())
                            .unwrap_or_else(el),
                    );
                }
                (item, button(state, theme, item, area, bar, index, layer))
            })
            .collect();
        return (!parts.is_empty()).then(|| arrange(area, bar, parts, false, spacer, dock_width));
    };
    let spacer = RowSize::measure(items.iter().copied()).customize_spacer(reserved, bar);
    let drop = customizing.drop;
    let dragging = customizing.dragging.map(|(dragged, _)| dragged);
    let last = items.len();
    let can_center = bar == Bar::Vertical
        && dragging.is_some_and(|drag| drag.item != ToolbarItem::Spacer)
        && items
            .iter()
            .filter(|&&item| item == ToolbarItem::Spacer)
            .count()
            == 1;
    let mut parts = Vec::new();
    for (index, &item) in items.iter().enumerate() {
        let dragged = Dragged {
            item,
            from: Some((area, index)),
        };
        let button = customize_button(theme, item, area, bar, index);
        let mut button =
            drags(button, dragged).opacity(if dragging == Some(dragged) { 0.35 } else { 1.0 });
        if drop == Some(Target::Slot((area, index))) {
            button = button.child(drop_line(theme, true));
        }
        if index + 1 == last && drop == Some(Target::Slot((area, last))) {
            button = button.child(drop_line(theme, false));
        }
        let center = can_center && item == ToolbarItem::Spacer;
        if center {
            let color = if drop == Some(Target::Center(area)) {
                theme.tab_drop_indicator
            } else {
                theme.control_border
            };
            button = button
                .center()
                .child(el().w(DROP_LINE).h(theme::ICON).fill(color).inert());
        }
        let button = takes_drops(button, bar, move |point| {
            if center && (point.x - point.w / 2.0).abs() <= point.w / 6.0 {
                Target::Center(area)
            } else {
                Target::Slot((area, index + usize::from(point.x > point.w / 2.0)))
            }
        });
        parts.push((item, button));
    }
    if items.is_empty() {
        let over = drop == Some(Target::Slot((area, 0)));
        let slot = el()
            .key(format!("toolbar-{}-slot", area.config_key()))
            .size(theme::ICON_BUTTON, theme::ICON_BUTTON)
            .radius(theme::ICON_BUTTON_RADIUS)
            .border(
                1.0,
                if over {
                    theme.tab_drop_indicator
                } else {
                    theme.control_border
                },
            )
            .label("Empty toolbar area");
        parts.push((ToolbarItem::Back, slot));
    }
    let row = arrange(area, bar, parts, true, spacer, theme::ICON_BUTTON);
    Some(takes_drops(row, bar, move |_| Target::Slot((area, last))))
}

/// Lays out `area`'s row from its items and the elements built for them. In the sidebar,
/// spacers take the room the buttons leave. The first spacer and the buttons before it share one
/// end of the row with the last spacer and the buttons after it, so two spacers put the buttons
/// between them at the center, each spacer at least `spacer` wide. A horizontal toolbar keeps
/// each spacer a narrow gap. While `customizing`, the gaps around an end's buttons take drops
/// beside them.
fn arrange(
    area: ToolbarArea,
    bar: Bar,
    parts: Vec<(ToolbarItem, El)>,
    customizing: bool,
    spacer: f32,
    dock_width: f32,
) -> El {
    let size = RowSize::measure(parts.iter().map(|&(item, _)| item));
    let row = area_row(area, bar);
    let spacers: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter(|(_, (item, _))| *item == ToolbarItem::Spacer)
        .map(|(index, _)| index)
        .collect();
    let mut parts: Vec<El> = parts
        .into_iter()
        .map(|(item, part)| match item {
            ToolbarItem::Spacer => part.min_w(spacer),
            _ => part,
        })
        .collect();
    let (Bar::Vertical, Some(&first), Some(&last)) = (bar, spacers.first(), spacers.last()) else {
        return row.children(parts);
    };
    // The two ends take the same room, so what lies between them is centred.
    let balance = size.balanced_ends(spacer, dock_width);
    let minimum = balance.map_or_else(|| size.start_width(spacer, dock_width), |(a, b)| a.max(b));
    let end = |name: &str, children: Vec<El>, at: usize| {
        let end = elaris_ui::row()
            .key(format!("toolbar-{}-{name}", area.config_key()))
            .h(theme::ICON_BUTTON)
            .gap(theme::NAV_GAP)
            .center_y()
            .grow(1.0)
            .min_w(minimum)
            .children(children);
        if customizing {
            takes_drops(end, bar, move |_| Target::Slot((area, at)))
        } else {
            end
        }
    };
    let tail = (first != last).then(|| parts.split_off(last));
    let middle = parts.split_off(first + 1);
    let row = row.child(end("start", parts, first)).children(middle);
    match tail {
        Some(tail) => row.child(end("end", tail, last + 1)),
        None => row,
    }
}

/// The buttons `area` holds in `bar`. A hidden sidebar's toolbar keeps the start area of the
/// vertical layout and ends like the horizontal one.
fn area_items(state: &AppState, area: ToolbarArea, bar: Bar) -> &[ToolbarItem] {
    if state.collapsed_bar() && bar == Bar::Horizontal && area == ToolbarArea::End {
        state.settings.horizontal_toolbar.area(area)
    } else {
        state.toolbar().area(area)
    }
}

/// Whether a hidden sidebar's toolbar already shows `item`, so that `area` leaves it out: its end
/// skips what its start has, and the floating sidebar's bottom row skips what its end has.
fn shown_elsewhere(state: &AppState, area: ToolbarArea, bar: Bar, item: ToolbarItem) -> bool {
    if !state.collapsed_bar() || area != ToolbarArea::End || item == ToolbarItem::Spacer {
        return false;
    }
    match bar {
        Bar::Horizontal => state.settings.toolbar.start.contains(&item),
        // The sidebar's dock of spaces is more than the toolbar's menu of them.
        Bar::Vertical => {
            item != ToolbarItem::Spaces && state.settings.horizontal_toolbar.end.contains(&item)
        }
    }
}

/// Buttons the current layout and settings leave visible, at their original indices.
fn visible_items(
    state: &AppState,
    area: ToolbarArea,
    bar: Bar,
) -> impl Iterator<Item = (usize, ToolbarItem)> + '_ {
    area_items(state, area, bar)
        .iter()
        .copied()
        .enumerate()
        .filter(move |&(_, item)| !shown_elsewhere(state, area, bar, item))
        .filter(move |&(_, item)| match item {
            ToolbarItem::SidebarToggle => !state.horizontal_tabs(),
            ToolbarItem::Spaces => state.has_spaces(),
            ToolbarItem::Back | ToolbarItem::Forward | ToolbarItem::Reload => {
                !state.compact_toolbar()
            }
            ToolbarItem::Downloads => crate::ui::downloads::trigger_visible(state),
            ToolbarItem::Extensions => {
                bar == Bar::Horizontal || visible_pins(state, false).next().is_some()
            }
            _ => true,
        })
}

/// A horizontal toolbar also has no spacer at either end or beside another.
fn shown(state: &AppState, area: ToolbarArea, bar: Bar) -> Vec<(usize, ToolbarItem)> {
    let mut shown: Vec<_> = visible_items(state, area, bar)
        .flat_map(|(index, item)| {
            let copies = match item {
                ToolbarItem::Extensions if bar == Bar::Vertical => {
                    visible_pins(state, false).count()
                }
                _ => 1,
            };
            std::iter::repeat_n((index, item), copies)
        })
        .collect();
    if bar == Bar::Horizontal {
        let spacer = |&(_, item): &(usize, ToolbarItem)| item == ToolbarItem::Spacer;
        shown.dedup_by(|a, b| spacer(a) && spacer(b));
        if shown.last().is_some_and(spacer) {
            shown.pop();
        }
        if shown.first().is_some_and(spacer) {
            shown.remove(0);
        }
    }
    shown
}

/// Whether `area` shows anything but spacers in the vertical layout.
pub(in crate::ui) fn has_buttons(state: &AppState, area: ToolbarArea) -> bool {
    visible_items(state, area, Bar::Vertical).any(|(_, item)| item != ToolbarItem::Spacer)
}

/// The width of `count` buttons side by side.
fn buttons_width(count: usize) -> f32 {
    (count as f32 * (theme::ICON_BUTTON + theme::NAV_GAP) - theme::NAV_GAP).max(0.0)
}

/// Sidebar width is checked on every poll. Count visible items without allocating a row.
#[derive(Default)]
struct RowSize {
    items: usize,
    spacers: usize,
    docks: usize,
    first: Option<usize>,
    last: Option<usize>,
    start_docks: usize,
    end_docks: usize,
}

impl RowSize {
    fn measure(items: impl Iterator<Item = ToolbarItem>) -> Self {
        let mut size = Self::default();
        for item in items {
            match item {
                ToolbarItem::Spacer => {
                    size.first.get_or_insert(size.items);
                    size.last = Some(size.items);
                    size.spacers += 1;
                    size.end_docks = 0;
                }
                ToolbarItem::Spaces => {
                    size.docks += 1;
                    if size.first.is_none() {
                        size.start_docks += 1;
                    }
                    size.end_docks += 1;
                }
                _ => {}
            }
            size.items += 1;
        }
        size
    }

    fn start_width(&self, spacer: f32, dock: f32) -> f32 {
        self.first.map_or(0.0, |first| {
            buttons_width(first + 1) - (theme::ICON_BUTTON - spacer)
                + self.start_docks as f32 * (dock - theme::ICON_BUTTON)
        })
    }

    fn balanced_ends(&self, spacer: f32, dock: f32) -> Option<(f32, f32)> {
        let (first, last) = (self.first?, self.last?);
        (first != last).then(|| {
            (
                self.start_width(spacer, dock),
                buttons_width(self.items - last) - (theme::ICON_BUTTON - spacer)
                    + self.end_docks as f32 * (dock - theme::ICON_BUTTON),
            )
        })
    }

    fn width(&self, spacer: f32, dock: f32, bar: Bar) -> f32 {
        let unbalanced = buttons_width(self.items)
            - self.spacers as f32 * (theme::ICON_BUTTON - spacer)
            + self.docks as f32 * (dock - theme::ICON_BUTTON);
        let extra = if bar == Bar::Vertical {
            self.balanced_ends(spacer, dock)
                .map_or(0.0, |(a, b)| (a - b).abs())
        } else {
            0.0
        };
        unbalanced + extra
    }

    /// Use the first spacer width that fits the widest sidebar, or zero for crowded rows.
    fn spacer_width(&self, reserved: Option<f32>, widths: &[f32], dock: f32, bar: Bar) -> f32 {
        widths
            .iter()
            .copied()
            .find(|&spacer| {
                reserved.is_none_or(|reserved| {
                    reserved + self.width(spacer, dock, bar) <= theme::SIDEBAR_MAX_WIDTH
                })
            })
            .unwrap_or(0.0)
    }

    /// While customizing, a spacer is a button wide to grab where it fits.
    fn customize_spacer(&self, reserved: Option<f32>, bar: Bar) -> f32 {
        self.spacer_width(
            reserved,
            &[theme::ICON_BUTTON, SPACER],
            theme::ICON_BUTTON,
            bar,
        )
    }

    /// Find a dock width using the same balanced-row model as layout and minimum sidebar width.
    /// The minimum keeps every Space visible and clickable even in an overfull saved layout.
    fn dock_width(&self, budget: Option<f32>, spacer: f32, minimum: f32, maximum: f32) -> f32 {
        let Some(budget) = budget else { return maximum };
        let fits = |dock| self.width(spacer, dock, Bar::Vertical) <= budget;
        if fits(maximum) {
            return maximum;
        }
        let (mut low, mut high) = (minimum, maximum);
        for _ in 0..12 {
            let mid = (low + high) / 2.0;
            if fits(mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
        low
    }
}

fn minimum_dock_width(state: &AppState, bar: Bar) -> f32 {
    if bar == Bar::Vertical {
        state.browser.spaces().len() as f32 * theme::SPACE_DOT_SQUEEZED
    } else {
        theme::ICON_BUTTON
    }
}

fn row_padding(state: &AppState) -> f32 {
    crate::ui::sidebar::leading_padding(state)
        + crate::ui::sidebar::trailing_padding(state)
        + 2.0 * theme::ICON_BUTTON_INSET
}

/// A row being customized keeps a drop slot even when empty.
fn customize_width(items: &[ToolbarItem], reserved: Option<f32>) -> f32 {
    let size = RowSize::measure(items.iter().copied());
    size.width(
        size.customize_spacer(reserved, Bar::Vertical),
        theme::ICON_BUTTON,
        Bar::Vertical,
    )
    .max(theme::ICON_BUTTON)
}

/// The width an area takes in a horizontal toolbar, each button with the gap after it, for rows
/// that lay out by measure.
pub(in crate::ui) fn area_width(state: &AppState, area: ToolbarArea) -> f32 {
    let items = area_items(state, area, Bar::Horizontal);
    let step = theme::ICON_BUTTON + theme::NAV_GAP;
    if state.toolbar_customize.is_some() {
        return items.len().max(1) as f32 * step;
    }
    shown(state, area, Bar::Horizontal)
        .into_iter()
        .map(|(_, item)| match item {
            ToolbarItem::Spacer => SPACER + theme::NAV_GAP,
            ToolbarItem::Extensions => step + horizontal_pin_width(state),
            _ => step,
        })
        .sum()
}

/// Makes a sidebar row note how much of the sidebar's width it can't use, which sets how many
/// buttons it has room for and how narrow the sidebar can get.
pub(in crate::ui) fn measure(row: El, area: ToolbarArea) -> El {
    row.on_layout_tx(move |state: &mut AppState, [_, _, width, _], tx| {
        let previous = state.sidebar.toolbar_reserved[area as usize];
        let reserved = state.sidebar.width - width;
        let has_dock = state.toolbar_customize.is_none()
            && state.has_spaces()
            && state.toolbar().area(area).contains(&ToolbarItem::Spaces);
        let changed = previous.is_none_or(|old| (old - reserved).abs() >= 0.5);
        // For a dock, compare to the last committed budget so successive small changes
        // accumulate instead of leaving the dock indefinitely sized for an old width.
        if !has_dock || changed {
            state.sidebar.toolbar_reserved[area as usize] = Some(reserved);
        }
        if state.sidebar.width < sidebar_min_width(state) {
            // The next poll widens the sidebar.
            tx.wake_after(std::time::Duration::ZERO);
        }
        // Rebuild for a changed dock budget, not every layout callback during a sidebar drag.
        if !has_dock || !changed {
            tx.live_only();
        }
    })
}

/// How much of the sidebar's width `area`'s row can't use, or `None` for a row outside it.
fn reserved(state: &AppState, area: ToolbarArea) -> Option<f32> {
    if area == ToolbarArea::Start && !header::start_in_sidebar(state) {
        return None;
    }
    state.sidebar.toolbar_reserved[area as usize]
}

/// The narrowest the sidebar can get with every button in its rows in view.
pub(crate) fn sidebar_min_width(state: &AppState) -> f32 {
    [ToolbarArea::Start, ToolbarArea::End]
        .into_iter()
        .filter_map(|area| {
            let items = state.toolbar().area(area);
            let reserved = reserved(state, area)?;
            let width = if state.toolbar_customize.is_some() {
                customize_width(items, Some(reserved))
            } else {
                let size = RowSize::measure(visible_items(state, area, Bar::Vertical).flat_map(
                    |(_, item)| {
                        let copies = if item == ToolbarItem::Extensions {
                            visible_pins(state, false).count()
                        } else {
                            1
                        };
                        std::iter::repeat_n(item, copies)
                    },
                ));
                let dock = minimum_dock_width(state, Bar::Vertical);
                size.width(
                    size.spacer_width(Some(reserved), &[SPACER], dock, Bar::Vertical),
                    dock,
                    Bar::Vertical,
                )
            };
            Some(reserved + width)
        })
        .fold(theme::SIDEBAR_MIN_WIDTH, f32::max)
        .min(theme::SIDEBAR_MAX_WIDTH)
}

/// Whether dropping `dragged` at `to` leaves its sidebar row room for every button. A row with
/// no room left still takes a drop that makes it no wider.
fn fits(state: &AppState, dragged: Dragged, to: Target, bar: Bar) -> bool {
    let (Target::Slot((area, _)) | Target::Center(area)) = to;
    if bar == Bar::Horizontal {
        let mut toolbar = state.toolbar().clone();
        let slots = |toolbar: &elaris_core::settings::Toolbar| {
            toolbar.start.len().max(1) + toolbar.end.len().max(1)
        };
        let before = slots(&toolbar);
        to.place(&mut toolbar, dragged);
        let width = state
            .sidebar
            .horizontal_strip_width
            .unwrap_or(theme::WINDOW_MIN_SIZE.0);
        let reserve = theme::TOOLBAR_ADDRESS_MIN
            + if state.compact_tabs() {
                theme::HORIZONTAL_COMPACT_TAB + theme::ROW_HEIGHT + 6.0 * theme::ICON_BUTTON
            } else {
                2.0 * theme::HORIZONTAL_VIEWPORT_INSET
            };
        return slots(&toolbar) <= before || buttons_width(slots(&toolbar)) + reserve <= width;
    }
    let (Bar::Vertical, Some(reserved)) = (bar, reserved(state, area)) else {
        return true;
    };
    let mut toolbar = state.toolbar().clone();
    let before = customize_width(toolbar.area(area), Some(reserved));
    to.place(&mut toolbar, dragged);
    let after = customize_width(toolbar.area(area), Some(reserved));
    after <= before || after <= state.sidebar.width - reserved + 0.5
}

fn area_row(area: ToolbarArea, bar: Bar) -> El {
    let row = row()
        .key(format!("toolbar-{}", area.config_key()))
        .h(theme::ICON_BUTTON)
        .gap(theme::NAV_GAP)
        .center_y();
    // The sidebar's rows have room for spacers to share: all of the bottom row, and what the
    // top row's other contents leave.
    match (bar, area) {
        (Bar::Vertical, ToolbarArea::End) => row.w_full(),
        (Bar::Vertical, ToolbarArea::Start) => row.grow(1.0).min_w(0.0),
        (Bar::Horizontal, _) => row,
    }
}

/// `item` as `bar` draws it at `index` of `area`.
fn button(
    state: &AppState,
    theme: &Theme,
    item: ToolbarItem,
    area: ToolbarArea,
    bar: Bar,
    index: usize,
    layer: &mut Vec<El>,
) -> El {
    let plain =
        |key, glyph| controls::icon_button(key, item.label(), glyph, theme::ICON_BUTTON, theme);
    match item {
        ToolbarItem::SidebarToggle => header::toggle_button(state, theme),
        ToolbarItem::Back | ToolbarItem::Forward | ToolbarItem::Reload => {
            header::navigation_button(state, theme, item)
        }
        ToolbarItem::NewTab => plain("toolbar-new-tab", &icons::PLUS)
            .command_hint(Shortcut::NewTab)
            .on_press_tx(app::open_new_tab_omnibox),
        ToolbarItem::Downloads => {
            crate::ui::downloads::trigger(state, theme).command_hint(Shortcut::OpenDownloads)
        }
        ToolbarItem::Bookmarks => {
            // The sidebar's bottom row opens its menu upward; every other row sits at the top.
            let up = bar == Bar::Vertical && area == ToolbarArea::End;
            crate::ui::bookmarks::toolbar_button(state, theme, layer, up)
        }
        ToolbarItem::History => plain("toolbar-history", &icons::HISTORY)
            .command_hint(Shortcut::OpenHistory)
            .on_press_tx(app::open_history),
        ToolbarItem::Settings => plain("sidebar-settings", &icons::SETTINGS)
            .command_hint(Shortcut::OpenSettings)
            .on_press_tx(app::open_settings),
        ToolbarItem::Spaces | ToolbarItem::Profile | ToolbarItem::Menu => {
            toolbar_menu(state, theme, item, layer)
        }
        ToolbarItem::Extensions => row()
            .key("horizontal-extensions")
            .center_y()
            .hover_group()
            .radius(theme::ICON_BUTTON_RADIUS)
            .child(
                row()
                    .key("horizontal-extension-pins")
                    .w(horizontal_pin_width(state))
                    .h(theme::ICON_BUTTON)
                    .scroll_x()
                    .clip_soft(0.0)
                    .children(
                        visible_pins(state, false)
                            .map(|pin| pinned_extension_button(state, theme, pin)),
                    ),
            )
            .child(extensions::trigger(state, theme, layer))
            .children((horizontal_pin_width(state) > 0.0).then(|| {
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(theme::ICON_BUTTON_RADIUS)
                    .border(1.0, theme.text_muted.alpha(0.55))
                    .group_opacity(0.0, 1.0)
                    .inert()
                    .a11y_hidden()
            })),
        ToolbarItem::Spacer => {
            let spacer = el().key(key(item, area, index));
            match bar {
                Bar::Vertical => spacer.grow(1.0),
                Bar::Horizontal => spacer.w(SPACER),
            }
        }
    }
}

fn horizontal_pin_width(state: &AppState) -> f32 {
    let width = state
        .sidebar
        .horizontal_strip_width
        .unwrap_or(theme::WINDOW_MIN_SIZE.0);
    let limit = (width / (theme::ICON_BUTTON * 8.0)).floor() as usize;
    let limit = if state.compact_tabs() {
        let step = theme::ICON_BUTTON + theme::NAV_GAP;
        // Count the actual toolbar items without recursively measuring the pin strip itself.
        let fixed: f32 = [ToolbarArea::Start, ToolbarArea::End]
            .into_iter()
            .flat_map(|area| shown(state, area, Bar::Horizontal))
            .map(|(_, item)| {
                if item == ToolbarItem::Spacer {
                    SPACER + theme::NAV_GAP
                } else {
                    step
                }
            })
            .sum();
        #[cfg(elaris_ui = "linux")]
        let controls =
            if crate::app::LinuxDecorations::current() == crate::app::LinuxDecorations::System {
                0.0
            } else {
                (2 + usize::from(state.titlebar.can_minimize())) as f32 * step
            };
        #[cfg(not(elaris_ui = "linux"))]
        // Allow room for the native titlebar inset even when the titlebar has not been measured.
        let controls = 3.0 * step;
        let tab = if width < theme::WINDOW_MIN_SIZE.0 {
            1.0
        } else {
            theme::HORIZONTAL_COMPACT_TAB
        };
        // The compact strip also needs the address field, New Tab, overflow and drag region.
        // Below the normal minimum window width, keep a positive scroll viewport as space allows.
        let reserve = controls
            + 2.0 * theme::HORIZONTAL_VIEWPORT_INSET
            + theme::TOOLBAR_ADDRESS_MIN
            + 2.0 * step
            + theme::ROW_HEIGHT
            + 2.0 * theme::NAV_GAP
            + theme::ROW_PADDING
            + tab;
        limit.min(((width - fixed - reserve).max(0.0) / theme::ICON_BUTTON).floor() as usize)
    } else {
        limit
    };
    visible_pins(state, false).take(limit).count() as f32 * theme::ICON_BUTTON
}

fn toolbar_menu(state: &AppState, theme: &Theme, item: ToolbarItem, layer: &mut Vec<El>) -> El {
    use crate::ui::components::menu::{Menu, MenuItem, layout_presets};
    let key = match item {
        ToolbarItem::Spaces => "toolbar-spaces",
        ToolbarItem::Profile => "toolbar-profile",
        _ => "toolbar-menu",
    };
    let open = state.open_dropdown == Some(key);
    let trigger = controls::icon_button(
        key,
        item.label(),
        glyph(item).unwrap(),
        theme::ICON_BUTTON,
        theme,
    )
    .on_press(move |state: &mut AppState| {
        if open {
            state.open_dropdown = None;
        } else {
            state.open_keyed_dropdown(key);
        }
    });
    let mut menu = Menu::new(key)
        .trigger(trigger)
        .open(open)
        .placement(elaris_ui::Side::Bottom, elaris_ui::Align::End)
        .on_close(|state: &mut AppState| state.open_dropdown = None);
    if open {
        match item {
            ToolbarItem::Profile => {
                for profile in state.profile_list() {
                    let id = profile.id;
                    menu = menu.item(
                        MenuItem::new(profile.name.clone())
                            .checked(
                                state
                                    .window_profile_info()
                                    .is_some_and(|current| current.id == id),
                            )
                            .disabled(profile.state != elaris_core::profiles::ProfileState::Active)
                            .on_select_tx(move |state, tx| {
                                state.open_dropdown = None;
                                state.switch_to_profile(id, tx);
                            }),
                    );
                }
                menu = menu.item(MenuItem::new("New Profile…").on_select(|state| {
                    state.open_dropdown = None;
                    state.edit_profile(None);
                }));
            }
            ToolbarItem::Spaces => {
                for space in state.browser.spaces().all() {
                    let id = space.id;
                    menu = menu.item(
                        MenuItem::new(space.name.clone())
                            .checked(state.browser.active_space() == id)
                            .on_select_tx(move |state, tx| {
                                state.open_dropdown = None;
                                state.switch_space(id, tx);
                            }),
                    );
                }
                menu = menu.item(MenuItem::new("New Space…").on_select_tx(|state, tx| {
                    state.open_dropdown = None;
                    state.open_space_editor(None, tx);
                }));
            }
            _ => {
                menu = layout_presets(state, menu, |state| state.open_dropdown = None)
                    .item(
                        MenuItem::new("Customize Toolbar…").on_select_tx(|state, tx| {
                            state.open_dropdown = None;
                            state.open_toolbar_customize(tx);
                        }),
                    )
                    .item(MenuItem::new("History").on_select_tx(|state, tx| {
                        state.open_dropdown = None;
                        app::open_history(state, tx);
                    }))
                    .item(MenuItem::new("Settings").on_select_tx(|state, tx| {
                        state.open_dropdown = None;
                        app::open_settings(state, tx);
                    }));
            }
        }
    }
    menu.build(state, theme, layer)
}

fn key(item: ToolbarItem, area: ToolbarArea, index: usize) -> String {
    if item == ToolbarItem::Spacer {
        format!("toolbar-spacer-{}-{index}", area.config_key())
    } else {
        format!("toolbar-{}", item.config_key())
    }
}

fn glyph(item: ToolbarItem) -> Option<&'static Icon> {
    Some(match item {
        ToolbarItem::SidebarToggle => &icons::SIDEBAR,
        ToolbarItem::Back => &icons::BACK,
        ToolbarItem::Forward => &icons::FORWARD,
        ToolbarItem::Reload => &icons::RELOAD,
        ToolbarItem::NewTab => &icons::PLUS,
        ToolbarItem::Downloads => &icons::DOWNLOAD,
        ToolbarItem::Bookmarks => &icons::STAR,
        ToolbarItem::History => &icons::HISTORY,
        ToolbarItem::Settings => &icons::SETTINGS,
        ToolbarItem::Spaces => &icons::SPACES,
        ToolbarItem::Extensions => &icons::EXTENSION,
        ToolbarItem::Profile => &icons::PERSON,
        ToolbarItem::Menu => &icons::MORE,
        ToolbarItem::Spacer => return None,
    })
}

/// A button as Customize Toolbar shows it, on a faint fill that marks it movable. A spacer shows
/// as an outline, sharing its row's room in the sidebar.
fn customize_button(
    theme: &Theme,
    item: ToolbarItem,
    area: ToolbarArea,
    bar: Bar,
    index: usize,
) -> El {
    let key = key(item, area, index);
    let button = match glyph(item) {
        Some(glyph) => {
            controls::icon_button_style(&key, item.label(), glyph, theme::ICON_BUTTON, theme)
        }
        None => {
            let space = el()
                .key(key)
                .h(theme::ICON_BUTTON)
                .radius(theme::ICON_BUTTON_RADIUS)
                .border(1.0, theme.control_border)
                .label(item.label())
                .help(item.label());
            if bar == Bar::Vertical {
                space.grow(1.0)
            } else {
                space.w(theme::ICON_BUTTON)
            }
        }
    };
    button.fill(theme.hover)
}

/// The accent line in the gap before a button, or after the last one.
fn drop_line(theme: &Theme, before: bool) -> El {
    let offset = -(theme::NAV_GAP + DROP_LINE) / 2.0;
    let (left, right) = if before {
        (Some(offset), None)
    } else {
        (None, Some(offset))
    };
    el().key(if before {
        "toolbar-drop-before"
    } else {
        "toolbar-drop-after"
    })
    .pin(left, Some(0.0), right, Some(0.0))
    .w(DROP_LINE)
    .radius(DROP_LINE / 2.0)
    .fill(theme.tab_drop_indicator)
    .inert()
    .a11y_hidden()
}

fn drags(source: El, dragged: Dragged) -> El {
    source
        .drag_payload(dragged)
        .on_payload_drag_start(move |state: &mut AppState, _, tx: &mut Tx| {
            if let Some(customizing) = &mut state.toolbar_customize {
                customizing.dragging = Some((dragged, None));
                tx.animated();
            }
        })
        .on_payload_drag_end(|state: &mut AppState, _, tx: &mut Tx| {
            if let Some(customizing) = &mut state.toolbar_customize {
                customizing.dragging = None;
                customizing.drop = None;
                tx.animated();
            }
        })
}

/// Makes `target` take dragged buttons into `area`, at the index `at` gives for the pointer,
/// where `bar`'s row has room for them.
fn takes_drops(target: El, bar: Bar, at: impl Fn(&PointerEvent) -> Target + Copy + 'static) -> El {
    target
        .accepts_payload(ours)
        .on_payload_hover(move |state: &mut AppState, hover: &PayloadHover, _| {
            let dragged = state
                .toolbar_customize
                .as_ref()
                .and_then(|customizing| customizing.dragging);
            let Some((dragged, _)) = dragged else {
                return;
            };
            let room = |point: &PointerEvent| {
                let to = at(point);
                fits(state, dragged, to, bar).then_some(to)
            };
            let drop = hover.point().as_ref().and_then(room);
            follow(state, hover, |_| drop);
        })
        .on_payload_drop_as(
            move |state: &mut AppState, &dragged: &Dragged, point, tx: &mut Tx| {
                let to = at(&point);
                if fits(state, dragged, to, bar) {
                    state.edit_toolbar(|toolbar| to.place(toolbar, dragged));
                }
                tx.animated();
            },
        )
}

/// Whether `payload` is a button this window is dragging. Each window tracks only its own drag,
/// so a button dragged in from another window is refused rather than placed unseen.
fn ours(state: &AppState, payload: &DragPayload) -> bool {
    payload.is::<Dragged>()
        && state
            .toolbar_customize
            .as_ref()
            .is_some_and(|customizing| customizing.dragging.is_some())
}

/// Tracks the pointer for the dragged button and the place a drop at it would take.
fn follow(
    state: &mut AppState,
    hover: &PayloadHover,
    drop: impl FnOnce(&PointerEvent) -> Option<Target>,
) {
    let Some(customizing) = &mut state.toolbar_customize else {
        return;
    };
    let point = hover.point();
    customizing.drop = point.as_ref().and_then(drop);
    if let (Some((_, pointer)), Some(point)) = (&mut customizing.dragging, point) {
        *pointer = Some([point.window_x, point.window_y]);
    }
}

/// Lets a dragged button follow the pointer over the whole window, `window` being its root.
pub(in crate::ui) fn track_drags(state: &AppState, window: El) -> El {
    if state.toolbar_customize.is_none() {
        return window;
    }
    window.accepts_payload(ours).on_payload_hover(
        |state: &mut AppState, hover: &PayloadHover, _| {
            follow(state, hover, |_| None);
        },
    )
}

/// The page area while customizing: every button as a tile to drag onto the toolbar, and the
/// place to drop one to take it off. The dragged button follows the pointer in `overlays`.
pub(in crate::ui) fn workbench(state: &AppState, theme: &Theme, overlays: &mut Vec<El>) -> El {
    let customizing = state.toolbar_customize.as_ref();
    let dragging = customizing.and_then(|customizing| customizing.dragging);
    if let Some((dragged, Some([x, y]))) = dragging {
        overlays.push(ghost(theme, dragged.item, x, y));
    }
    let kit = theme.kit(theme.page);
    let actions = row()
        .gap(space::S2)
        .child(
            Button::new("Reset")
                .variant(ButtonVariant::Neutral)
                .on_press(|state: &mut AppState| state.reset_toolbar())
                .build(&kit),
        )
        .child(
            Button::new("Done")
                .variant(ButtonVariant::Submit)
                .on_press_tx(AppState::close_toolbar_customize)
                .build(&kit),
        );
    let heading = row()
        .w_full()
        .gap(space::S3)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::S1)
                .child(
                    text("Customize Toolbar")
                        .font(type_::TITLE)
                        .color(theme.text),
                )
                .child(
                    text("Drag a button onto the toolbar. Drag one back here to hide it.")
                        .font(type_::BODY)
                        .color(theme.text_muted)
                        .wrap(),
                ),
        )
        .child(actions);
    let mut groups = col()
        .key("toolbar-workbench-groups")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::S6)
        .scroll(ScrollSpec::default());
    for (name, items) in GROUPS {
        let mut tiles = row().w_full().flex_wrap().gap(space::S2);
        for &item in items {
            if state.horizontal_tabs() && item == ToolbarItem::SidebarToggle {
                continue;
            }
            tiles = tiles.child(tile(
                state,
                theme,
                item,
                dragging.map(|(dragged, _)| dragged),
            ));
        }
        groups = groups.child(
            col()
                .w_full()
                .gap(space::S2)
                .child(text(name).font(type_::LABEL).color(theme.text_muted))
                .child(tiles),
        );
    }
    let board = col()
        .key("toolbar-workbench")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .padding(space::S6)
        .gap(space::S6)
        .fill(theme.page)
        .radius(state.page_radius())
        .child(heading)
        .child(groups);
    board
        .accepts_payload(ours)
        .on_payload_hover(|state: &mut AppState, hover: &PayloadHover, _| {
            follow(state, hover, |_| None);
        })
        .on_payload_drop_as(|state: &mut AppState, &dragged: &Dragged, _, tx: &mut Tx| {
            state.edit_toolbar(|toolbar| toolbar.remove(dragged.item, dragged.from));
            tx.animated();
        })
}

/// A button on the workbench. One already on the toolbar dims, and still drags to move it. A
/// spacer never dims: a row takes as many as it has room for.
fn tile(state: &AppState, theme: &Theme, item: ToolbarItem, dragging: Option<Dragged>) -> El {
    let dragged = Dragged { item, from: None };
    let placed = item != ToolbarItem::Spacer && state.toolbar().contains(item);
    let mark = match glyph(item) {
        Some(glyph) => icon(glyph, theme::ICON).color(theme.icon),
        None => el()
            .size(theme::ICON * 1.75, theme::ICON * 0.75)
            .radius(theme::ICON_BUTTON_RADIUS / 2.0)
            .border(1.5, theme.icon),
    };
    let tile = col()
        .key(format!("toolbar-tile-{}", item.config_key()))
        .size(TILE, TILE * 0.8)
        .center()
        .gap(space::S2)
        .radius(theme::ICON_BUTTON_RADIUS * 1.5)
        .fill(theme.hover)
        .hover(theme.press)
        .border(1.0, theme.control_border)
        .label(item.label())
        .child(mark)
        .child(
            text(item.label())
                .font(type_::LABEL)
                .color(theme.text)
                .single_line(),
        )
        .opacity(if dragging == Some(dragged) {
            0.35
        } else if placed {
            0.5
        } else {
            1.0
        });
    drags(
        if placed {
            tile.help("On the toolbar. Drag to move it.")
        } else {
            tile.help("Drag onto the toolbar")
        },
        dragged,
    )
}

/// The button under the pointer while it drags. It sticks to the pointer, never springs after it.
fn ghost(theme: &Theme, item: ToolbarItem, x: f32, y: f32) -> El {
    let size = theme::ICON_BUTTON;
    let ghost = el()
        .key("toolbar-drag-ghost")
        .absolute(x - size / 2.0, y - size / 2.0)
        .size(size, size)
        .center()
        .radius(theme::ICON_BUTTON_RADIUS)
        .fill(theme.settings_surface)
        .border(1.0, theme.control_border)
        .shadow(4.0, 12.0, theme.overlay_shadow)
        .instant_changes()
        .inert()
        .a11y_hidden();
    match glyph(item) {
        Some(glyph) => ghost.child(icon(glyph, theme::ICON).color(theme.icon)),
        None => ghost.w(size * 2.0),
    }
}

fn visible_pins(state: &AppState, address_bar: bool) -> impl Iterator<Item = usize> + '_ {
    state
        .settings
        .pinned_extensions
        .iter()
        .enumerate()
        .filter(move |(index, pin)| {
            (pin.address_bar && !state.horizontal_tabs()) == address_bar
                && state.extension_actions_allowed()
                && (!state.browser.private || state.pinned_extension_target(*index).is_some())
        })
        .map(|(index, _)| index)
}

pub(super) fn address_pins<'a>(
    state: &'a AppState,
    theme: &'a Theme,
) -> impl Iterator<Item = El> + 'a {
    visible_pins(state, true).map(move |index| pinned_extension_button(state, theme, index))
}

fn pinned_extension_button(state: &AppState, theme: &Theme, index: usize) -> El {
    let Some(pin) = state.settings.pinned_extensions.get(index) else {
        return el();
    };
    let live = state
        .pinned_extension_target(index)
        .map(|(_, button)| button);
    let key = format!("toolbar-pinned-extension-{}", pin.id);
    let inactive = state
        .browser
        .active_tab()
        .is_none_or(|tab| tab.is_internal());
    let image = if inactive {
        state.inactive_extension_icon(&pin.id)
    } else {
        live.as_ref()
            .and_then(|button| button.icon.as_ref())
            .or_else(|| state.pinned_extension_icon(&pin.id))
    };
    let glyph = match image {
        Some(icon) => el().size(theme::ICON, theme::ICON).pixels(icon),
        None => icon(&icons::EXTENSION, theme::ICON).color(theme.icon),
    };
    let button =
        controls::icon_button_frame(&key, &pin.name, theme::ICON_BUTTON, theme).child(glyph);
    if inactive {
        return crate::ui::components::widgets::block_pointer(button.disabled(true)).opacity(0.65);
    }
    let button = crate::ui::components::hover_highlight::attach(button)
        .on_press_tx(move |state: &mut AppState, tx| state.press_pinned_extension(index, tx));
    if live.is_some_and(|button| !button.enabled) {
        button.opacity(theme.disabled_opacity)
    } else {
        button
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    use elaris_ui::{Cx, Env, Runtime};

    #[test]
    fn balanced_row_width_includes_the_larger_end_twice() {
        use ToolbarItem::*;
        let row =
            RowSize::measure([Spacer, Spaces, Spacer, Settings, History, Bookmarks].into_iter());
        let minimum = 16.0 * theme::SPACE_DOT_SQUEEZED;
        let spacer = row.spacer_width(Some(18.0), &[SPACER], minimum, Bar::Vertical);
        let (left, right) = row.balanced_ends(spacer, minimum).unwrap();
        let minimum_row = row.width(spacer, minimum, Bar::Vertical);
        assert_eq!(
            minimum_row,
            right.max(left) * 2.0 + minimum + 2.0 * theme::NAV_GAP
        );
        let dock = row.dock_width(
            Some(minimum_row),
            spacer,
            minimum,
            16.0 * theme::SPACE_CELL_MAX,
        );
        assert_eq!(dock, minimum);
        assert_eq!(row.dock_width(Some(0.0), spacer, minimum, 384.0), minimum);
        assert_eq!(row.dock_width(None, spacer, minimum, 384.0), 384.0);
    }

    #[test]
    fn toolbar_announces_current_bindings_and_drops_reload_when_loading() {
        let mut state = AppState::new(Some("example.org"));
        let tab = state.browser.active_tab().unwrap().id();
        state.browser.tab_mut(tab).unwrap().loading = false;
        let mut runtime = Runtime::new(
            state,
            |state: &AppState, _: &mut Cx<AppState>| {
                let theme = theme::for_settings(&state.settings, false);
                row().children(
                    [
                        ToolbarItem::NewTab,
                        ToolbarItem::SidebarToggle,
                        ToolbarItem::Reload,
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(index, item)| {
                        button(
                            state,
                            &theme,
                            item,
                            ToolbarArea::Start,
                            Bar::Vertical,
                            index,
                            &mut Vec::new(),
                        )
                    }),
                )
            },
            (400.0, 80.0),
            Env::default(),
        );
        runtime.frame(0.0);
        let tree = runtime.accessibility_tree();
        for (key, command) in [
            ("toolbar-new-tab", Shortcut::NewTab),
            ("toggle-sidebar", Shortcut::ToggleSidebar),
            ("reload", Shortcut::Reload),
        ] {
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.author_id() == Some(key))
                .unwrap();
            assert_eq!(node.keyboard_shortcut().unwrap(), command.hint().unwrap());
        }
        runtime.update(|state, _| state.browser.tab_mut(tab).unwrap().loading = true);
        runtime.frame(0.1);
        let tree = runtime.accessibility_tree();
        let (_, stop) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Stop loading"))
            .unwrap();
        assert_eq!(stop.keyboard_shortcut(), None);
    }
}
