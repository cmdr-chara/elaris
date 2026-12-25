// SPDX-License-Identifier: GPL-3.0-only

//! The sidebar: the header beside the window controls, the search launcher and status, the open
//! tabs, and compact controls at its foot.
//!
//! - `header`: the titlebar row, its sidebar toggle and navigation buttons. The window draws it
//!   over the sidebar, so it stays when the sidebar collapses.
//! - `tabs`: the tab list and the new-tab button.
//! - `reveal`: scrolling the tab list to the active tab.
//! - `resize`: dragging the sidebar's edge.

pub(crate) mod drag;
pub(crate) mod folder_panel;
pub(crate) mod header;
pub(crate) mod hover;
mod player;
pub(crate) mod resize;
pub(crate) mod reveal;
pub(crate) mod spaces;
pub(super) mod tabs;

use elaris_ui::SystemMaterial;
use elaris_ui::tok::type_;
use elaris_ui::{Cx, El, MotionSource, Transition, Tx, col, el, icon, row, text};

use super::icons;
use super::permission_prompt;
use super::theme::{self, Theme};
use crate::app::{self, AppState, BookmarkEditorOrigin};
use crate::platform::haptics::{self, Haptic};
use crate::ui::components::controls::{CommandHint, row_button};
use crate::ui::components::frosted::Frosted;
use elaris_core::settings::{AddressBarPosition, ToolbarArea};

/// How the sidebar is laid out: what the window shows of it, not of the browser.
pub(crate) struct SidebarState {
    /// Its width in points, which dragging its edge changes.
    pub(crate) width: f32,
    /// Released past its width's limits, and yet to spring back.
    resize_motion: resize::ResizeMotion,
    /// Hidden, leaving the page the window's width.
    pub(crate) collapsed: bool,
    collapsing: bool,
    tab_navigation: elaris_ui_kit::RovingFocus,
    pub(crate) pending_background_rows: Vec<crate::tab::TabId>,
    scrub: Option<(crate::tab::TabId, f64)>,
    reveal: reveal::Reveal,
    /// Collapsed, but floating over the page while the pointer is on it.
    pub(in crate::ui) peeking: bool,
    /// The floating sidebar is sliding out and still owns its native glass surface.
    peek_closing: bool,
    /// Distinguishes each close so the settled observer can rearm after reopening.
    close_revision: u64,
    /// A hovered panel being pinned into the expanded sidebar.
    pub(in crate::ui) promoting_peek: bool,
    /// The pointer is on the floating sidebar.
    pub(in crate::ui) peek_inside: bool,
    /// The last pointer position was in the strip that opens the sidebar.
    peek_at_edge: bool,
    /// When the floating sidebar leaves, on the window clock, once the pointer has left it.
    pub(in crate::ui) peek_hide_at: Option<f64>,
    /// Where the floating sidebar sits in the window.
    pub(in crate::ui) peek_rect: [f32; 4],
    peek_area_rect: [f32; 4],
    pub(in crate::ui) horizontal_strip_width: Option<f32>,
    /// The width the sidebar keeps from each toolbar row, by [`ToolbarArea`] (`Start`, `End`),
    /// once laid out.
    ///
    /// [`ToolbarArea`]: elaris_core::settings::ToolbarArea
    pub(in crate::ui) toolbar_reserved: [Option<f32>; 2],
    pub(in crate::ui) overflow_menu_open: bool,
    pub(in crate::ui) preferred_tab_widths:
        std::cell::RefCell<std::collections::HashMap<crate::tab::TabId, f32>>,
    pub(in crate::ui) hover: hover::Hover,
    pub(crate) folder_panel: folder_panel::FolderPanel,
    /// The part of a split item under the pointer, by key: a badge grows.
    pub(in crate::ui) split_hover_part: Option<String>,
    /// The pointer is over the sidebar, which reveals the omnibox's buttons.
    pub(in crate::ui) pointer_inside: bool,
    pub(in crate::ui) compact_bar_hovered: bool,
    /// When the copy-link button stops showing its tick, on the window clock.
    pub(in crate::ui) link_copied_until: Option<f64>,
    /// The copy-link button showed its tick since the buttons appeared, so its chain morphs back;
    /// otherwise it arrives with the other buttons.
    pub(in crate::ui) link_tick_shown: bool,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            width: theme::SIDEBAR_WIDTH,
            resize_motion: resize::ResizeMotion::default(),
            collapsed: false,
            collapsing: false,
            tab_navigation: elaris_ui_kit::RovingFocus::both(),
            pending_background_rows: Vec::new(),
            scrub: None,
            reveal: reveal::Reveal::default(),
            peeking: false,
            peek_closing: false,
            close_revision: 0,
            promoting_peek: false,
            peek_inside: false,
            peek_at_edge: false,
            peek_hide_at: None,
            peek_rect: [0.0; 4],
            peek_area_rect: [0.0; 4],
            horizontal_strip_width: None,
            toolbar_reserved: [None; 2],
            overflow_menu_open: false,
            preferred_tab_widths: Default::default(),
            hover: hover::Hover::default(),
            folder_panel: folder_panel::FolderPanel::default(),
            split_hover_part: None,
            pointer_inside: false,
            compact_bar_hovered: false,
            link_copied_until: None,
            link_tick_shown: false,
        }
    }
}

impl SidebarState {
    pub(crate) fn reset_strip(&mut self) {
        self.horizontal_strip_width = None;
        self.overflow_menu_open = false;
        self.reveal = Default::default();
        self.preferred_tab_widths.get_mut().clear();
    }

    /// The sidebar as the user last left it.
    pub(crate) fn remembered(settings: &elaris_core::settings::Settings) -> Self {
        Self {
            width: settings
                .sidebar_width
                .map_or(theme::SIDEBAR_WIDTH, |width| {
                    resize::settled(f32::from(width), theme::SIDEBAR_MIN_WIDTH)
                }),
            collapsed: settings.sidebar_collapsed,
            ..Self::default()
        }
    }
}

/// Shows or hides the sidebar as the user asked, and remembers it.
pub(crate) fn toggle(state: &mut AppState, tx: &mut Tx) {
    if state.horizontal_tabs() || state.is_mini() {
        return;
    }
    flip(state, tx);
    state.remember_sidebar_collapsed();
    // The user's choice outlasts Customize Toolbar.
    if let Some(customizing) = &mut state.toolbar_customize {
        customizing.sidebar_was_hidden = false;
    }
}

/// Shows or hides the sidebar for now, snapping hover promotions and springing other changes.
pub(crate) fn flip(state: &mut AppState, tx: &mut Tx) {
    state.site_permissions_open = false;
    #[cfg(elaris_ui = "macos")]
    if state.cancel_tab_drag() {
        tx.animated();
        tx.motion(theme::TAB_REORDER_MOTION);
    }
    let inline = state.inline_omnibox();
    let was_collapsed = state.sidebar.collapsed;
    let promoting_peek = was_collapsed && state.sidebar.peeking;
    state.sidebar.promoting_peek = promoting_peek;
    state.sidebar.collapsed = !was_collapsed;
    state.sidebar.collapsing = !was_collapsed;
    state.sidebar.close_revision = state.sidebar.close_revision.wrapping_add(1);
    state.sidebar.peeking = false;
    state.sidebar.peek_closing = false;
    state.sidebar.peek_hide_at = None;
    // The address bar moves between the toolbar and the sidebar's overlay, so close it mid-edit.
    if state.inline_omnibox() != inline && state.omnibox.open {
        state.omnibox.close();
        tx.focus(super::viewport::focus_key(&state.browser), false);
    }
    if promoting_peek {
        tx.instant();
    } else {
        tx.animated();
        tx.motion(theme::SIDEBAR_TOGGLE);
    }
}

/// The sidebar below the header's room. Collapsing springs its width to zero; its contents
/// keep their width meanwhile, clipped, so they slide away rather than reflow.
pub(crate) fn view(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    overlays: &mut Vec<El>,
    reduced_motion: bool,
) -> El {
    let collapsed = state.sidebar.collapsed;
    let native_address_glass =
        !collapsed && cfg!(elaris_ui = "macos") && !cx.system_reduced_transparency();
    let docked = !collapsed || state.sidebar.collapsing;
    let surface = docked.then(|| {
        let mut surface = col()
            .key("sidebar-surface")
            .w_full()
            .grow(1.0)
            .clip_soft(0.0)
            .child(body(
                state,
                cx,
                theme,
                overlays,
                reduced_motion,
                native_address_glass,
            ));
        if state.sidebar.promoting_peek {
            surface = surface
                .matched("sidebar-surface")
                .matched_motion(theme::SIDEBAR_TOGGLE);
        }
        surface
    });
    let sidebar = col()
        .key("sidebar")
        .role("navigation")
        .label("Sidebar")
        .w(if collapsed { 0.0 } else { state.sidebar.width })
        .h_full()
        .window_drag()
        .clip_soft(0.0)
        .pt(if header::yields_to_sidebar(state) {
            theme::SIDEBAR_PAGE_PADDING
        } else {
            theme::HEADER_HEIGHT
        })
        .on_hover_change(|state: &mut AppState, inside, tx| {
            if state.sidebar.pointer_inside != inside {
                state.sidebar.pointer_inside = inside;
                if !inside {
                    state.sidebar.link_tick_shown = false;
                }
                tx.animated();
            }
        })
        // While it peeks, the floating panel holds the body.
        .children(surface)
        .children(super::spaces::creator(state, theme, overlays));
    let sidebar = if state.sidebar.collapsing {
        let revision = state.sidebar.close_revision;
        sidebar.on_motion_settled_tx(revision, move |state: &mut AppState, _, tx| {
            if state.sidebar.collapsing && state.sidebar.close_revision == revision {
                state.sidebar.collapsing = false;
                tx.instant();
            }
        })
    } else {
        sidebar
    };
    let sidebar = if collapsed {
        sidebar.a11y_hidden()
    } else {
        sidebar
    };
    sidebar.diagnostic_animation_source(MotionSource::Sidebar)
}

/// A collapsed sidebar's edge of the window, which floats the sidebar over the page while the
/// pointer is on it. It sits flush against the window's edge and the toolbar, or, with the toolbar
/// hidden, spans the window's height and brings the toolbar's buttons along.
pub(crate) fn peek(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    titlebar_inset: f32,
    overlays: &mut Vec<El>,
    reduced_motion: bool,
) -> El {
    let closing = state.sidebar.peek_closing && !state.sidebar.peeking;
    let native_peek_glass = (state.sidebar.peeking || closing)
        && !state.toolbar_address_bar()
        && cfg!(elaris_ui = "macos")
        && !cx.system_reduced_transparency();
    // The peek panel is in front of its native material views, so let its backdrop show through.
    let peek_tint_alpha = if native_peek_glass {
        theme::SIDEBAR_PEEK_TINT_ALPHA
    } else {
        1.0
    };
    let right = state.sidebar_on_right();
    let show_peek_header = state.toolbar_hidden();
    let top = if show_peek_header {
        0.0
    } else {
        theme::HEADER_HEIGHT
    };
    // Pinned to the window's edges, so a window resize carries them along without a view run.
    let along_edge = |el: El| {
        el.pin(
            (!right).then_some(0.0),
            Some(top),
            right.then_some(0.0),
            Some(0.0),
        )
    };
    let radius = state.chrome_radius();
    if !state.sidebar.peeking && !closing {
        let width = theme::SIDEBAR_HOT_ZONE;
        #[cfg(all(target_os = "linux", elaris_ui = "linux"))]
        let width = if crate::app::LinuxDecorations::current()
            == crate::app::LinuxDecorations::Elaris
            && !cx.is_maximized()
            && !cx.is_full_screen()
        {
            width + elaris_ui::ResizeEdges::WIDTH
        } else {
            width
        };
        return along_edge(el().key("sidebar-peek-zone"))
            .w(width)
            .on_hover_change(|state: &mut AppState, inside, tx| {
                if inside && !state.sidebar.peeking {
                    state.sidebar.peeking = true;
                    state.sidebar.collapsing = false;
                    state.sidebar.peek_closing = false;
                    state.sidebar.peek_inside = true;
                    state.sidebar.peek_hide_at = None;
                    tx.animated();
                }
            });
    }
    let inset = state.page_inset();
    let width = state.sidebar.width;
    let area_width = width + 2.0 * inset;
    let slide = if right { area_width } else { -area_width };
    let mut panel = col()
        .key("sidebar-peek")
        .on_layout_tx(|state: &mut AppState, rect, tx| {
            let changed = state.sidebar.peek_rect != rect;
            state.sidebar.peek_rect = rect;
            // An open Customize popover reads this anchor. Relayout it when the floating
            // sidebar's geometry changes instead of leaving the previous anchor on screen.
            if !changed || state.customize.is_none() {
                tx.live_only();
            }
        })
        .w_full()
        .h_full()
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        // Keep the page covered even when glass blur is enabled.
        .fill(theme.window.alpha(peek_tint_alpha))
        .liquid_glass(
            native_peek_glass,
            theme.overlay_glass,
            theme::SIDEBAR_PEEK_BLUR,
        )
        .shadow(
            theme::SIDEBAR_PEEK_SHADOW_Y,
            theme::SIDEBAR_PEEK_SHADOW_BLUR,
            theme.overlay_shadow,
        )
        .matched("sidebar-surface")
        .matched_motion(theme::SIDEBAR_TOGGLE);
    if show_peek_header && !header::peek_row_empty(state) {
        // The native controls move in with the panel, so their placeholders start at its edge.
        let controls = (titlebar_inset - peek_controls_inset(state)).max(0.0);
        panel = panel.child(header::peek_row(state, theme, controls, overlays));
    } else {
        panel = panel.pt(theme::SIDEBAR_PAGE_PADDING);
    }
    if native_peek_glass {
        panel = panel.child(
            el().key("sidebar-peek-glass-tint")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(
                    theme
                        .overlay_panel
                        .alpha(theme::SIDEBAR_PEEK_GLASS_TINT_ALPHA),
                )
                .a11y_hidden(),
        );
        panel = theme.native_glass_panel(cx, true, "sidebar-peek", radius, panel);
    }
    // The padded area around the panel, from the window's edge, holds it while the pointer is on
    // any of it, so the gap that brought it in doesn't count as leaving.
    let mut area = along_edge(col().key("sidebar-peek-area"))
        .w(area_width)
        .padding(inset)
        .pt(if show_peek_header { inset } else { 0.0 })
        .offset(if closing { slide } else { 0.0 }, 0.0)
        .offset_motion(if reduced_motion {
            elaris_ui::Spring::NONE
        } else {
            theme::SIDEBAR_TOGGLE
        })
        .transition(if reduced_motion || closing {
            Transition::none()
        } else {
            Transition::offset(slide, 0.0).springs(theme::SIDEBAR_PEEK_MOTION)
        })
        .on_layout_tx(|state: &mut AppState, rect, tx| {
            state.sidebar.peek_area_rect = rect;
            tx.live_only();
        })
        .on_hover_change(|state: &mut AppState, inside, tx| {
            state.sidebar.peek_inside = inside;
            if !inside {
                state.sidebar.link_tick_shown = false;
            }
            if inside {
                if state.sidebar.peek_closing {
                    state.sidebar.peeking = true;
                    state.sidebar.peek_closing = false;
                    tx.animated();
                }
                state.sidebar.peek_hide_at = None;
            } else if state.sidebar.peeking
                && !(state.sidebar.peek_at_edge && tx.hovered().is_none())
            {
                state.sidebar.peek_hide_at = Some(tx.clock() + theme::SIDEBAR_PEEK_KEEP);
                tx.wake_after(std::time::Duration::from_secs_f64(theme::SIDEBAR_PEEK_KEEP));
            }
        });
    if closing {
        let revision = state.sidebar.close_revision;
        area = area.on_motion_settled_tx(revision, move |state: &mut AppState, _, tx| {
            if state.sidebar.peek_closing && state.sidebar.close_revision == revision {
                state.sidebar.peek_closing = false;
                tx.instant();
            }
        });
    }
    area.child(panel.child(body(state, cx, theme, overlays, reduced_motion, false)))
        .child(resize::handle(state, inset))
}

/// Watches pointer moves across the whole window, without putting a hit target above page
/// controls, for the strip that opens the collapsed sidebar and, on Linux, the one that reveals
/// the header. Moves over the page count too, so a quick exit away from the sidebar's edge never
/// holds it open.
pub(crate) fn observe_edges(window: El, state: &AppState) -> El {
    let side = state.sidebar.collapsed.then(|| state.sidebar_on_right());
    #[cfg(elaris_ui = "linux")]
    let top = state.titlebar.reveals_on_hover();
    #[cfg(not(elaris_ui = "linux"))]
    let top = false;
    if side.is_none() && !top {
        return window;
    }
    #[cfg(elaris_ui = "linux")]
    let reveal = 0.0..header::reveal_height(state);
    let window = window.on_pointer_move_local(move |state: &mut AppState, point, tx| {
        if let Some(right) = side {
            state.sidebar.peek_at_edge =
                at_side_edge([point.window_x, point.window_y], right, [point.w, point.h]);
        }
        #[cfg(elaris_ui = "linux")]
        if top {
            return header::update_top_hover(state, reveal.contains(&point.y), tx);
        }
        tx.live_only();
    });
    #[cfg(elaris_ui = "linux")]
    if top {
        return header::observe_top_leave(window);
    }
    window
}

/// Whether `point` is in the strip along the sidebar's side of the window, nearer that side than
/// the top or bottom, so leaving the window from there crosses the sidebar's own edge.
fn at_side_edge([x, y]: [f32; 2], right: bool, [width, height]: [f32; 2]) -> bool {
    let distance = if right { width - x } else { x };
    distance <= theme::SIDEBAR_HOT_ZONE && distance < y.min(height - y)
}

/// How far the native window controls move in to sit on the floating sidebar's header, which
/// holds them while the toolbar is hidden.
pub(crate) fn peek_controls_inset(state: &AppState) -> f32 {
    if floating(state)
        && state.toolbar_hidden()
        && !state.sidebar_on_right()
        && !state.horizontal_tabs()
    {
        state.page_inset()
    } else {
        0.0
    }
}

/// Whether the sidebar floats over the page.
pub(in crate::ui) fn floating(state: &AppState) -> bool {
    state.sidebar.collapsed && state.sidebar.peeking
}

/// The pointer is on the sidebar, docked or floating, which reveals the address field's buttons.
fn pointer_on_sidebar(state: &AppState) -> bool {
    if state.sidebar.collapsed {
        state.sidebar.peeking && state.sidebar.peek_inside
    } else {
        state.sidebar.pointer_inside
    }
}

/// Whether `point` in the window lands on the floating sidebar, so the page under it takes no drop.
pub(in crate::ui) fn covers(state: &AppState, point: [f32; 2]) -> bool {
    let [x, y, width, height] = state.sidebar.peek_area_rect;
    state.sidebar.peeking
        && point[0] >= x
        && point[0] < x + width
        && point[1] >= y
        && point[1] < y + height
}

/// Something the floating sidebar opened, or a tab dragged from it, keeps it over the page.
fn peek_held(state: &AppState) -> bool {
    state.tab_drag.is_dragging()
        || state.renaming_folder.is_some()
        || state.context_menu().is_some()
        || state.folder_style_picker().is_some()
        || state.customize.is_some()
        || state.sidebar.overflow_menu_open
        || state.downloads_open
        || state.omnibox.open
        || (state.toolbar_hidden() && address_popover_open(state))
        || state.navigation_menu.is_some()
        || state.reload_menu.is_some()
        || state.renaming_tab.is_some()
}

pub(super) fn address_popover_open(state: &AppState) -> bool {
    #[cfg(elaris_ui = "macos")]
    if permission_prompt::popover::needs_anchor(state) {
        return true;
    }
    state.site_permissions_open
        || matches!(
            state.zoom_menu,
            Some((_, crate::ui::ZoomAnchor::AddressBar))
        )
        || state
            .bookmarks
            .editor
            .as_ref()
            .is_some_and(|editor| editor.origin == BookmarkEditorOrigin::Address)
        || state.browser.extension_popup().is_some()
}

/// Hides the floating sidebar a moment after the pointer leaves it, once nothing holds it open.
pub(crate) fn settle_peek(state: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    // A compositor border can take the pointer outside the window at the sidebar edge.
    if state.sidebar.peek_at_edge
        && !state.sidebar.peek_inside
        && (tx.hovered().is_some() || !state.browser.window_focused())
    {
        state.sidebar.peek_at_edge = false;
    }
    if !state.sidebar.peeking
        || state.sidebar.peek_inside
        || state.sidebar.peek_at_edge
        || peek_held(state)
    {
        state.sidebar.peek_hide_at = None;
        return false;
    }
    match state.sidebar.peek_hide_at {
        Some(at) if clock >= at => {
            state.sidebar.peeking = false;
            state.sidebar.peek_closing = true;
            state.sidebar.close_revision = state.sidebar.close_revision.wrapping_add(1).max(1);
            state.sidebar.peek_hide_at = None;
            tx.animated();
            true
        }
        Some(_) => false,
        None => {
            state.sidebar.peek_hide_at = Some(clock + theme::SIDEBAR_PEEK_KEEP);
            tx.wake_after(std::time::Duration::from_secs_f64(theme::SIDEBAR_PEEK_KEEP));
            false
        }
    }
}

/// The sidebar's padding on its left and right: the same on both sides, docked, hovering or
/// closed, and matching the page's inset.
pub(in crate::ui) fn leading_padding(_state: &AppState) -> f32 {
    theme::SIDEBAR_PAGE_PADDING
}

pub(in crate::ui) fn trailing_padding(_state: &AppState) -> f32 {
    theme::SIDEBAR_PAGE_PADDING
}

/// Everything below the header, inset from the sidebar's edges.
fn body(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    overlays: &mut Vec<El>,
    reduced_motion: bool,
    native_address_glass: bool,
) -> El {
    let mut body = col()
        .key("sidebar-body")
        .keys_scroll("tabs-scroll")
        .w(state.sidebar.width)
        .grow(1.0)
        .min_h(0.0)
        .window_drag()
        .pl(leading_padding(state))
        .pr(trailing_padding(state))
        .pb(theme::VIEWPORT_INSET)
        .gap(theme::SIDEBAR_GAP)
        .on_wheel({
            let width = state.sidebar.width;
            move |state: &mut AppState, wheel, tx| state.space_swipe(&wheel, width, tx)
        })
        // A tab dropped anywhere in the sidebar under the list lands in the list.
        .on_layout_tx(|state: &mut AppState, rect, tx| {
            state.tab_drag.set_sidebar_rect(rect);
            tx.live_only();
        });
    body = body.children(spaces::edge(state, theme));
    // The page that makes a space takes the sidebar over: what is under it fades out rather than
    // showing through, which on glass it would.
    let making = state.making_space();
    let fade = |el: El| {
        if !making {
            return el;
        }
        el.opacity(0.0)
            .opacity_motion(spaces::settle(state))
            .inert()
    };
    if !state.toolbar_address_bar() {
        body = body.child(fade(search_launcher(
            state,
            theme,
            reduced_motion,
            native_address_glass,
            (!theme::glass(&state.settings)).then_some(&mut *cx),
            overlays,
        )));
    } else if state.sidebar.collapsing && state.settings.address_bar == AddressBarPosition::Sidebar
    {
        body = body.child(el().h(theme::FIELD_HEIGHT));
    }
    if let Some(status) = state.status() {
        body = body.child(
            text(status)
                .key("status")
                .font(type_::LABEL)
                .color(theme.text_muted)
                .px(theme::FIELD_PADDING)
                .truncate(),
        );
    }
    body.child(fade(tabs::view(state, theme, reduced_motion, overlays)))
        .children(super::downloads::strip(state, theme, reduced_motion))
        .children(super::updates::indicator(
            theme,
            reduced_motion,
            &state.update_outline_trim,
        ))
        .children(super::feedback::trigger(state, theme).map(fade))
        .children(player::view(state, cx, theme).map(fade))
        .child(
            elaris_ui::row()
                .key("sidebar-bottom-controls")
                .w_full()
                .px(theme::ICON_BUTTON_INSET)
                .py(theme::SIDEBAR_FOOT_PADDING)
                .center_y()
                .children(
                    super::toolbar::area_with_glass(
                        state,
                        theme,
                        ToolbarArea::End,
                        super::toolbar::Bar::Vertical,
                        overlays,
                        native_address_glass.then_some(cx),
                    )
                    .map(|row| super::toolbar::measure(row, ToolbarArea::End)),
                ),
        )
}

fn search_launcher(
    state: &AppState,
    theme: &Theme,
    reduced: bool,
    native_address_glass: bool,
    native_glass_cx: Option<&mut Cx<AppState>>,
    overlays: &mut Vec<El>,
) -> El {
    let star = super::bookmarks::star(state, theme, overlays);
    let mut marks = state
        .browser
        .active_tab()
        .map(|tab| permission_prompt::address_indicators(tab, theme))
        .unwrap_or_default();
    marks.extend(super::translate::button(state, theme, overlays));
    marks.extend(header::zoom_indicator(state, theme, overlays));
    search_field(
        state,
        theme,
        reduced,
        native_address_glass,
        native_glass_cx,
        marks,
        star,
    )
}

fn search_field(
    state: &AppState,
    theme: &Theme,
    reduced: bool,
    native_address_glass: bool,
    native_glass_cx: Option<&mut Cx<AppState>>,
    marks: Vec<El>,
    star: Option<El>,
) -> El {
    let address = state
        .browser
        .active_tab()
        .and_then(crate::tab::Tab::display_address);
    let label = address
        .map(crate::omnibox::compact_address)
        .unwrap_or("Search or type a URL".into());
    let launcher = row_button(
        "omnibox-launcher",
        address.is_none().then(|| {
            icon(&icons::SEARCH, theme::ICON)
                .key("search-icon")
                .color(theme.text_muted)
        }),
        &label,
        if address.is_some() {
            theme.text
        } else {
            theme.text_muted
        },
        theme,
    )
    .token_motion(if reduced {
        elaris_ui::Spring::NONE
    } else {
        theme::OMNIBOX_MOTION
    })
    .h(theme::FIELD_HEIGHT)
    .radius(theme::FIELD_RADIUS)
    .continuous_corners()
    .fill(theme.address_field);
    let launcher = launcher
        .hover(theme.hover)
        .label("Search or type a URL")
        .help(address.unwrap_or("Open search and address suggestions"))
        .command_hint(crate::shortcuts::Shortcut::FocusOmnibox)
        .focusable(true)
        .on_press_tx(app::open_from_launcher)
        .children(marks)
        .children(state.browser.active_tab().and_then(|tab| {
            crate::ui::loading_bar::loading_bar(
                "sidebar-address",
                tab,
                theme::FIELD_RADIUS,
                theme,
                reduced,
            )
        }));
    let launcher = launcher.children(address_actions(
        state,
        theme,
        reduced,
        pointer_on_sidebar(state),
        star,
    ));

    if !native_address_glass {
        return launcher;
    }
    match native_glass_cx {
        Some(cx) => {
            theme.native_glass_panel(cx, true, "omnibox-launcher", theme::FIELD_RADIUS, launcher)
        }
        None => launcher.system_material(SystemMaterial::Glass),
    }
}

pub(super) fn address_actions(
    state: &AppState,
    theme: &Theme,
    reduced: bool,
    hovered: bool,
    star: Option<El>,
) -> Option<El> {
    let address = state
        .browser
        .active_tab()
        .and_then(crate::tab::Tab::display_address);
    // Keep the buttons while site controls or the bookmark editor are open, since their popovers
    // are anchored to them.
    let revealed = hovered || address_popover_open(state);
    if state.browser.active_tab().is_none() || !revealed {
        return None;
    }
    let fade = if reduced {
        Transition::none()
    } else {
        Transition::opacity()
    };
    let mut buttons = row()
        .key("omnibox-buttons")
        .center_y()
        .transition(fade)
        .children(star)
        .children(super::toolbar::address_pins(state, theme));
    if let Some(url) = address {
        buttons = buttons.child(copy_link(state, url, theme, reduced));
    }
    Some(buttons.child(site_controls(theme, theme::ICON_BUTTON)))
}

/// Copies the page's address, then morphs its chain into a tick that draws itself on.
pub(super) fn copy_link(state: &AppState, url: &str, theme: &Theme, reduced: bool) -> El {
    let copied = state.sidebar.link_copied_until.is_some();
    // The chain only morphs back from the tick; arriving, it fades in with the other buttons.
    let morph = !reduced && (copied || state.sidebar.link_tick_shown);
    let size = theme::ICON_BUTTON;
    let inset = (size - theme::ICON) / 2.0;
    let glyph = crate::ui::components::controls::confirm_glyph(
        "copy-link",
        &icons::LINK,
        theme::ICON,
        copied,
        theme,
        !morph,
    );
    let url = url.to_owned();
    crate::ui::components::hover_highlight::attach(
        elaris_ui::el()
            .key("copy-link")
            .size(size, size)
            .radius(theme::ICON_BUTTON_RADIUS)
            .hover(theme.hover)
            .press(theme.press)
            .press_scale(theme::PRESS_SCALE)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .role("button")
            .focusable(true)
            .label("Copy link")
            .help(if copied { "Copied" } else { "Copy link" })
            .on_press_tx(move |state: &mut AppState, tx| {
                state.toasts.copy_url(tx, &url);
                haptics::play(Haptic::Tap);
                state.sidebar.link_copied_until = Some(tx.clock() + theme::COPY_LINK_CONFIRM);
                state.sidebar.link_tick_shown = true;
                tx.wake_after(std::time::Duration::from_secs_f64(theme::COPY_LINK_CONFIRM));
                tx.animated();
            })
            .child(glyph.size(theme::ICON, theme::ICON).absolute(inset, inset)),
    )
}

/// Returns the copy-link button to its chain once its tick has shown long enough.
pub(crate) fn settle_copy_link(state: &mut AppState, clock: f64) -> bool {
    match state.sidebar.link_copied_until {
        Some(until) if clock >= until => {
            state.sidebar.link_copied_until = None;
            true
        }
        _ => false,
    }
}

pub(super) fn site_controls(theme: &Theme, size: f32) -> El {
    let button = crate::ui::components::controls::icon_button(
        "site-controls",
        "Site permissions and page information",
        &icons::SITE_CONTROLS,
        size,
        theme,
    )
    .on_press_tx(move |state: &mut AppState, tx| {
        if state.toolbar_address_bar() && state.omnibox.open {
            state.omnibox.close();
            tx.focus(super::viewport::focus_key(&state.browser), false);
        }
        let open = !state.site_permissions_open;
        state.site_permissions_open = open;
        if open {
            state.refresh_private_site_permissions();
            #[cfg(elaris_ui = "macos")]
            crate::platform::macos::site_controls::claim(state.window_id);
        }
        state.site_controls_page = crate::site_controls::SiteControlsPage::Main;
    });
    #[cfg(elaris_ui = "macos")]
    let button = button.on_screen_layout(|state: &mut AppState, rect| {
        if state.site_controls_anchor != Some(rect) {
            state.site_controls_anchor = Some(rect);
            crate::engine::wake_all_windows();
        }
    });
    button
}
