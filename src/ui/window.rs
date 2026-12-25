// SPDX-License-Identifier: GPL-3.0-only

//! Assemble one browser frame. Keep the base layout, transient overlay stack and
//! native glass decision separate: the order here also determines keyboard focus.

use crate::app::AppState;
use elaris_core::appearance::GlassStyle;
use elaris_ui::{Cx, El, MotionSource, SystemMaterial, row};

#[cfg(debug_assertions)]
use super::gallery;
#[cfg(not(elaris_ui = "macos"))]
use super::site_permissions;
use super::{
    WINDOW_MIN_SIZE, components, customize, downloads, extension_sidebar, feedback, find,
    folder_close, folder_style, form_picker, mini, omnibox, page_dialog, peek, permission_prompt,
    profiles, quit_dialog, shortcuts_panel, sidebar, spaces, tab_name, tab_preview, tab_switcher,
    theme, toast, toolbar, viewport,
};

/// Paints the header over the sidebar and the page it comes before in the tree.
const HEADER_PAINT_ORDER: i16 = 1;

pub(crate) fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    #[cfg(elaris_ui = "macos")]
    crate::platform::macos::menu::refresh(state);
    state.system_reduced_motion.set(cx.system_reduced_motion());
    // `./elaris run --ui --gallery`: the component sheet in place of the browser, for UI work.
    #[cfg(debug_assertions)]
    if gallery::requested() {
        return gallery::view(state, cx);
    }
    theme::follow_system(cx);
    let theme = theme::for_settings(&state.settings, cx.system_dark());
    if state.settings.reduce_motion {
        cx.reduced_motion(true);
    }
    // Return activates a focused button, as it does in every other browser's chrome.
    cx.press_on_return();
    let reduced_motion = cx.is_reduced_motion();
    // Keep the same overlay mounted while the browser replaces the empty base.
    let onboarding = state.setup.as_ref().map(|setup| {
        super::onboarding::view(state, setup, cx)
            .absolute(0., 0.)
            .paint_order(100)
    });
    if state.setup.as_ref().is_some_and(|setup| !setup.finishing) {
        return root(
            elaris_ui::el(),
            onboarding.into_iter().collect(),
            reduced_motion,
        );
    }
    state.browser.note_scale(cx.env().scale);
    state.browser.note_dark(theme.dark);
    let (light_selection, dark_selection) = theme::page_selection_colors(state.settings.accent());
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
    if state.is_mini() {
        return mini::view(state, cx, &theme, reduced_motion);
    }
    #[cfg(elaris_ui = "macos")]
    cx.set_titlebar(theme::native_titlebar(
        if state.horizontal_tabs() {
            theme::HORIZONTAL_STRIP_HEIGHT
        } else {
            theme::HEADER_HEIGHT
        },
        sidebar::peek_controls_inset(state),
    ));
    let mut overlays = Vec::new();
    let mut window = layout(state, cx, &theme, reduced_motion, &mut overlays);
    let show_panels = state.browser.peek.is_none() && state.tab_switcher.is_none();
    collect_overlays(
        state,
        cx,
        &theme,
        reduced_motion,
        show_panels,
        &mut overlays,
    );
    if show_panels
        && let Some(panel) = hosted_panel(
            state,
            cx,
            &theme,
            overlays.is_empty() && onboarding.is_none(),
        )
    {
        window = window.child(panel);
    }
    overlays.extend(onboarding);
    // With focus in the toolbar, or nowhere, the page keys are the page's, as they are in the page
    // itself: they never page the tab list.
    root(window, overlays, reduced_motion).keys_scroll(viewport::focus_key(&state.browser))
}

pub(super) fn root(window: El, overlays: Vec<El>, reduced_motion: bool) -> El {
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
    reduced_motion: bool,
    overlays: &mut Vec<El>,
) -> El {
    let fullscreen = state.browser.fullscreen_tab().is_some();
    #[cfg(not(elaris_ui = "linux"))]
    let titlebar_inset = cx.titlebar_inset();
    #[cfg(elaris_ui = "linux")]
    let titlebar_inset = 0.0;
    let mut window = toolbar::track_drags(state, surface(state, theme, cx.env().scale));
    if !state.horizontal_tabs() {
        window = sidebar::observe_edges(window, state);
    }
    if fullscreen {
        window = window.child(viewport::view(state, cx, theme, overlays, reduced_motion));
    } else if state.horizontal_tabs() {
        let chrome = super::horizontal_tabs::view(state, cx, theme, overlays, reduced_motion);
        let body = row()
            .key("horizontal-body")
            .w_full()
            .h(0.0)
            .grow(1.0)
            .min_h(0.0)
            .child(viewport::view(state, cx, theme, overlays, reduced_motion))
            .children(extension_sidebar::view(state, theme));
        let bar = state
            .settings
            .bookmarks_bar
            .then(|| super::bookmarks::bar(state, theme, overlays));
        window = window.child(
            elaris_ui::col()
                .w_full()
                .h_full()
                .child(chrome)
                .children(bar)
                .child(body),
        );
    } else {
        let entrance = state.setup.as_ref().and_then(|setup| setup.entrance());
        let sidebar = assemble(
            sidebar::view(state, cx, theme, overlays, reduced_motion),
            entrance,
            (0.16, 0.68),
            [if state.sidebar_on_right() { 16. } else { -16. }, 0.],
        );
        let page = assemble(
            viewport::view(state, cx, theme, overlays, reduced_motion),
            entrance,
            (0.25, 0.88),
            [0., 8.],
        );
        let header = sidebar::header::shown(state).then(|| {
            assemble(
                sidebar::header::view(state, theme, cx, overlays, reduced_motion),
                entrance,
                (0.22, 0.72),
                [0., -8.],
            )
        });
        // First in the tree, so Tab and screen readers meet the browser controls before the tabs
        // and the page; `paint_order` keeps them drawn over both.
        window = window.children(header.map(|header| header.paint_order(HEADER_PAINT_ORDER)));
        let panel = extension_sidebar::view(state, theme);
        window = if state.sidebar_on_right() {
            window.child(page).children(panel).child(sidebar)
        } else {
            window.child(sidebar).child(page).children(panel)
        };
        if state.sidebar.collapsed {
            window = window.child(sidebar::peek(
                state,
                cx,
                theme,
                titlebar_inset,
                overlays,
                reduced_motion,
            ));
        } else {
            window = window.child(sidebar::resize::handle(state, 0.0));
        }
    }
    if !fullscreen {
        sidebar::tabs::drag_overlay(state, theme, overlays, reduced_motion);
    }
    peek::with_layer(window, state, theme, reduced_motion)
}

/// Stagger a browser region in behind the closing setup: it slides from `from` and fades in
/// across the `window` share of the exit.
fn assemble(el: El, entrance: Option<f32>, window: (f32, f32), from: [f32; 2]) -> El {
    let Some(p) = entrance else {
        return el;
    };
    let t = ((p - window.0) / (window.1 - window.0)).clamp(0., 1.);
    let rest = (1. - t).powi(3);
    el.offset(from[0] * rest, from[1] * rest).opacity(1. - rest)
}

/// The window's content size, known on the first view run. Reading it runs the view on every step
/// of a window resize, so read it only once something that needs it is on screen, and pin to an
/// edge where that will do. Outside a view build it is the smallest size the window can have.
pub(super) fn size(state: &AppState) -> [f32; 2] {
    let smallest = if state.is_mini() {
        theme::MINI_WINDOW_MIN_SIZE
    } else {
        WINDOW_MIN_SIZE
    };
    elaris_ui::memo::window_size().unwrap_or(smallest).into()
}

pub(super) fn toasts(
    state: &AppState,
    theme: &theme::Theme,
    reduced_motion: bool,
    overlays: &mut Vec<El>,
) {
    if !state.toasts.shown.is_empty() {
        overlays.extend(toast::view(state, theme, size(state)[0], reduced_motion));
    }
}

pub(super) fn page_overlays(
    state: &AppState,
    theme: &theme::Theme,
    reduced_motion: bool,
    overlays: &mut Vec<El>,
) {
    let origin = viewport::page_origin(state);
    overlays.extend(find::view(state, reduced_motion, origin));
    sidebar::header::zoom_hud(state, theme, origin, overlays);
}

fn collect_overlays(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &theme::Theme,
    reduced_motion: bool,
    show_panels: bool,
    overlays: &mut Vec<El>,
) {
    if show_panels {
        page_overlays(state, theme, reduced_motion, overlays);
    }
    overlays.extend(tab_preview::view(state, cx, theme, reduced_motion));
    overlays.extend(sidebar::folder_panel::view(
        state,
        cx,
        theme,
        reduced_motion,
    ));
    viewport::menu::view(state, theme, overlays);
    sidebar::tabs::context_menu(state, theme, overlays);
    overlays.extend(tab_name::card(state, cx, theme));
    #[cfg(elaris_ui = "macos")]
    customize::screen_anchor(state, overlays);
    #[cfg(not(elaris_ui = "macos"))]
    customize::view(state, cx, theme, overlays, reduced_motion);
    sidebar::header::history_menu(state, theme, overlays);
    sidebar::header::reload_menu(state, theme, overlays);
    overlays.extend(tab_switcher::view(state, cx, theme, reduced_motion));
    toasts(state, theme, reduced_motion, overlays);
    #[cfg(not(elaris_ui = "macos"))]
    site_permissions::view(cx, state, theme, overlays, reduced_motion);
    overlays.extend(permission_prompt::view(
        state,
        theme,
        viewport::page_origin(state),
    ));
    form_picker::view(state, theme, overlays, reduced_motion);
    page_dialog::view(state, theme, overlays);
    folder_style::view(state, cx, theme, overlays);
    folder_close::view(state, theme, overlays);
    profiles::editor(state, theme, overlays);
    spaces::editor(state, theme, overlays);
    overlays.extend(spaces::creator(state, cx, theme));
    feedback::view(state, theme, overlays);
    quit_dialog::view(state, theme, overlays);
}

// AppKit draws hosted glass above the entire Metal layer. A menu or prompt
// must win, so decide whether glass can be frontmost after collecting overlays.
fn hosted_panel(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &theme::Theme,
    frontmost: bool,
) -> Option<El> {
    if !state.inline_omnibox()
        && let Some(panel) = omnibox::view(state, cx, theme, frontmost)
    {
        return Some(panel);
    }
    shortcuts_panel::view(state, cx, theme, frontmost)
        .or_else(|| downloads::view(state, cx, theme, frontmost))
}

/// The window's background, glass included.
pub(super) fn surface(state: &AppState, theme: &theme::Theme, scale: f32) -> El {
    let mut window = row().key("window").w_full().h_full();
    #[cfg(target_os = "linux")]
    {
        // Window bounds change before the child page reports its final layout.
        window = window.on_layout_tx(|state: &mut AppState, rect, tx| {
            state.browser.window_resized([rect[2], rect[3]]);
            tx.live_only();
        });
    }
    let look = &state.settings;
    let glass_enabled = theme::glass(look);

    let base = theme.window.alpha(1.0);
    // macOS glass replaces the fill, while compositor blur keeps it as a tint. The tint layers
    // already tint the glass, so only the fallback fill stays here.
    window = window.fill(if glass_enabled && !cfg!(elaris_ui = "macos") {
        elaris_ui::Color::TRANSPARENT
    } else {
        base
    });
    if cfg!(elaris_ui = "macos") && glass_enabled {
        window = window.system_material(glass_material(look.glass_style));
    }
    // Keep the effect layers mounted as their settings change. Stable children let the renderer
    // update their opacity in place instead of rebuilding the window's content tree.
    // A solid floor for when glass is off. The window's own fill and the layers above it ease
    // between translucent and opaque colours while the material is added or removed at once,
    // which would leave the desktop showing through for the length of the ease. The floor snaps
    // opaque the moment the material goes, and fades away behind the glass as it arrives.
    window = window.child(
        tint_layer("window-solid", base, !glass_enabled).opacity_motion(if glass_enabled {
            theme::SPACE_SETTLE.into()
        } else {
            elaris_ui::Anim::INSTANT
        }),
    );
    if cfg!(elaris_ui = "macos") {
        let frost = elaris_ui::el()
            .key("window-frost")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .opacity(if theme::frosts(look) {
                f32::from(look.tint_opacity) / 100.0
            } else {
                0.0
            });
        window = window.child(if glass_enabled {
            frost.fill(base).system_material(SystemMaterial::Popover)
        } else {
            frost
        });
    }
    window = window.child(tint_layer("window-tint", theme.window, glass_enabled));
    window.child(components::grain::layer(
        look.grain_enabled,
        look.grain,
        scale,
    ))
}

fn tint_layer(key: impl Into<String>, color: elaris_ui::Color, shown: bool) -> El {
    let layer = elaris_ui::el()
        .key(key.into())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .opacity(if shown { 1.0 } else { 0.0 })
        .inert()
        .a11y_hidden();
    layer.fill(color)
}

fn glass_material(style: GlassStyle) -> SystemMaterial {
    match style {
        GlassStyle::Frosted => SystemMaterial::Popover,
        GlassStyle::Liquid => SystemMaterial::Glass,
    }
}
