// SPDX-License-Identifier: GPL-3.0-only

//! The mini window: one page under a slim header with navigation, the site, and a way to move
//! the page into a full window.

use elaris_ui::tok::type_;
use elaris_ui::{Cx, El, row, text};

use super::components::controls;
use super::sidebar::header;
use super::theme::{self, Theme};
use super::{icons, page_dialog, peek, permission_prompt, viewport};
use crate::app::{AppState, open_in_browser};
use elaris_core::address::compact_address;

pub(super) fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    theme::follow_system_contrast(cx.system_increased_contrast());
    let theme = theme::for_settings(&state.settings, cx.system_dark());
    let dark = theme.dark;
    if state.settings.reduce_motion {
        cx.reduced_motion(true);
    }
    cx.press_on_return();
    let reduced_motion = cx.is_reduced_motion();
    state.browser.note_scale(cx.env().scale);
    state.browser.note_dark(dark);
    crate::platform::note_page_backdrop(theme.page);
    let mut overlays = Vec::new();

    let fullscreen = state.browser.fullscreen_tab().is_some();
    let page = viewport::view(state, &theme, &mut overlays, reduced_motion);
    let window_size = cx
        .layout_size("window")
        .unwrap_or([super::WINDOW_MIN_SIZE.0, super::WINDOW_MIN_SIZE.1]);
    let mut window = super::window::surface(
        state,
        &theme,
        cfg!(elaris_ui = "linux"),
        cx.env().scale,
        cx.system_dark(),
    );
    if fullscreen {
        window = window.child(page);
    } else if cfg!(elaris_ui = "linux") {
        // The header takes its own row above the page.
        window = window.child(toolbar(state, &theme, cx)).child(
            row()
                .key("window-content")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(page),
        );
    } else {
        // The header floats over the native titlebar band, where the page leaves room for it.
        window = window.child(page).child(toolbar(state, &theme, cx));
    }
    window = peek::with_layer(window, state, &theme, reduced_motion);
    viewport::menu::view(state, &theme, &mut overlays, window_size[1]);
    header::history_menu(state, &theme, &mut overlays, window_size[1]);
    header::reload_menu(state, &theme, &mut overlays, window_size[1]);
    overlays.extend(permission_prompt::view(
        state,
        &theme,
        viewport::page_origin(state),
    ));
    super::form_picker::view(state, &theme, &mut overlays, reduced_motion, window_size[1]);
    page_dialog::view(state, &theme, &mut overlays);
    let (hover_enter, hover_exit) = if reduced_motion {
        (elaris_ui::Anim::INSTANT, elaris_ui::Anim::INSTANT)
    } else {
        (theme::HOVER_ENTER, theme::HOVER_EXIT)
    };
    elaris_ui_kit::root(
        window.hover_motion_within(hover_enter, hover_exit),
        overlays,
    )
}

/// Window controls, navigation, the page's site and the button that opens it in a full window.
fn toolbar(state: &AppState, theme: &Theme, _cx: &mut Cx<AppState>) -> El {
    let site = state
        .browser
        .active_tab()
        .map_or("", |tab| compact_address(&tab.url));
    let mut bar = row()
        .key("mini-header")
        .h(theme::HEADER_HEIGHT)
        .pr(theme::SIDEBAR_PADDING)
        .gap(theme::NAV_GAP)
        .center_y()
        .w_full()
        .window_drag();
    #[cfg(elaris_ui = "linux")]
    {
        bar = bar.raise().pl(theme::SIDEBAR_PADDING);
    }
    #[cfg(not(elaris_ui = "linux"))]
    {
        bar = bar
            .absolute(0.0, 0.0)
            .child(header::window_controls(_cx.titlebar_inset(), theme));
    }
    bar = bar
        .children(
            state
                .settings
                .toolbar
                .start
                .iter()
                .chain(&state.settings.toolbar.end)
                .filter(|item| item.navigates())
                .map(|&item| header::navigation_button(state, theme, item)),
        )
        .child(
            text(site)
                .key("mini-site")
                .font(type_::LABEL)
                .color(theme.text_muted)
                .single_line()
                .truncate()
                .grow(1.0)
                .label("Site"),
        );
    let open = controls::icon_button(
        "mini-open-in-elaris",
        "Open in Elaris",
        &icons::OPEN_TAB,
        theme::ICON_BUTTON,
        theme,
    )
    .on_press_tx(open_in_browser);
    bar = bar.child(open);
    #[cfg(elaris_ui = "linux")]
    {
        bar = bar.children(header::linux_window_controls(state, theme));
    }
    bar
}
