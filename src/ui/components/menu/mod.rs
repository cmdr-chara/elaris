// SPDX-License-Identifier: GPL-3.0-only

//! Menus, context menus and dropdowns. The panel is a rounded container with its rows inset
//! inside it, as the Settings category list is, and its hover fills are concentric with its
//! corners. Opening reveals the panel and staggers its rows from the trigger edge; an icon may play
//! its animated glyph while its row is hovered.
//!
//! The builder mirrors the subset of Rune Kit's menu the browser uses, so call sites only change
//! their import. Rune Kit draws its own surface and rows, which these must replace to animate.
//!
//! | Module | Holds |
//! |---|---|
//! | `item` | One row: icon slot, label, tick, hover and press |
//! | `surface` | The panel, its entrance, anchoring beside a trigger and dismissal |
//! | `highlight` | Tracks the hovered or focused row for animated icons |
//! | `popover`, `dropdown` | The two other surfaces built on the same panel |

mod dropdown;
mod highlight;
mod item;
mod layout;
mod native;
mod popover;
mod submenu;
mod surface;

use std::rc::Rc;

use elaris_ui::tok::type_;
use elaris_ui::{Align, El, PointerPress, Side, Stagger, Vec2, col, el, row, text};
use elaris_ui_kit::popover as kit_popover;

use crate::app::AppState;
use crate::ui::theme::{self, Theme};

pub(crate) use dropdown::Dropdown;
pub(crate) use highlight::poll as poll_highlight;
pub(crate) use item::MenuItem;
pub(crate) use layout::layout_presets;
pub(crate) use native::{enabled as native_menus, present as present_native};
pub(crate) use popover::Popover;
use surface::Anchored;
#[cfg(not(elaris_ui = "macos"))]
pub(crate) use surface::origin;
pub(crate) use surface::{dismissal, reveal, surface};

/// Applies a stored handler to a row or panel. Keeps the state type out of [`Menu`] and
/// [`MenuItem`], which take closures over any state.
pub(crate) type Apply = Box<dyn FnOnce(El) -> El>;

/// Closes a menu, as pressing outside it or choosing a row does.
type Close = Rc<dyn Fn(&mut AppState)>;

pub(crate) struct Menu {
    key: String,
    trigger: Option<El>,
    entries: Vec<Entry>,
    open: bool,
    /// The window point a context menu opens at. Otherwise the menu opens beside its trigger.
    at: Option<(f32, f32)>,
    /// The window height, used to choose which side a point-anchored menu opens on.
    window_height: Option<f32>,
    side: Side,
    align: Align,
    min_width: f32,
    /// The scrim behind an open menu, and the Escape handler for its panel.
    dismiss: Option<(El, Apply)>,
    close: Option<Close>,
    /// Whether the platform draws the menu where it has one. See [`Menu::native`].
    native: bool,
    /// The band above the rows, and what leads the rows inside the body card below it.
    header: Option<(El, El)>,
    /// What keyboard focus returns to when the menu closes. See [`Menu::focus_return`].
    return_to: Option<String>,
    /// A field above the rows that stays put while they scroll, such as a search field.
    search: Option<El>,
}

pub(crate) enum Entry {
    Item(Box<MenuItem>),
    Separator,
    /// A muted heading over the rows after it, stepped in by its levels.
    Label(String, usize),
    Submenu(Box<Submenu>),
}

/// A row that opens a panel of its own beside the menu, with its own rows and, for a long list,
/// a field above them that stays put while they scroll.
/// The rows under a menu's search field. Its Down key focuses this, which lands on the first
/// row that can be picked.
pub(crate) const SEARCH_RESULTS: &str = "menu-search-results";

pub(crate) struct Submenu {
    title: String,
    entries: Vec<Entry>,
    search: Option<El>,
}

impl Submenu {
    pub(crate) fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            entries: Vec::new(),
            search: None,
        }
    }

    pub(crate) fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(Entry::Item(Box::new(item)));
        self
    }

    pub(crate) fn items(self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        items.into_iter().fold(self, Self::item)
    }

    /// A row that opens a further panel. Only a platform menu shows more than one level, so a
    /// window menu's rows inside it are not reachable.
    pub(crate) fn nested(mut self, submenu: Submenu) -> Self {
        self.entries.push(Entry::Submenu(Box::new(submenu)));
        self
    }

    pub(crate) fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    /// A field above the rows, such as a search field, that stays put while they scroll.
    pub(crate) fn search(mut self, field: El) -> Self {
        self.search = Some(field);
        self
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn entries(&self) -> &[Entry] {
        &self.entries
    }
}

/// A menu at a window point, such as where a secondary press landed. Clear the point in
/// `on_close` and in item handlers.
pub(crate) fn context_menu(
    key: impl Into<String>,
    trigger: El,
    point: Option<PointerPress>,
    window_height: f32,
) -> Menu {
    let menu = Menu::new(key)
        .trigger(trigger)
        .open(point.is_some())
        .window_height(window_height);
    match point {
        Some(point) => menu.at(point.x, point.y),
        None => menu,
    }
}

impl Menu {
    pub(crate) fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            trigger: None,
            entries: Vec::new(),
            open: false,
            at: None,
            window_height: None,
            side: Side::Bottom,
            align: Align::Start,
            min_width: theme::MENU_MIN_WIDTH,
            dismiss: None,
            close: None,
            native: false,
            header: None,
            return_to: None,
            search: None,
        }
    }

    pub(crate) fn trigger(mut self, trigger: El) -> Self {
        self.trigger = Some(trigger);
        self
    }

    pub(crate) fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(Entry::Item(Box::new(item)));
        self
    }

    pub(crate) fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    pub(crate) fn submenu(
        self,
        title: impl Into<String>,
        items: impl IntoIterator<Item = MenuItem>,
    ) -> Self {
        self.nested(Submenu::new(title).items(items))
    }

    pub(crate) fn nested(mut self, submenu: Submenu) -> Self {
        self.entries.push(Entry::Submenu(Box::new(submenu)));
        self
    }

    pub(crate) fn group_label(self, label: impl Into<String>) -> Self {
        self.nested_label(label, 0)
    }

    /// A group label stepped in by `levels`, as [`MenuItem::indent`] steps in a row.
    pub(crate) fn nested_label(mut self, label: impl Into<String>, levels: usize) -> Self {
        self.entries.push(Entry::Label(label.into(), levels));
        self
    }

    /// Puts `band` above the rows on the panel itself, and the rows in a raised card led by
    /// `lead`, as the page menu's title and navigation buttons are.
    pub(crate) fn header(mut self, band: El, lead: El) -> Self {
        self.header = Some((band, lead));
        self
    }

    pub(crate) fn search(mut self, field: El) -> Self {
        self.search = Some(field);
        self
    }

    pub(crate) fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Which side of the trigger the menu opens on, and how it aligns along that side. It flips
    /// when it doesn't fit.
    pub(crate) fn placement(mut self, side: Side, align: Align) -> Self {
        self.side = side;
        self.align = align;
        self
    }

    pub(crate) fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub(crate) fn at(mut self, x: f32, y: f32) -> Self {
        self.at = Some((x, y));
        self
    }

    fn window_height(mut self, height: f32) -> Self {
        self.window_height = Some(height);
        self
    }

    /// Pressing outside the menu, or pressing Escape while it has focus, calls `close`.
    pub(crate) fn on_close(mut self, close: impl Fn(&mut AppState) + Clone + 'static) -> Self {
        let close = move |state: &mut AppState| {
            state.open_menu_submenu = None;
            close(state);
        };
        self.dismiss = Some(dismissal(&self.key, close.clone()));
        self.close = Some(Rc::new(close));
        self
    }

    /// Returns focus to the element keyed `key` when the menu closes with focus inside it, in
    /// place of the trigger. A context menu's trigger is empty, so it names what opened it.
    pub(crate) fn focus_return(mut self, key: impl Into<String>) -> Self {
        self.return_to = Some(key.into());
        self
    }

    /// Lets the platform draw this menu, when it opens at a point and the platform has menus of
    /// its own. Give it `on_close`, which the platform menu runs when it is dismissed.
    pub(crate) fn native(mut self) -> Self {
        self.native = true;
        self
    }

    /// Adds the menu to `layer` when open and returns the trigger in its place.
    pub(crate) fn build(mut self, state: &AppState, theme: &Theme, layer: &mut Vec<El>) -> El {
        if let (true, true, Some(at)) = (self.native, native::enabled(), self.at) {
            if self.open {
                native::request(&self.entries, at, self.close.take());
            }
            return self.trigger.take().unwrap_or_else(el);
        }
        if let (Some((_, y)), Some(window_height)) = (self.at, self.window_height) {
            self.side = self.point_side(y, window_height);
        }
        let mut entries = std::mem::take(&mut self.entries);
        let submenu = self
            .open
            .then(|| submenu::active(state, &self.key, &mut entries))
            .flatten();
        let key = self.key.clone();
        let min_width = self.min_width;
        let side = self.side;
        let header = self.header.take();
        let search = self.search.take();
        let trigger = self.anchored().attach(layer, |origin| {
            highlight::track(panel(
                entries,
                (header, search),
                &key,
                min_width,
                state,
                theme,
                (origin, side),
            ))
        });
        layer
            .extend(submenu.map(|(index, items)| submenu::panel(&key, index, items, state, theme)));
        trigger
    }

    /// Matches Rune's fit placement: keep the preferred bottom side when it fits, otherwise use
    /// the top when it fits, then use whichever side has more room for a scrolling menu.
    fn point_side(&self, y: f32, window_height: f32) -> Side {
        let rows_height: f32 = self
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::Separator => 1.0 + 2.0 * theme::MENU_SEPARATOR_GAP,
                Entry::Item(_) | Entry::Label(..) | Entry::Submenu(..) => theme::MENU_ROW_HEIGHT,
            })
            .sum();
        let header_height = if self.header.is_some() {
            theme::MENU_HEADER_TILE
                + 2.0 * theme::MENU_HEADER_PADDING
                + theme::MENU_NAV_HEIGHT
                + theme::MENU_NAV_GAP
                + 2.0 * theme::MENU_INSET
        } else {
            0.0
        };
        let (rows_height, search_height) = if self.search.is_some() {
            (
                rows_height.min(theme::MENU_SEARCH_ROWS * theme::MENU_ROW_HEIGHT),
                theme::FIELD_HEIGHT + theme::MENU_INSET,
            )
        } else {
            (rows_height, 0.0)
        };
        let height = rows_height + header_height + search_height + 2.0 * theme::MENU_INSET;
        let above = (y - theme::MENU_WINDOW_MARGIN).max(0.0);
        let below = (window_height - y - theme::MENU_WINDOW_MARGIN).max(0.0);
        if height <= below || (height > above && below >= above) {
            Side::Bottom
        } else {
            Side::Top
        }
    }

    fn anchored(&mut self) -> Anchored {
        Anchored {
            key: self.key.clone(),
            trigger: self.trigger.take(),
            open: self.open,
            at: self.at.map(|(x, y)| ([x, y, 0.0, 0.0], 0.0)),
            side: self.side,
            align: self.align,
            dismiss: self.dismiss.take(),
            return_to: self.return_to.take(),
        }
    }
}

/// The rows' panel: a rounded container whose content sits inset inside it, under the header
/// and the search field when the menu has them.
pub(crate) fn panel(
    entries: Vec<Entry>,
    (header, search): (Option<(El, El)>, Option<El>),
    key: &str,
    min_width: f32,
    state: &AppState,
    theme: &Theme,
    placement: (Vec2, Side),
) -> El {
    let (origin, side) = placement;
    let reduced = state.reduced_motion();
    let reserve_icon = entries
        .iter()
        .any(|entry| matches!(entry, Entry::Item(item) if item.has_icon()));
    let items = entries
        .iter()
        .filter(|entry| matches!(entry, Entry::Item(_)))
        .count();
    let stagger = Stagger::new(theme::OVERLAY_ROW_STAGGER).from(if side == Side::Top {
        elaris_ui::StaggerFrom::Last
    } else {
        elaris_ui::StaggerFrom::First
    });
    let mut rows = Vec::with_capacity(entries.len());
    let mut item_index = 0;
    for (index, entry) in entries.into_iter().enumerate() {
        rows.push(match entry {
            Entry::Item(item) => {
                let delay = stagger
                    .delay(item_index, items)
                    .min(theme::OVERLAY_ROW_MAX_DELAY);
                item_index += 1;
                item.build(key, index, (delay, side), reserve_icon, state, theme)
            }
            Entry::Separator => el()
                .key(format!("{key}-sep{index}"))
                .h(1.0)
                .mt(theme::MENU_SEPARATOR_GAP)
                .mb(theme::MENU_SEPARATOR_GAP)
                .ml(theme::MENU_ROW_PADDING)
                .mr(theme::MENU_ROW_PADDING)
                .fill(theme.separator)
                .a11y_hidden(),
            Entry::Label(label, levels) => row()
                .key(format!("{key}-label{index}"))
                .h(theme::MENU_ROW_HEIGHT)
                .px(theme::MENU_ROW_PADDING)
                .pl(theme::MENU_ROW_PADDING + levels as f32 * theme::MENU_INDENT)
                .center_y()
                .child(
                    text(label)
                        .font(type_::BODY)
                        .color(theme.text_muted)
                        .a11y_hidden(),
                ),
            Entry::Submenu(nested) => {
                submenu::trigger_row(key, index, &nested, reserve_icon, state, theme)
            }
        });
    }
    let rows_key = if search.is_some() {
        SEARCH_RESULTS
    } else {
        "rows"
    };
    let rows = kit_popover::fit_scroll(col().key(rows_key).items_stretch().children(rows));
    let rows = match search {
        // A searchable list can be long, so it scrolls past a few rows.
        Some(field) => col()
            .items_stretch()
            .shrink()
            .min_h(0.0)
            .gap(theme::MENU_INSET)
            .child(field)
            .child(rows.max_h(theme::MENU_SEARCH_ROWS * theme::MENU_ROW_HEIGHT)),
        None => rows,
    };
    let (fill, content) = match header {
        None => (theme.overlay_panel, rows),
        Some((band, lead)) => (
            theme.overlay_header,
            col().items_stretch().shrink().min_h(0.0).child(band).child(
                col()
                    .key("body")
                    .items_stretch()
                    .shrink()
                    .min_h(0.0)
                    .padding(theme::MENU_INSET)
                    .radius(theme::MENU_ITEM_RADIUS)
                    .continuous_corners()
                    .fill(theme.overlay_panel)
                    .child(lead)
                    .child(rows),
            ),
        ),
    };
    surface(
        key,
        "menu",
        min_width,
        reveal(reduced, origin),
        fill,
        theme,
        content,
    )
}

/// Escape closes the topmost open menu, popover or dropdown. A menu that opened on a press rarely
/// holds keyboard focus, so the shortcut hook asks here before the page sees the key.
pub(crate) fn escape(state: &mut AppState) -> bool {
    if state.context_menu().is_some() {
        state.dismiss_context_menu();
    } else if state.page_menu.open() {
        state.dismiss_page_menu();
    } else if state.navigation_menu.is_some() {
        state.dismiss_navigation_menu();
    } else if state.reload_menu.is_some() {
        state.reload_menu = None;
    } else if state.zoom_menu.is_some() {
        state.zoom_menu = None;
    } else if state.pane_menu.is_some() {
        state.pane_menu = None;
    } else if state.translate_menu.is_some() {
        state.translate_menu = None;
    } else if cfg!(all(windows, not(feature = "ladybird-bridge"))) && state.spaces_ui.menu_open {
        state.spaces_ui.menu_open = false;
    } else if state.bookmarks.row_menu.is_some() {
        state.bookmarks.row_menu = None;
    } else if state.bookmarks.sidebar_menu || !state.bookmarks.open_folders.is_empty() {
        state.bookmarks.sidebar_menu = false;
        state.bookmarks.open_folders.clear();
    } else if state
        .bookmarks
        .editor
        .as_ref()
        .is_some_and(|editor| editor.folder_menu_open)
    {
        if let Some(editor) = &mut state.bookmarks.editor {
            editor.folder_menu_open = false;
        }
    } else if state.bookmarks.editor.is_some() {
        state.close_bookmark_editor();
    } else if state.profile_editor {
        state.close_profile_editor();
    } else if state.profile_actions_menu.is_some() {
        state.profile_actions_menu = None;
    } else if state.downloads_open {
        state.downloads_open = false;
    } else if state.open_dropdown.take().is_none() {
        return crate::ui::form_picker::cancel(state);
    }
    true
}
