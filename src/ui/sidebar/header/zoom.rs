// SPDX-License-Identifier: GPL-3.0-only

//! The page-zoom chip and the compact stepper popover that changes it.

use elaris_ui::tok::{radius, space, type_};
use elaris_ui::{
    Align, Color, El, Icon, LiveRegion, Side, Transition, Tx, col, el, icon, row, text,
};

use crate::app::AppState;
use crate::tab::TabId;
use crate::ui::components::controls::{icon_button, keyboard_reachable};
use crate::ui::components::menu::Popover;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

const MIN_ZOOM: u16 = 30;
const MAX_ZOOM: u16 = 500;

/// Hides the zoom chip once its time is up.
pub(crate) fn settle_zoom_chip(state: &mut AppState, clock: f64) -> bool {
    match state.zoom_chip {
        Some((_, until)) if clock >= until => {
            state.zoom_chip = None;
            true
        }
        _ => false,
    }
}

/// The page-zoom chip with its popover. It shows for a moment after the active page's zoom changes,
/// and stays while its popover is open or the page has an explicit zoom override.
pub(in crate::ui) fn zoom_indicator(
    state: &AppState,
    theme: &Theme,
    overlays: &mut Vec<El>,
) -> Option<El> {
    let tab = state
        .browser
        .active_tab()
        .filter(|tab| !tab.is_internal())?;
    let id = tab.id();
    let flashing = state.zoom_chip.is_some_and(|(shown, _)| shown == id);
    let open = state.zoom_menu == Some(id);
    if !flashing && !open && tab.zoom_override.is_none() {
        return None;
    }
    let zoom = state.browser.page_zoom(tab);
    let default = state.settings.page_zoom;
    let caption = format!("{zoom}%");
    let reduced = state.reduced_motion();
    let trigger = keyboard_reachable(el())
        .key("zoom-indicator")
        .h(theme::COMPACT_PILL_HEIGHT)
        .px(space::S1 + 2.0)
        .transition(if reduced {
            Transition::opacity()
        } else {
            Transition::scale(0.96).combined(Transition::opacity())
        })
        .center()
        .radius(radius::SM)
        .continuous_corners()
        .border(1.0, theme.overlay_border)
        .fill(if open { theme.press } else { theme.hover })
        .hover(theme.press)
        .press(theme.press)
        .press_scale(if reduced { 1.0 } else { theme::PRESS_SCALE })
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .label(format!("Page zoom {caption}"))
        .help("Page zoom")
        .child(
            text(caption.clone())
                .font(type_::LABEL.features("'tnum' 1"))
                .color(if open || flashing {
                    theme.text
                } else {
                    theme.text_muted
                })
                .single_line(),
        )
        .on_press_tx(move |state: &mut AppState, tx: &mut Tx| {
            state.dismiss_context_menu();
            state.dismiss_navigation_menu();
            state.dismiss_page_menu();
            let opening = state.zoom_menu != Some(id);
            state.zoom_menu = opening.then_some(id);
            if opening && tx.focused() == Some("zoom-indicator") {
                tx.focus("page-zoom-out", true);
            }
        });

    let can_reset = zoom != default || tab.zoom_override.is_some();
    let reset_label = format!("Reset to {default}%");
    let stepper = row()
        .w_full()
        .center_y()
        .gap(space::S1)
        .child(step_button(
            "page-zoom-out",
            "Zoom Out",
            &icons::MINIMIZE,
            zoom <= MIN_ZOOM,
            id,
            -10,
            theme,
        ))
        .child(
            el().key("page-zoom-value")
                .grow(1.0)
                .min_w(theme::ZOOM_VALUE_MIN_WIDTH)
                .h(theme::ICON_BUTTON)
                .center()
                .child(
                    text(caption)
                        .font(type_::TITLE)
                        .color(theme.text)
                        .single_line()
                        .live_region(LiveRegion::Polite),
                ),
        )
        .child(step_button(
            "page-zoom-in",
            "Zoom In",
            &icons::PLUS,
            zoom >= MAX_ZOOM,
            id,
            10,
            theme,
        ));

    let reset = el()
        .key("page-zoom-reset")
        .w_full()
        .h(theme::MENU_ROW_HEIGHT)
        .px(theme::MENU_ROW_PADDING)
        .center()
        .radius(theme::MENU_ITEM_RADIUS)
        .continuous_corners()
        .role("button")
        .label(reset_label.clone())
        .focusable(can_reset)
        .disabled(!can_reset)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .hover(if can_reset {
            theme.hover
        } else {
            Color::TRANSPARENT
        })
        .press(if can_reset {
            theme.press
        } else {
            Color::TRANSPARENT
        })
        .opacity(if can_reset {
            1.0
        } else {
            theme.disabled_opacity
        })
        .child(
            text(reset_label)
                .font(type_::LABEL)
                .color(theme.text)
                .single_line(),
        );
    let reset = if can_reset {
        reset.on_press(move |state: &mut AppState| {
            state.zoom_menu = None;
            if state.browser.active_tab().is_some_and(|tab| tab.id() == id) {
                state.change_page_zoom(id, 0);
            }
        })
    } else {
        reset
    };

    let body = col()
        .w_full()
        .py(space::S1)
        .gap(space::S1)
        .child(stepper)
        .child(reset);

    let popover = Popover::new("page-zoom")
        .trigger(trigger)
        .label("Page zoom")
        .placement(Side::Bottom, Align::End)
        .open(open)
        .on_close_anywhere(|state: &mut AppState| state.zoom_menu = None)
        .child(body);
    Some(popover.build(state, theme, overlays))
}

fn step_button(
    key: &'static str,
    label: &'static str,
    glyph: &'static Icon,
    disabled: bool,
    id: TabId,
    delta: i16,
    theme: &Theme,
) -> El {
    if disabled {
        // Keep the button in the Tab order via `aria_disabled` so reaching 30% or 500% from the
        // keyboard never drops focus out of the popover, while suppressing pointer feedback.
        return el()
            .key(key)
            .size(theme::ICON_BUTTON, theme::ICON_BUTTON)
            .center()
            .radius(theme::ICON_BUTTON_RADIUS)
            .continuous_corners()
            .role("button")
            .label(label)
            .help(label)
            .focusable(true)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .aria_disabled(true)
            .opacity(theme.disabled_opacity)
            .child(icon(glyph, theme::ICON).color(theme.icon));
    }
    icon_button(key, label, glyph, theme::ICON_BUTTON, theme)
        .focusable(true)
        .preserve_focus_on_press(true)
        .on_press(move |state: &mut AppState| {
            if state.browser.active_tab().is_some_and(|tab| tab.id() == id) {
                state.change_page_zoom(id, delta);
            }
        })
}

#[cfg(test)]
mod tests {
    use elaris_ui::{Env, Key, KeyEvent, Mods, Runtime};

    use crate::app::AppState;

    fn click(runtime: &mut Runtime<AppState>, key: &str) {
        let [x, y, w, h] = runtime
            .elements()
            .into_iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .rect;
        runtime.pointer_down(x + w / 2.0, y + h / 2.0);
        runtime.pointer_up(x + w / 2.0, y + h / 2.0);
        for _ in 0..20 {
            runtime.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn zoom_popover_steps_repeatedly_and_resets() {
        let mut state = AppState::new(Some("https://example.com"));
        let id = state.browser.active_tab().unwrap().id();
        state.change_page_zoom(id, 10);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1080.0, 720.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime.frame(1.0);

        click(&mut runtime, "zoom-indicator");
        assert_eq!(runtime.state.zoom_menu, Some(id));
        assert!(
            !runtime.state.omnibox.open,
            "clicking the zoom chip should not open the omnibox"
        );

        click(&mut runtime, "page-zoom-in");
        assert_eq!(runtime.state.zoom_menu, Some(id));
        assert_eq!(
            runtime
                .state
                .browser
                .page_zoom(runtime.state.browser.tab(id).unwrap()),
            120
        );

        click(&mut runtime, "page-zoom-out");
        assert_eq!(runtime.state.zoom_menu, Some(id));
        assert_eq!(
            runtime
                .state
                .browser
                .page_zoom(runtime.state.browser.tab(id).unwrap()),
            110
        );

        click(&mut runtime, "page-zoom-reset");
        assert_eq!(runtime.state.zoom_menu, None);
        assert_eq!(
            runtime
                .state
                .browser
                .page_zoom(runtime.state.browser.tab(id).unwrap()),
            100
        );
    }

    #[test]
    fn zoom_chip_is_keyboard_reachable_and_escape_returns_focus() {
        let mut state = AppState::new(Some("https://example.com"));
        let id = state.browser.active_tab().unwrap().id();
        state.change_page_zoom(id, 10);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1080.0, 720.0),
            Env::new(false, 1.0),
        );
        runtime.set_full_keyboard_access(true);
        runtime.frame(0.0);
        runtime.frame(1.0);

        let focused = |rt: &Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|el| el.focused)
                .and_then(|el| el.key)
        };
        let mut reached = false;
        for _ in 0..30 {
            runtime.key(KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            });
            runtime.frame(1.0 / 60.0);
            if focused(&runtime).as_deref() == Some("zoom-indicator") {
                reached = true;
                break;
            }
        }
        assert!(reached, "Tab should reach zoom-indicator");

        runtime.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        for _ in 0..10 {
            runtime.frame(1.0 / 60.0);
        }
        assert_eq!(runtime.state.zoom_menu, Some(id));
        assert_eq!(focused(&runtime).as_deref(), Some("page-zoom-out"));

        runtime.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        for _ in 0..10 {
            runtime.frame(1.0 / 60.0);
        }
        assert_eq!(runtime.state.zoom_menu, None);
        assert_eq!(focused(&runtime).as_deref(), Some("zoom-indicator"));
    }

    #[test]
    fn stepping_to_zoom_limit_keeps_focus_on_step_button() {
        let mut state = AppState::new(Some("https://example.com"));
        let id = state.browser.active_tab().unwrap().id();
        state.change_page_zoom(id, -60); // 40%
        state.zoom_menu = Some(id);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1080.0, 720.0),
            Env::new(false, 1.0),
        );
        runtime.set_full_keyboard_access(true);
        runtime.frame(0.0);
        runtime.update(|_, tx| tx.focus("page-zoom-out", true));
        runtime.frame(1.0 / 60.0);

        // One more step reaches MIN_ZOOM (30%); button becomes aria-disabled without dropping focus.
        runtime.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        for _ in 0..10 {
            runtime.frame(1.0 / 60.0);
        }
        assert_eq!(
            runtime
                .state
                .browser
                .page_zoom(runtime.state.browser.tab(id).unwrap()),
            super::MIN_ZOOM
        );
        let focused = runtime
            .elements()
            .into_iter()
            .find(|el| el.focused)
            .and_then(|el| el.key);
        assert_eq!(focused.as_deref(), Some("page-zoom-out"));
    }

    #[test]
    fn reset_respects_custom_default_zoom_and_explicit_override() {
        let mut state = AppState::new(Some("https://example.com"));
        state.set_page_zoom(125);
        let id = state.browser.active_tab().unwrap().id();
        // Open popover at default zoom (125%) with no override: Reset is disabled.
        state.zoom_menu = Some(id);
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1080.0, 720.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime.frame(1.0);
        let reset = runtime
            .elements()
            .into_iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some("page-zoom-reset"))
            .expect("reset button rendered");
        assert_eq!(reset.label.as_deref(), Some("Reset to 125%"));
        click(&mut runtime, "page-zoom-reset");
        assert_eq!(
            runtime.state.zoom_menu,
            Some(id),
            "disabled reset should not close popover"
        );

        // Give the tab an explicit override equal to default (Some(125)): Reset is enabled and clears it.
        runtime.update(|state, _| {
            state.browser.tab_mut(id).unwrap().zoom_override = Some(125);
        });
        runtime.frame(1.0 / 60.0);
        click(&mut runtime, "page-zoom-reset");
        assert_eq!(runtime.state.zoom_menu, None);
        assert_eq!(runtime.state.browser.tab(id).unwrap().zoom_override, None);
    }

    #[test]
    fn zoom_chip_keeps_its_width_beside_a_long_url_and_hovered_actions() {
        let mut state = AppState::new(Some(
            "https://very-long-subdomain-for-testing-truncation.example.com/some/deep/path",
        ));
        state.settings.sidebar_width = Some(crate::ui::theme::SIDEBAR_MIN_WIDTH as u16);
        state.sidebar = crate::ui::SidebarState::remembered(&state.settings);
        let id = state.browser.active_tab().unwrap().id();
        state.change_page_zoom(id, 400);
        let mut runtime =
            Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        runtime.frame(1.0);

        let [x, y, w, h] = runtime.presented("omnibox-launcher").unwrap().0;
        let idle = runtime.presented("zoom-indicator").unwrap().0;
        runtime.pointer_move(x + 12.0, y + h / 2.0);
        for _ in 0..20 {
            runtime.frame(1.0 / 60.0);
        }

        let buttons = runtime.presented("omnibox-buttons").unwrap().0;
        let [cx, cy, cw, ch] = runtime.presented("zoom-indicator").unwrap().0;
        assert_eq!(cw, idle[2]);
        assert_eq!(ch, 22.0);
        assert!(cx > x && cx + cw < x + w && cy > y && cy + ch < y + h);
        assert!(cx + cw < buttons[0]);
    }

    #[test]
    fn zoom_chip_fits_the_toolbar_and_keeps_the_compact_address_centered() {
        use elaris_core::settings::AddressBarPosition::{CompactToolbar, Toolbar};

        for position in [CompactToolbar, Toolbar] {
            let mut state = AppState::new(Some("https://example.org"));
            state.set_address_bar(position);
            let id = state.browser.active_tab().unwrap().id();
            state.change_page_zoom(id, 10);
            let mut runtime =
                Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
            runtime.frame(0.0);
            runtime.frame(1.0);

            let [x, y, w, h] = runtime.presented("toolbar-address-bar").unwrap().0;
            let [cx, cy, cw, ch] = runtime.presented("zoom-indicator").unwrap().0;
            if position == CompactToolbar {
                assert!(cx + cw < runtime.presented("reload").unwrap().0[0]);
                let centered = |runtime: &Runtime<AppState>| {
                    let [ax, _, aw, _] = runtime.presented("compact-address").unwrap().0;
                    assert!((ax + aw / 2.0 - (x + w / 2.0)).abs() <= 0.5);
                };
                centered(&runtime);
                runtime.pointer_move(x + w / 2.0, y + h / 2.0);
                runtime.frame(1.0);
                assert!(runtime.presented("omnibox-buttons").is_some());
                centered(&runtime);
            }
            assert_eq!(ch, 22.0);
            assert_eq!(cy - y, (h - ch) / 2.0);
            assert!(cy > y && cy + ch < y + h);
        }
    }
}
