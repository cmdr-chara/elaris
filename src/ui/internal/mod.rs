// SPDX-License-Identifier: GPL-3.0-only

//! Native Rune pages for routes owned by Elaris.
//!
//! To add a page: declare its route in `crates/elaris-session/src/internal.rs` (slug, title,
//! whether the address bar shows it, its sections and whether it takes a `?q=` filter), add its
//! renderer here, give it an icon in [`page_icon`] and register it in [`page`]. Framed pages return
//! a [`PageLayout`]; the New Tab page renders its pane directly. A page can also list
//! [`PageAction`]s, which its context menu offers.

mod menu;

mod about;
mod bookmarks;
mod clear_data;
mod downloads;
mod extensions;
mod history;
pub(in crate::ui) mod layout;
mod new_tab;
mod privacy_notice;
mod settings;
mod task_manager;
use crate::ui::components::widgets;

use elaris_ui::El;
use elaris_ui_kit::Kit;

use crate::app::AppState;
use crate::ui::{
    icons,
    theme::{self, Theme},
};
use elaris_session::internal::{InternalPage, InternalRoute};

use self::layout::PageLayout;

/// Everything a page renderer reads, built once per frame by [`view`].
pub(crate) struct PageContext<'a> {
    pub(crate) state: &'a AppState,
    pub(crate) theme: &'a Theme,
    /// Rune Kit palette seeded from the page's grouped surface.
    pub(crate) kit: Kit,
    /// Dialogs and popovers that render above the page.
    pub(crate) overlays: &'a mut Vec<El>,
    pub(crate) reduced_motion: bool,
    /// The pane is narrow, so rows stack their controls under their copy.
    pub(crate) compact: bool,
    /// The pane is wide enough for category navigation beside the content.
    pub(crate) side_nav: bool,
}

/// A command a page offers in its context menu.
pub(super) struct PageAction {
    pub(crate) label: &'static str,
    /// Whether it can run now; disabled items stay visible so the menu keeps its shape.
    pub(crate) enabled: fn(&AppState) -> bool,
    pub(crate) run: fn(&mut AppState, &mut elaris_ui::Tx),
}

enum Frame {
    Custom(fn(&mut PageContext) -> El),
    Standard(fn(&mut PageContext) -> PageLayout),
}

/// How Elaris renders one internal page.
struct Page {
    view: Frame,
    actions: &'static [PageAction],
}

fn page(page: InternalPage) -> Page {
    match page {
        InternalPage::NewTab => Page {
            view: Frame::Custom(new_tab::view),
            actions: &[],
        },
        InternalPage::Settings => Page {
            view: Frame::Custom(settings::view),
            actions: settings::ACTIONS,
        },
        InternalPage::History => Page {
            view: Frame::Standard(history::view),
            actions: history::ACTIONS,
        },
        InternalPage::Bookmarks => Page {
            view: Frame::Standard(bookmarks::view),
            actions: bookmarks::ACTIONS,
        },
        InternalPage::Downloads => Page {
            view: Frame::Standard(downloads::view),
            actions: &[],
        },
        InternalPage::TaskManager => Page {
            view: Frame::Standard(task_manager::view),
            actions: task_manager::ACTIONS,
        },
        InternalPage::Extensions => Page {
            view: Frame::Standard(extensions::view),
            actions: &[],
        },
        InternalPage::About => Page {
            view: Frame::Standard(about::view),
            actions: &[],
        },
        InternalPage::Privacy => Page {
            view: Frame::Standard(privacy_notice::view),
            actions: &[],
        },
    }
}

/// The glyph for a tab showing `route`; any other tab gets the generic page glyph. The one table
/// the sidebar, tab switcher and previews all read.
pub(crate) fn page_icon(route: Option<&InternalRoute>) -> &'static elaris_ui::Icon {
    match route.and_then(InternalRoute::page) {
        Some(InternalPage::Settings) => &icons::SYSTEM,
        Some(InternalPage::History) => &icons::HISTORY,
        Some(InternalPage::Bookmarks) => &icons::STAR,
        Some(InternalPage::Downloads) => &icons::DOWNLOAD,
        Some(InternalPage::TaskManager) => &icons::ACTIVITY,
        Some(InternalPage::Extensions) => &icons::EXTENSION,
        Some(InternalPage::About) => &icons::INFO,
        Some(InternalPage::Privacy) => &icons::LOCK,
        Some(InternalPage::NewTab) | None => &icons::PAGE,
    }
}

pub(crate) use self::menu::context_menu;
pub(crate) use self::settings::ABOUT_CATEGORY as SETTINGS_ABOUT;
#[cfg(test)]
pub(crate) use self::settings::settings_categories;
pub(crate) use self::settings::{category_for as settings_category, route_for as settings_route};

pub(crate) fn view(
    state: &AppState,
    route: &InternalRoute,
    theme: &Theme,
    overlays: &mut Vec<El>,
    reduced_motion: bool,
    pane_width: f32,
) -> El {
    let mut cx = PageContext {
        state,
        theme,
        kit: theme.kit(theme.settings_surface),
        overlays,
        reduced_motion,
        compact: pane_width > 0.0 && pane_width < theme::PAGE_COMPACT_BREAKPOINT,
        side_nav: pane_width <= 0.0 || pane_width >= theme::PAGE_NAV_BREAKPOINT,
    };
    let content = match route.page() {
        Some(page_id) => match page(page_id).view {
            Frame::Custom(render) => render(&mut cx),
            Frame::Standard(render) => render(&mut cx).view(route.title(), theme, cx.side_nav),
        },
        None => not_found(&route.address(), theme).view(route.title(), theme, cx.side_nav),
    };
    // In very narrow split panes, keep controls reachable without collapsing
    // their labels or allowing adjacent targets to overlap.
    if pane_width > 0.0 && pane_width < theme::PAGE_MIN_WIDTH {
        elaris_ui::row()
            .key("internal-overflow")
            .w_full()
            .h_full()
            .scroll_x()
            .child(content.min_w(theme::PAGE_MIN_WIDTH))
    } else {
        content
    }
}

fn not_found(address: &str, theme: &Theme) -> PageLayout {
    PageLayout::new(
        "internal-not-found-scroll",
        &icons::INFO,
        widgets::message(
            &icons::INFO,
            "Unknown address",
            &format!("Elaris does not have an internal page at {address}."),
            theme,
        ),
    )
}
