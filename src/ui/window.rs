// SPDX-License-Identifier: GPL-3.0-only

//! Assemble one browser frame. Keep the base layout, transient overlay stack and
//! native glass decision separate: the order here also determines keyboard focus.

use crate::app::AppState;
use elaris_core::appearance::GlassStyle;
use elaris_ui::{Cx, El, MotionSource, SystemMaterial, col, row};

#[cfg(debug_assertions)]
use super::gallery;
#[cfg(not(elaris_ui = "macos"))]
use super::site_permissions;
use super::{
    WINDOW_MIN_SIZE, components, customize, downloads, feedback, find, folder_close, folder_style,
    form_picker, mini, omnibox, page_dialog, peek, permission_prompt, profiles, quit_dialog,
    shortcuts_panel, sidebar, spaces, tab_name, tab_preview, tab_switcher, theme, toast, toolbar,
    viewport,
};

/// Paints the header over the sidebar and the page it comes before in the tree.
const HEADER_PAINT_ORDER: i16 = 1;

pub(crate) fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    #[cfg(elaris_ui = "macos")]
    crate::platform::macos::menu::refresh(state);
    state.system_reduced_motion.set(cx.system_reduced_motion());
    let blur = cx.window_backdrop_supported(elaris_ui::WindowBackdrop::Blur);
    // DWM tints Acrylic with the system scheme. Keep an opaque backing when a
    // space forces the opposite scheme or Windows declines the effect.
    #[cfg(windows)]
    let blur = blur
        || (cx.window_backdrop() == elaris_ui::WindowBackdrop::Acrylic
            && !cx.system_reduced_transparency()
            && !cx.system_increased_contrast()
            && theme::for_look(&state.active_look(), cx.system_dark()).dark == cx.system_dark());
    theme::follow_compositor_blur(blur);
    // `./elaris run --ui --gallery`: the component sheet in place of the browser, for UI work.
    #[cfg(debug_assertions)]
    if gallery::requested() {
        return gallery::view(state, cx);
    }
    if state.is_mini() {
        return mini::view(state, cx);
    }
    theme::follow_system_contrast(cx.system_increased_contrast());
    let look = state.look();
    let theme = theme::for_look(&look, cx.system_dark());
    if state.settings.reduce_motion {
        cx.reduced_motion(true);
    }
    // Return activates a focused button, as it does in every other browser's chrome.
    cx.press_on_return();
    let reduced_motion = cx.is_reduced_motion();
    state.browser.note_scale(cx.env().scale);
    state.browser.note_dark(theme.dark);
    let (light_selection, dark_selection) = theme::page_selection_colors(look.accent);
    state
        .browser
        .note_selection_colors(light_selection, dark_selection);
    crate::platform::note_page_backdrop(
        state
            .browser
            .active_tab()
            .filter(|tab| !tab.is_internal())
            .map_or(theme.page, |tab| tab.surface.background_or(theme.page)),
    );
    #[cfg(elaris_ui = "macos")]
    cx.set_titlebar(theme::native_titlebar(
        theme::HEADER_HEIGHT,
        sidebar::peek_controls_inset(state),
    ));
    let window_size = cx
        .layout_size("window")
        .unwrap_or([WINDOW_MIN_SIZE.0, WINDOW_MIN_SIZE.1]);
    let mut overlays = Vec::new();
    let mut window = layout(
        state,
        cx,
        &theme,
        window_size,
        reduced_motion,
        &mut overlays,
    );
    let show_panels = state.browser.peek.is_none() && state.tab_switcher.is_none();
    collect_overlays(
        state,
        cx,
        &theme,
        window_size,
        reduced_motion,
        show_panels,
        &mut overlays,
    );
    if show_panels
        && let Some(panel) = hosted_panel(
            state,
            cx,
            &theme,
            window_size[1],
            reduced_motion,
            overlays.is_empty(),
        )
    {
        window = window.child(panel);
    }
    let (hover_enter, hover_exit) = if reduced_motion {
        (elaris_ui::Anim::INSTANT, elaris_ui::Anim::INSTANT)
    } else {
        (theme::HOVER_ENTER, theme::HOVER_EXIT)
    };
    elaris_ui_kit::root(
        window
            .diagnostic_animation_source(MotionSource::BrowserChrome)
            .hover_motion_within(hover_enter, hover_exit),
        overlays,
    )
}

fn layout(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &theme::Theme,
    window_size: [f32; 2],
    reduced_motion: bool,
    overlays: &mut Vec<El>,
) -> El {
    let fullscreen = state.browser.fullscreen_tab().is_some();
    #[cfg(not(elaris_ui = "linux"))]
    let titlebar_inset = cx.titlebar_inset();
    #[cfg(elaris_ui = "linux")]
    let titlebar_inset = 0.0;
    let mut window = toolbar::track_drags(
        state,
        surface(state, theme, false, cx.env().scale, cx.system_dark()),
    );
    window = sidebar::observe_edges(window, state, window_size);
    if fullscreen {
        window = window.child(viewport::view(state, theme, overlays, reduced_motion));
    } else {
        let sidebar = sidebar::view(state, cx, theme, overlays, reduced_motion);
        let page = viewport::view(state, theme, overlays, reduced_motion);
        let header = sidebar::header::shown(state)
            .then(|| sidebar::header::view(state, theme, cx, overlays, reduced_motion));
        // First in the tree, so Tab and screen readers meet the browser controls before the tabs
        // and the page; `paint_order` keeps them drawn over both.
        window = window.children(header.map(|header| header.paint_order(HEADER_PAINT_ORDER)));
        window = if state.sidebar_on_right() {
            window.child(page).child(sidebar)
        } else {
            window.child(sidebar).child(page)
        };
        if state.sidebar.collapsed {
            window = window.child(sidebar::peek(
                state,
                cx,
                theme,
                window_size,
                titlebar_inset,
                overlays,
                reduced_motion,
            ));
        } else {
            let window_width = cx.layout_size("window").map_or(0.0, |size| size[0]);
            window = window.child(sidebar::resize::handle(state, window_width));
        }
    }
    // Once per frame: the docked and the floating sidebar both draw the tab list while it closes.
    if !fullscreen {
        sidebar::tabs::drag_overlay(state, theme, overlays, reduced_motion);
    }
    peek::with_layer(window, state, theme, reduced_motion)
}

fn collect_overlays(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &theme::Theme,
    window_size: [f32; 2],
    reduced_motion: bool,
    show_panels: bool,
    overlays: &mut Vec<El>,
) {
    if show_panels
        && let Some(find) = find::view(state, theme, reduced_motion, viewport::page_origin(state))
    {
        overlays.push(find);
    }
    overlays.extend(tab_preview::view(state, cx, theme, reduced_motion));
    overlays.extend(sidebar::folder_panel::view(
        state,
        cx,
        theme,
        reduced_motion,
    ));
    viewport::menu::view(state, theme, overlays, window_size[1]);
    sidebar::tabs::context_menu(state, theme, overlays, window_size[1]);
    overlays.extend(tab_name::card(state, cx, theme));
    #[cfg(elaris_ui = "macos")]
    customize::screen_anchor(state, overlays, window_size);
    #[cfg(not(elaris_ui = "macos"))]
    customize::view(state, theme, overlays, window_size, reduced_motion);
    sidebar::header::history_menu(state, theme, overlays, window_size[1]);
    sidebar::header::reload_menu(state, theme, overlays, window_size[1]);
    overlays.extend(tab_switcher::view(
        state,
        cx,
        theme,
        window_size[1],
        reduced_motion,
    ));
    overlays.extend(toast::view(state, theme, window_size[0], reduced_motion));
    #[cfg(not(elaris_ui = "macos"))]
    site_permissions::view(state, theme, overlays, reduced_motion);
    overlays.extend(permission_prompt::view(
        state,
        theme,
        viewport::page_origin(state),
    ));
    form_picker::view(state, theme, overlays, reduced_motion, window_size[1]);
    page_dialog::view(state, theme, overlays);
    folder_style::view(state, cx, theme, overlays);
    folder_close::view(state, theme, overlays);
    profiles::editor(state, theme, overlays);
    spaces::editor(state, theme, overlays);
    feedback::view(state, theme, overlays);
    quit_dialog::view(state, theme, overlays);
}

// AppKit draws hosted glass above the entire Metal layer. A menu or prompt
// must win, so decide whether glass can be frontmost after collecting overlays.
fn hosted_panel(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &theme::Theme,
    height: f32,
    reduced_motion: bool,
    frontmost: bool,
) -> Option<El> {
    if !state.inline_omnibox()
        && let Some(panel) = omnibox::view(state, cx, theme, height, reduced_motion, frontmost)
    {
        return Some(panel);
    }
    shortcuts_panel::view(state, theme, height, reduced_motion)
        .or_else(|| downloads::view(state, cx, theme, height, reduced_motion, frontmost))
}

/// The window's background, glass included, laid out as a column or a row.
pub(super) fn surface(
    state: &AppState,
    theme: &theme::Theme,
    column: bool,
    scale: f32,
    system_dark: bool,
) -> El {
    let mut window = if column { col() } else { row() }
        .key("window")
        .w_full()
        .h_full();
    // The material, tint and grain follow the space committed to; the colours drawn over them
    // crossfade space to space (see `sidebar::spaces::backdrop`).
    let look = state.active_look();
    let glass_enabled = theme::glass(&look);
    let backdrop = sidebar::spaces::backdrop(state, system_dark);
    // The window's own colour, shown through glass by the tint layers or drawn straight.
    let base = if backdrop.is_empty() {
        theme.clone()
    } else {
        theme::for_look(&look, system_dark)
    };
    // macOS glass replaces the fill, while compositor blur keeps it as a tint. The tint layers
    // already tint the glass, so only the fallback fill stays here.
    window = window.fill(if glass_enabled && !cfg!(elaris_ui = "macos") {
        elaris_ui::Color::TRANSPARENT
    } else {
        base.window
    });
    if !glass_enabled && let Some(to) = base.window_to {
        window = window.gradient(base.window, to);
    }
    // Windows applies Acrylic to the whole window at creation.
    if glass_enabled && !cfg!(windows) {
        window = window.system_material(glass_material(look.glass_style));
    }
    // Keep the effect layers mounted as their settings change. Stable children let the renderer
    // update their opacity in place instead of rebuilding the window's content tree.
    // A solid floor for when glass is off. The window's own fill and the layers above it ease
    // between translucent and opaque colours while the material is added or removed at once,
    // which would leave the desktop showing through for the length of the ease. The floor snaps
    // opaque the moment the material goes, and fades away behind the glass as it arrives.
    let mut floor = base.clone();
    floor.window = floor.window.alpha(1.0);
    floor.window_to = floor.window_to.map(|to| to.alpha(1.0));
    window = window.child(
        tint_layer("window-solid", &floor, !glass_enabled).opacity_motion(if glass_enabled {
            theme::SPACE_SETTLE.into()
        } else {
            elaris_ui::Anim::INSTANT
        }),
    );
    window = window.child(
        elaris_ui::el()
            .key("window-frost")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .opacity(if glass_enabled && theme::frosts(&look) {
                f32::from(look.tint_opacity) / 100.0
            } else {
                0.0
            })
            .system_material(SystemMaterial::Popover),
    );
    window = if backdrop.is_empty() {
        window.child(tint_layer("window-tint", theme, glass_enabled))
    } else {
        window.children(backdrop)
    };
    window
        .children(sidebar::spaces::tint(state))
        .child(components::grain::layer(
            look.grain_enabled,
            look.grain,
            scale,
        ))
}

/// A full-window layer in a theme's window colour, fading to its second colour if it has one.
/// With `shown` off it draws nothing, leaving the window's own fill to do it.
pub(super) fn tint_layer(key: impl Into<String>, theme: &theme::Theme, shown: bool) -> El {
    let layer = elaris_ui::el()
        .key(key.into())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .opacity(if shown { 1.0 } else { 0.0 })
        .inert()
        .a11y_hidden();
    match theme.window_to {
        Some(to) => layer.gradient(theme.window, to),
        None => layer.fill(theme.window),
    }
}

fn glass_material(style: GlassStyle) -> SystemMaterial {
    match style {
        GlassStyle::Frosted => SystemMaterial::Popover,
        GlassStyle::Liquid => SystemMaterial::Glass,
    }
}
