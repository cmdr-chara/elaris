// SPDX-License-Identifier: GPL-3.0-only

//! The toolbar above the sidebar and page: the sidebar toggle, navigation buttons, and platform
//! window controls. On Linux the window controls appear when the pointer reaches the top edge.

use crate::ui::components::menu::{MenuItem, context_menu};
#[cfg(elaris_ui = "linux")]
use elaris_ui::Transition;
#[cfg(elaris_ui = "linux")]
use elaris_ui::tok::motion;
use elaris_ui::{Cx, El, Icon, el, row, spacer, text};

use crate::app::AppState;
use crate::browser::Browser;
use crate::engine::ViewCommand;
use crate::shortcuts::Shortcut;
use crate::tab::TabId;
use crate::ui::components::controls::{CommandHint, icon_button};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};
use crate::ui::toolbar::{self, Bar};
use elaris_core::settings::{AddressBarPosition, ToolbarArea, ToolbarItem};

mod reload;
mod zoom;

pub(crate) use zoom::{ZoomAnchor, settle_zoom_chip};
pub(in crate::ui) use zoom::{zoom_hud, zoom_indicator};

/// What a navigation button does to the active tab.
type Navigate = fn(&mut Browser, TabId);

/// `overlays` and `reduced` serve the address bar, when the toolbar holds it.
pub(crate) fn view(
    state: &AppState,
    theme: &Theme,
    cx: &mut Cx<AppState>,
    overlays: &mut Vec<El>,
    reduced: bool,
) -> El {
    #[cfg(elaris_ui = "linux")]
    {
        // The toggle and navigation stay available when the system frame disables hover reveal.
        // Revealing the row only adds Elaris's window controls.
        let visible = header_revealed(state);
        let header = header_content(state, theme, cx, visible, overlays, reduced);
        if visible && !crate::ui::viewport::floating_toolbar(state) {
            header.on_hover_change(|state: &mut AppState, inside, tx| {
                if state.titlebar.set_toolbar_hovered(inside) {
                    titlebar_visibility_changed(tx);
                }
            })
        } else {
            header
        }
    }
    #[cfg(not(elaris_ui = "linux"))]
    {
        header_content(state, theme, cx, false, overlays, reduced)
    }
}

/// Whether the window draws the toolbar row: not while the hidden sidebar took it along, unless
/// the Linux top edge reveals it.
pub(crate) fn shown(state: &AppState) -> bool {
    #[cfg(elaris_ui = "linux")]
    {
        !state.toolbar_hidden() || header_revealed(state)
    }
    #[cfg(not(elaris_ui = "linux"))]
    {
        !state.toolbar_hidden()
    }
}

/// The toolbar row's height above the page.
pub(in crate::ui) fn height(state: &AppState) -> f32 {
    if state.collapsed_bar() {
        theme::HORIZONTAL_STRIP_HEIGHT
    } else {
        theme::HEADER_HEIGHT
    }
}

/// The toolbar's buttons atop the floating sidebar, while the hidden sidebar took the toolbar along.
/// `layer` holds the bookmarks menu.
pub(in crate::ui) fn peek_row(
    state: &AppState,
    theme: &Theme,
    titlebar_inset: f32,
    layer: &mut Vec<El>,
) -> El {
    let mut lead = row()
        .w_full()
        .h_full()
        .gap(theme::NAV_GAP)
        .center_y()
        .pr(theme::SIDEBAR_PADDING);
    #[cfg(not(elaris_ui = "linux"))]
    {
        if state.sidebar_on_right() {
            lead = lead.pl(theme::SIDEBAR_PADDING + theme::ICON_BUTTON_INSET);
        } else {
            lead = lead.child(window_controls(titlebar_inset, theme));
        }
    }
    #[cfg(elaris_ui = "linux")]
    {
        let _ = titlebar_inset;
        lead = lead.pl(theme::SIDEBAR_PADDING + theme::ICON_BUTTON_INSET);
    }
    // The bottom row floats in as well, so the toggle may sit there.
    if !state.settings.toolbar.contains(ToolbarItem::SidebarToggle) {
        lead = with_toggle(lead, state, theme);
    }
    lead = lead.children(start_area(state, theme, layer, None).map(measured));
    row()
        .key("sidebar-peek-header")
        .w_full()
        .h(theme::HEADER_HEIGHT)
        .center_y()
        .window_drag()
        .child(lead)
}

/// Whether the sidebar is hidden and the toolbar's start area has no toggle to show it again.
pub(in crate::ui) fn lacks_toggle(state: &AppState) -> bool {
    state.sidebar.collapsed
        && !state
            .settings
            .toolbar
            .area(ToolbarArea::Start)
            .contains(&ToolbarItem::SidebarToggle)
}

/// Leads a hidden sidebar's row with the toggle its toolbar lacks.
pub(in crate::ui) fn with_toggle(lead: El, state: &AppState, theme: &Theme) -> El {
    lead.child(toggle_button(state, theme))
        .child(el().w(theme::HEADER_GROUP_GAP - theme::NAV_GAP))
}

/// Whether the toolbar row spans the window rather than sitting over the sidebar. On macOS a
/// right-hand sidebar leaves the window controls over the page, so the row spans the window as it
/// does with the sidebar hidden. On Linux the row sits over the sidebar on either side, unless it
/// holds the address bar.
fn spans_window(state: &AppState) -> bool {
    state.sidebar.collapsed
        || (state.sidebar_on_right() && (!cfg!(elaris_ui = "linux") || state.toolbar_address_bar()))
}

/// Whether the start area shares the sidebar's width, docked or floating.
pub(in crate::ui) fn start_in_sidebar(state: &AppState) -> bool {
    !spans_window(state) || state.toolbar_hidden()
}

/// Whether the sidebar's content takes the toolbar row's place: on Linux, once customizing leaves
/// no button in it. On macOS the row still holds the native window controls. It holds while the
/// sidebar slides shut, so its content keeps its place.
pub(super) fn yields_to_sidebar(state: &AppState) -> bool {
    cfg!(elaris_ui = "linux")
        && state.toolbar_customize.is_none()
        && !state.browser.private
        && state.settings.address_bar != AddressBarPosition::Toolbar
        && !toolbar::has_buttons(state, ToolbarArea::Start)
}

/// Whether the floating sidebar's own toolbar row has nothing to show.
pub(super) fn peek_row_empty(state: &AppState) -> bool {
    yields_to_sidebar(state) && state.settings.toolbar.contains(ToolbarItem::SidebarToggle)
}

pub(in crate::ui) fn toggle_button(state: &AppState, theme: &Theme) -> El {
    let label = if state.sidebar.collapsed {
        "Show sidebar"
    } else {
        "Hide sidebar"
    };
    icon_button(
        "toggle-sidebar",
        label,
        &icons::SIDEBAR,
        theme::ICON_BUTTON,
        theme,
    )
    .command_hint(Shortcut::ToggleSidebar)
    .on_press_tx(super::toggle)
}

/// Whether the Linux row shows its window controls and holds the page below it: always with the
/// sidebar closed, otherwise while the pointer is at the top edge or in the row. With a system
/// frame, only while the row sits over the page: the sidebar closed, or the row holding the
/// address bar. An open sidebar on either side holds the row itself.
#[cfg(elaris_ui = "linux")]
pub(crate) fn header_revealed(state: &AppState) -> bool {
    header_revealed_with_decorations(state, crate::app::LinuxDecorations::current())
}

#[cfg(elaris_ui = "linux")]
fn header_revealed_with_decorations(
    state: &AppState,
    decorations: crate::app::LinuxDecorations,
) -> bool {
    let collapsed = state.sidebar.collapsed && !state.toolbar_hidden();
    if decorations == crate::app::LinuxDecorations::System {
        return collapsed || state.toolbar_address_bar();
    }
    collapsed
        || state.toolbar_address_bar()
        || state.titlebar.is_visible()
        || matches!(
            state.zoom_menu,
            Some((_, crate::ui::ZoomAnchor::AddressBar))
        )
}

#[cfg(all(test, elaris_ui = "linux"))]
mod tests {
    use super::header_revealed_with_decorations;
    use crate::app::{AppState, LinuxDecorations};
    use elaris_core::settings::{AddressBarPosition, SidebarSide};

    #[test]
    fn system_frame_reserves_toolbar_row_only_for_collapsed_sidebar() {
        let mut state = AppState::new(None);
        state.settings.address_bar = AddressBarPosition::Sidebar;
        state.settings.sidebar_side = SidebarSide::Left;
        // With the toolbar kept, hiding the sidebar leaves its row.
        state.settings.collapsed_toolbar = true;
        assert!(!header_revealed_with_decorations(
            &state,
            LinuxDecorations::System
        ));

        state.sidebar.collapsed = true;
        assert!(header_revealed_with_decorations(
            &state,
            LinuxDecorations::System
        ));

        state.sidebar.collapsed = false;
        state.settings.sidebar_side = SidebarSide::Right;
        assert!(!header_revealed_with_decorations(
            &state,
            LinuxDecorations::System
        ));
    }
}

fn compact_height(state: &AppState) -> f32 {
    state.page_inset() + theme::COMPACT_TOOLBAR_HEIGHT
}

#[cfg(elaris_ui = "linux")]
pub(super) fn reveal_height(state: &AppState) -> f32 {
    if crate::ui::viewport::floating_toolbar(state) {
        compact_height(state)
    } else {
        theme::TITLEBAR_HOT_ZONE
    }
}

/// Hides the header revealed from the top edge once the pointer leaves the window.
#[cfg(elaris_ui = "linux")]
pub(super) fn observe_top_leave(window: El) -> El {
    window.on_hover_change(|state: &mut AppState, inside, tx| {
        if inside {
            tx.live_only();
        } else {
            update_top_hover(state, false, tx);
        }
    })
}

#[cfg(elaris_ui = "linux")]
pub(super) fn update_top_hover(state: &mut AppState, hovered: bool, tx: &mut elaris_ui::Tx) {
    if state.titlebar.set_top_hovered(hovered) {
        titlebar_visibility_changed(tx);
    } else {
        tx.live_only();
    }
}

#[cfg(elaris_ui = "linux")]
fn titlebar_visibility_changed(tx: &mut elaris_ui::Tx) {
    tx.animated();
    tx.motion(theme::TITLEBAR_REVEAL);
}

pub(in crate::ui) fn private_label(state: &AppState, theme: &Theme) -> Option<El> {
    state.browser.private.then(|| {
        text("Private")
            .key("private-window")
            .font(elaris_ui::tok::type_::LABEL)
            .color(theme.window_accent_ink())
            .label("Private window")
            .single_line()
    })
}

/// `revealed` spans the row across the window and adds the Linux window controls. With the
/// address bar in the toolbar, the row always spans the window and the bar fills it past the
/// navigation buttons.
fn header_content(
    state: &AppState,
    theme: &Theme,
    cx: &mut Cx<AppState>,
    revealed: bool,
    overlays: &mut Vec<El>,
    reduced: bool,
) -> El {
    if state.collapsed_bar() {
        return crate::ui::horizontal_tabs::collapsed_bar(state, cx, theme, overlays, reduced);
    }
    let collapsed = state.sidebar.collapsed;
    // The toggle and navigation keep their place whether or not the Linux window controls show:
    // with the sidebar open they span its width, and the controls take the rest of the row.
    let mut lead = row()
        .key("header-lead")
        .h_full()
        .gap(theme::NAV_GAP)
        .center_y();
    #[cfg(not(elaris_ui = "linux"))]
    {
        lead = lead.child(window_controls(cx.titlebar_inset(), theme));
    }
    #[cfg(elaris_ui = "linux")]
    {
        lead = lead.pl(theme::SIDEBAR_PADDING + theme::ICON_BUTTON_INSET);
    }
    // A hidden sidebar always leaves its toggle here, wherever the toolbar keeps it.
    if lacks_toggle(state) {
        lead = with_toggle(lead, state, theme);
    }
    lead = lead.children(private_label(state, theme));
    let right = state.sidebar_on_right();
    let spans_window = spans_window(state);
    if !spans_window {
        lead = lead
            .w(state.sidebar.width)
            .pr(super::trailing_padding(state) + theme::ICON_BUTTON_INSET);
    }
    let start = start_area(state, theme, overlays, Some(cx));
    lead = lead.children(if spans_window {
        start
    } else {
        start.map(measured)
    });

    let mut header = row()
        .key("header")
        .role("toolbar")
        .label("Browser controls")
        .h(theme::HEADER_HEIGHT)
        .gap(theme::NAV_GAP)
        .center_y()
        .absolute(0.0, 0.0);
    let yields = !collapsed && yields_to_sidebar(state);
    let draggable = |area: El| {
        area.window_drag()
            .on_secondary_press(|state: &mut AppState, press, _| {
                state.open_context_menu(None, press);
            })
    };
    if state.compact_toolbar() {
        let inset = state.page_inset();
        let trailing = if right && !collapsed {
            state.sidebar.width
        } else {
            inset
        };
        let floating = crate::ui::viewport::floating_toolbar(state);
        let field = crate::ui::omnibox::address_bar(state, cx, theme, reduced, overlays)
            .max_w(crate::ui::viewport::field_width(state));
        // Expand around the address so it stays under the pointer.
        let bar = row()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .px(theme::ROW_PADDING)
            .pt(inset)
            .center()
            .child(field);
        // Only the page column gets the taller drag region. The first sidebar tab
        // begins immediately below the standard window controls.
        header = header
            .w_full()
            .h(compact_height(state))
            .gap(0.0)
            .pr(trailing)
            .child(if yields && !spans_window {
                // The sidebar's content is under this end of the row and takes its presses.
                el().w(state.sidebar.width)
            } else {
                draggable(lead.h(theme::HEADER_HEIGHT).self_start())
            })
            // Floating, the row lies over the page, which keeps every press the field leaves.
            .child(if floating { bar } else { draggable(bar) });
        #[cfg(elaris_ui = "linux")]
        {
            let controls = fading_window_controls(state, theme, cx);
            if !controls.is_empty() {
                // Keep the field still when the titlebar reveals its window controls.
                let width = controls.len() as f32 * theme::ICON_BUTTON;
                let slot = row()
                    .key("compact-window-controls")
                    .w(width)
                    .min_w(width)
                    .gap(0.0)
                    .center_y();
                header = header.child(if revealed && state.titlebar.is_visible() {
                    slot.children(controls)
                } else {
                    slot
                });
            }
        }
        return header;
    }
    #[cfg(elaris_ui = "linux")]
    if yields {
        // Only the window controls are left, over the page and clear of the sidebar's content.
        let (left, end) = if right {
            (0.0, state.sidebar.width)
        } else {
            (state.sidebar.width, 0.0)
        };
        header = header.pin(Some(left), Some(0.0), Some(end), None);
        if !revealed {
            return header;
        }
        let controls = fading_window_controls(state, theme, cx);
        header = draggable(header);
        return if right {
            header.children(controls).child(spacer())
        } else {
            header
                .pr(theme::SIDEBAR_PADDING)
                .child(spacer())
                .children(controls)
        };
    }
    header = draggable(header);
    if right && !spans_window {
        // Revealed, the row spans the window with the controls at its far end from the sidebar,
        // so the buttons over the sidebar stay put.
        if revealed {
            #[cfg(elaris_ui = "linux")]
            {
                header = header
                    .w_full()
                    .children(fading_window_controls(state, theme, cx));
            }
            return header.child(spacer()).child(lead);
        }
        return header
            .pin(None, Some(0.0), Some(0.0), None)
            .w(state.sidebar.width)
            .child(lead);
    }
    header = header.child(lead);
    if state.toolbar_address_bar() {
        header = header.w_full().pr(theme::SIDEBAR_PADDING).child(
            crate::ui::omnibox::address_bar(state, cx, theme, reduced, overlays)
                .min_w(theme::TOOLBAR_ADDRESS_MIN),
        );
    } else if spans_window || revealed {
        header = header.w_full().pr(theme::SIDEBAR_PADDING).child(spacer());
    }
    #[cfg(elaris_ui = "linux")]
    if revealed {
        header = header.children(fading_window_controls(state, theme, cx));
    }
    header
}

#[cfg(elaris_ui = "linux")]
fn fading_window_controls(state: &AppState, theme: &Theme, cx: &mut Cx<AppState>) -> Vec<El> {
    let fade = if cx.system_reduced_motion() || cx.is_reduced_motion() {
        Transition::none()
    } else {
        Transition::opacity().springs(motion::pair::SNAP)
    };
    linux_window_controls(state, theme)
        .into_iter()
        .map(|control| control.transition(fade))
        .collect()
}

/// Back, forward or reload. Other items draw nothing here.
pub(in crate::ui) fn navigation_button(state: &AppState, theme: &Theme, item: ToolbarItem) -> El {
    match item {
        ToolbarItem::Back => history_button(state, theme, -1),
        ToolbarItem::Forward => history_button(state, theme, 1),
        _ => reload::button(state, theme),
    }
}

fn start_area(
    state: &AppState,
    theme: &Theme,
    layer: &mut Vec<El>,
    cx: Option<&mut Cx<AppState>>,
) -> Option<El> {
    toolbar::area_with_glass(state, theme, ToolbarArea::Start, Bar::Vertical, layer, cx)
}

/// The start area while it sits over the sidebar, sharing its width.
fn measured(start: El) -> El {
    toolbar::measure(start, ToolbarArea::Start)
}

/// Back for a negative `direction`, forward otherwise. Right-click lists that way's history.
fn history_button(state: &AppState, theme: &Theme, direction: i32) -> El {
    let tab = state.browser.active_tab();
    let (label, glyph, enabled, navigate, help): (_, _, _, Navigate, _) = if direction < 0 {
        (
            "Back",
            &icons::BACK,
            tab.is_some_and(|t| state.browser.can_go_back(t)),
            Browser::go_back,
            "Back (right-click for history)",
        )
    } else {
        (
            "Forward",
            &icons::FORWARD,
            tab.is_some_and(|t| t.can_go_forward),
            Browser::go_forward,
            "Forward (right-click for history)",
        )
    };
    let button = nav_button(label, glyph, enabled, navigate, theme);
    if !enabled {
        return button;
    }
    button
        .command_hint(if direction < 0 {
            Shortcut::Back
        } else {
            Shortcut::Forward
        })
        .help(help)
        .on_secondary_press(move |state: &mut AppState, point, _| {
            let Some(id) = state.browser.active_tab().map(crate::tab::Tab::id) else {
                return;
            };
            state.dismiss_context_menu();
            state.zoom_menu = None;
            state.dismiss_page_menu();
            state.dismiss_navigation_menu();
            let request = state.browser.tab_mut(id).unwrap().clear_navigation_items();
            state.navigation_menu = Some((id, point));
            state
                .browser
                .send(id, ViewCommand::NavigationItems { direction, request });
        })
}

pub(in crate::ui) fn history_menu(state: &AppState, theme: &Theme, layer: &mut Vec<El>) {
    let Some((id, point)) = state.navigation_menu else {
        return;
    };
    let Some(tab) = state.browser.active_tab().filter(|tab| tab.id() == id) else {
        return;
    };
    let window_height = crate::ui::window::size(state)[1];
    let mut menu = context_menu("navigation-history-menu", el(), Some(point), window_height)
        .on_close(|state: &mut AppState| state.dismiss_navigation_menu());
    if tab.navigation_items.is_empty() {
        menu = menu.group_label("No history entries");
    }
    for entry in &tab.navigation_items {
        let step = entry.step;
        menu = menu.item(
            MenuItem::new(&entry.url).on_select(move |state: &mut AppState| {
                state.dismiss_navigation_menu();
                if state.browser.active_tab().is_some_and(|tab| tab.id() == id) {
                    state.browser.traverse_to_step(id, step);
                }
            }),
        );
    }
    menu.build(state, theme, layer);
}

pub(in crate::ui) fn reload_menu(state: &AppState, theme: &Theme, layer: &mut Vec<El>) {
    reload::menu(state, theme, layer);
}

pub(super) fn compact_controls_width(state: &AppState) -> f32 {
    #[cfg(elaris_ui = "linux")]
    {
        if crate::app::LinuxDecorations::current() == crate::app::LinuxDecorations::System {
            0.0
        } else {
            (2 + usize::from(state.titlebar.can_minimize())) as f32 * theme::ICON_BUTTON
        }
    }
    #[cfg(not(elaris_ui = "linux"))]
    {
        let _ = state;
        0.0
    }
}

#[cfg(elaris_ui = "linux")]
pub(in crate::ui) fn linux_window_controls(state: &AppState, theme: &Theme) -> Vec<El> {
    let mut controls = Vec::new();
    // The compositor owns the frame, or the window manager tiles it and wants no controls.
    if crate::app::LinuxDecorations::current() == crate::app::LinuxDecorations::System {
        return controls;
    }
    if state.titlebar.can_minimize() {
        controls.push(
            icon_button(
                "minimize-window",
                "Minimize window",
                &icons::MINIMIZE,
                theme::ICON_BUTTON,
                theme,
            )
            .on_press_tx_any(elaris_ui::Tx::minimize),
        );
    }
    controls.push(
        icon_button(
            "maximize-window",
            "Maximize or restore window",
            &icons::MAXIMIZE,
            theme::ICON_BUTTON,
            theme,
        )
        .on_press_tx_any(elaris_ui::Tx::toggle_maximized),
    );
    controls.push(
        icon_button(
            "close-window",
            "Close window",
            &icons::CLOSE,
            theme::ICON_BUTTON,
            theme,
        )
        .on_press_tx(AppState::request_window_close),
    );
    controls
}

/// Plain circles under the native window controls, which stay transparent until the pointer
/// reaches them (`platform::macos::titlebar`). `inset` is where the zoom button ends; with no controls
/// over the content, as in full screen, it is zero and nothing is drawn.
#[cfg(not(elaris_ui = "linux"))]
pub(in crate::ui) fn window_controls(inset: f32, theme: &Theme) -> El {
    let lights = theme::TrafficLights::current();
    let (size, gap, width) = (lights.size, lights.gap(), lights.width());
    let mut marks = row()
        .key("window-controls")
        .gap(gap)
        .pl((inset - width).max(0.0))
        .a11y_hidden();
    if inset > 0.0 {
        for _ in 0..3 {
            marks = marks.child(
                el().size(size, size)
                    .radius(size / 2.0)
                    .fill(theme.window_control),
            );
        }
    }
    marks
}

fn nav_button(
    label: &str,
    glyph: &'static Icon,
    enabled: bool,
    navigate: Navigate,
    theme: &Theme,
) -> El {
    let key = label.to_ascii_lowercase();
    if enabled {
        icon_button(&key, label, glyph, theme::ICON_BUTTON, theme)
            .on_press(move |state: &mut AppState| state.with_active_tab(navigate))
    } else {
        crate::ui::components::controls::icon_button_style(
            &key,
            label,
            glyph,
            theme::ICON_BUTTON,
            theme,
        )
        .role("button")
        .disabled(true)
        .opacity(theme.disabled_opacity)
    }
}

impl AppState {
    pub(crate) fn dismiss_navigation_menu(&mut self) {
        if let Some((id, _)) = self.navigation_menu.take()
            && let Some(tab) = self.browser.tab_mut(id)
        {
            tab.clear_navigation_items();
        }
    }
}
