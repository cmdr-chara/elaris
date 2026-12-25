// SPDX-License-Identifier: GPL-3.0-only

//! The compact toolbar launches the floating omnibox. Other toolbars edit in place.

use super::editor::{editor, leading};
use super::results::{DROPDOWN_RADIUS, results};
use crate::app::{self, AppState};
use crate::omnibox::Suggestion;
use crate::ui::components::controls::CommandHint;
use crate::ui::theme::{self, Theme};
use crate::ui::{bookmarks, loading_bar, permission_prompt, sidebar, translate, viewport};
use elaris_core::settings::ToolbarItem;
use elaris_ui::tok::type_;
use elaris_ui::{Cx, El, Spring, Transition, col, el, row, text};

/// Whether the toolbar field is currently the omnibox editor.
pub(crate) fn editing(state: &AppState) -> bool {
    state.inline_omnibox()
        && state.omnibox.open
        && state.browser.peek.is_none()
        && state.tab_switcher.is_none()
}

pub(in crate::ui) fn address_bar(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    reduced: bool,
    overlays: &mut Vec<El>,
) -> El {
    let editing = editing(state);
    let radius = field_radius(state);
    let horizontal = state.horizontal_bar();
    let field = if state.connected_tabs() {
        theme.address_field.alpha(1.0)
    } else if horizontal {
        theme.tab_active
    } else {
        theme.address_field
    };
    let blurred = !horizontal && cfg!(target_os = "macos") && !cx.system_reduced_transparency();
    let mut bar = row()
        .key("toolbar-address-bar")
        .no_window_drag()
        .w(0.0)
        .min_w(0.0)
        .grow(1.0)
        .h(theme::TOOLBAR_FIELD_HEIGHT)
        .px(if editing {
            theme::TOOLBAR_EDIT_PADDING
        } else if horizontal {
            theme::HORIZONTAL_FIELD_INSET
        } else {
            theme::ROW_PADDING
        })
        .gap(if horizontal && !editing {
            theme::TOOLBAR_EDIT_PADDING + theme::ICON + theme::ROW_GAP
                - theme::HORIZONTAL_FIELD_INSET
                - theme::CLOSE_BUTTON
        } else {
            theme::ROW_GAP
        })
        .center_y()
        .radius(radius)
        .continuous_corners()
        .fill(field)
        // The field swaps between its states at once: no springing size, corners or fill.
        .token_motion(Spring::NONE);
    if horizontal {
        bar = bar
            .frame_motion(Spring::NONE)
            .transition(Transition::none());
    }
    if state.compact_toolbar() {
        // Shrunk, the field is a small, fully rounded pill.
        let (height, radius) = if viewport::toolbar_shrunk(state) {
            (theme::COMPACT_PILL_HEIGHT, theme::COMPACT_PILL_HEIGHT / 2.0)
        } else {
            (theme::COMPACT_FIELD_HEIGHT, state.chrome_radius())
        };
        let floating = viewport::floating_toolbar(state);
        let bar = bar.h(height).radius(radius).px(theme::NAV_GAP).gap(0.0);
        // Floating, the field scales with its contents clipped to it.
        let bar = if floating {
            bar.clip_rounded(radius)
                .token_motion(theme::spatial_motion(reduced, theme::TOOLBAR_FLOAT_MOTION))
        } else {
            bar
        };
        let page_background = state
            .browser
            .active_tab()
            .filter(|tab| !tab.is_internal())
            .map(|tab| tab.surface.toolbar_background(theme.page));
        let page_theme =
            page_background.map(|background| theme::toolbar_theme(&state.settings, background));
        let theme = page_theme.as_ref().unwrap_or(theme);
        // Over the page, a field that does not blur it is opaque, so the page cannot show through.
        let field = match page_background {
            Some(background) if floating && !blurred => {
                viewport::opaque_over(theme.address_field, background)
            }
            _ => theme.address_field,
        };
        let bar = launcher(
            bar.fill(field).hover(theme.hover),
            state,
            theme,
            reduced,
            overlays,
        )
        .on_hover_change(move |state: &mut AppState, inside, tx| {
            if state.sidebar.compact_bar_hovered != inside {
                state.sidebar.compact_bar_hovered = inside;
                if !inside {
                    state.sidebar.link_tick_shown = false;
                }
                tx.animated();
            }
            if floating {
                viewport::toolbar_hovered(state, inside, tx);
            }
        });
        let bar = if floating {
            bar.on_pointer_move_local(|state: &mut AppState, _, tx| {
                viewport::toolbar_hovered(state, true, tx);
            })
        } else {
            bar
        };
        #[cfg(target_os = "macos")]
        if blurred {
            let scheme = theme.glass_scheme();
            let radius = radius.round() as u32;
            let key = "toolbar-address-bar";
            return if floating {
                cx.native_glass_overlay(key, radius, scheme, bar)
            } else {
                cx.native_glass_with_scheme(key, radius, scheme, bar)
            };
        }
        return bar;
    }
    if !editing {
        #[cfg(target_os = "macos")]
        if blurred {
            if !theme::glass(&state.settings) {
                return theme.native_glass_panel(
                    cx,
                    true,
                    "toolbar-address-bar",
                    radius,
                    launcher(bar, state, theme, reduced, overlays),
                );
            }
            bar = bar.system_material(elaris_ui::SystemMaterial::Glass);
        }
        return launcher(bar, state, theme, reduced, overlays);
    }

    // The field becomes the omnibox: it takes the panel's surface and a focus ring while empty.
    // With suggestions below it drops the ring and squares its lower corners, so the two read as
    // one borderless surface.
    let suggestions = state.suggestions();
    let input = &state.omnibox.input;
    let initial = horizontal
        && state.omnibox.scope == crate::omnibox::Scope::All
        && !state.omnibox.selection_moved
        && (input.text.is_empty()
            || (state.omnibox.mode == crate::omnibox::Mode::Current
                && input.range() == (0, input.text.len())
                && state
                    .browser
                    .active_tab()
                    .and_then(crate::tab::Tab::display_address)
                    .is_some_and(|url| crate::omnibox::editing_address(url) == input.text)));
    let suggestions = if initial {
        &[][..]
    } else {
        suggestions.as_ref()
    };
    let bounds = cx.window_layout("toolbar-address-bar");
    let hangs = bounds.is_some() && (!suggestions.is_empty() || state.address_error.is_some());
    let prefix = leading(state, theme, reduced).or_else(|| {
        horizontal.then(|| {
            let glyph = suggestions
                .first()
                .filter(|entry| {
                    matches!(
                        entry.action,
                        crate::omnibox::Action::SwitchTab(_)
                            | crate::omnibox::Action::Navigate(_)
                            | crate::omnibox::Action::VisitRecent(_)
                    )
                })
                .map_or_else(
                    || elaris_ui::icon(&crate::ui::icons::SEARCH, theme::ICON).color(theme.icon),
                    |entry| super::results::glyph_for(state, entry, theme),
                );
            el().key("address-leading-icon")
                .size(theme::ICON, theme::ICON)
                .center()
                .child(glyph)
        })
    });
    bar = bar
        .fill(if horizontal && !hangs && !state.compact_tabs() {
            field
        } else {
            theme.overlay_panel
        })
        // The focus ring sits outside the field, so it never moves what's inside.
        .outline(
            if hangs {
                0.0
            } else {
                theme::OMNIBOX_FOCUS_BORDER_WIDTH
            },
            0.0,
            if horizontal {
                theme.text_muted
            } else {
                theme.focus
            },
        )
        .corners(if hangs {
            [radius, radius, 0.0, 0.0]
        } else {
            [radius; 4]
        })
        .children(prefix)
        .child(editor(state, suggestions, theme));
    overlays.push(dismiss_layer());
    if let Some(bounds) = bounds.filter(|_| hangs) {
        overlays.push(suggestions_panel(state, cx, theme, suggestions, bounds));
    }
    bar
}

/// The idle bar: the page's address and the controls that sit in it.
fn launcher(bar: El, state: &AppState, theme: &Theme, reduced: bool, overlays: &mut Vec<El>) -> El {
    let tab = state.browser.active_tab();
    let address = tab.and_then(crate::tab::Tab::display_address);
    let label = address
        .map(crate::omnibox::compact_address)
        .unwrap_or("Search or type a URL".into());
    let zoom = sidebar::header::zoom_indicator(state, theme, overlays);
    let activity = tab
        .map(|tab| permission_prompt::address_indicators(tab, theme))
        .unwrap_or_default();
    let launcher = row()
        .key("omnibox-launcher")
        .w(0.0)
        .min_w(0.0)
        .grow(1.0)
        .h_full()
        .center_y();
    let bar = bar
        .role("button")
        .label("Search or type a URL")
        .help(state.status().or(address).unwrap_or("Search or type a URL"))
        .focusable(true)
        .command_hint(crate::shortcuts::Shortcut::FocusOmnibox)
        .press_scale(if reduced || state.horizontal_bar() {
            1.0
        } else {
            theme::PRESS_SCALE
        })
        .on_press_tx(app::open_from_launcher);
    let bar = if state.horizontal_bar() {
        bar.press_on_down()
    } else {
        bar
    };
    let title = text(label)
        .font(type_::BODY)
        .color(if address.is_some() {
            theme.text
        } else {
            theme.text_muted
        })
        .single_line()
        .truncate();
    let compact = state.compact_toolbar();
    // Keep one label and one font as the glass resizes. Only the buttons come and go.
    let compact_launcher = |launcher: El, title: El| {
        launcher
            .center()
            .child(title.key("compact-address").font(type_::LABEL).min_w(0.0))
    };
    let bar = if compact && viewport::toolbar_shrunk(state) {
        bar.child(compact_launcher(launcher, title))
    } else if compact {
        let controls = |key: &'static str| {
            row()
                .key(key)
                .center_y()
                .transition(theme::toolbar_content_swap(reduced))
        };
        let nav = |item| sidebar::header::navigation_button(state, theme, item);
        let star = bookmarks::star(state, theme, overlays);
        let actions = sidebar::address_actions(
            state,
            theme,
            reduced,
            state.sidebar.compact_bar_hovered,
            star,
        );
        // Balance the actual control widths, including the variable-width zoom label.
        let width = |key| elaris_ui::memo::layout_size(key).map_or(0.0, |size| size[0]);
        let balance = width("toolbar-actions") - width("toolbar-navigation");
        bar.child(
            controls("toolbar-navigation")
                .child(nav(ToolbarItem::Back))
                .child(nav(ToolbarItem::Forward)),
        )
        .child(
            compact_launcher(launcher, title)
                .pl(balance.max(0.0))
                .pr((-balance).max(0.0))
                .children(activity),
        )
        .child(
            // Hover-revealed buttons come first: the row grows leftwards, so translate, zoom and
            // reload don't move under the pointer. All but reload can leave, so they ride the row's
            // trailing edge and fade where they were instead of jumping as the row narrows.
            controls("toolbar-actions")
                .children(
                    actions
                        .into_iter()
                        .chain(translate::button(state, theme, overlays))
                        .chain(zoom.map(|chip| chip.mx(theme::NAV_GAP)))
                        .map(El::ride_trailing),
                )
                .child(nav(ToolbarItem::Reload)),
        )
    } else {
        let translate = translate::button(state, theme, overlays);
        let star = bookmarks::star(state, theme, overlays);
        // Standing in for the sidebar's launcher, the toolbar keeps its copy button.
        let copy_link = address
            .filter(|_| !state.horizontal_tabs())
            .map(|url| sidebar::copy_link(state, url, theme, reduced));
        bar.children(tab.map(|_| {
            let button = sidebar::site_controls(theme, theme::CLOSE_BUTTON).press_scale(1.0);
            if state.horizontal_bar() {
                button
                    .radius(theme::HORIZONTAL_CONTROL_RADIUS)
                    .continuous_corners()
            } else {
                button
            }
        }))
        .child(
            launcher
                .child(title.grow(1.0))
                .children(activity)
                .children(translate)
                .children(star)
                .children(crate::ui::toolbar::address_pins(state, theme))
                .children(copy_link)
                .children(zoom.map(|chip| chip.ml(theme::NAV_GAP))),
        )
    };
    let radius = if compact && viewport::toolbar_shrunk(state) {
        theme::COMPACT_PILL_HEIGHT / 2.0
    } else if compact {
        state.chrome_radius()
    } else {
        field_radius(state)
    };
    bar.children(
        tab.and_then(|tab| loading_bar::loading_bar("address", tab, radius, theme, reduced)),
    )
}

fn field_radius(state: &AppState) -> f32 {
    if state.horizontal_bar() {
        theme::HORIZONTAL_TAB_RADIUS
    } else {
        theme::TOOLBAR_FIELD_RADIUS
    }
}

/// A press outside the field closes the omnibox.
fn dismiss_layer() -> El {
    el().key("address-results-dismiss")
        .absolute(0.0, theme::HEADER_HEIGHT)
        .w_full()
        .h_full()
        .a11y_hidden()
        .on_press_tx(|state: &mut AppState, tx| {
            state.omnibox.close();
            tx.focus(viewport::focus_key(&state.browser), false);
        })
}

/// The suggestions, flush under the field and as wide as it, sharing its surface and border.
fn suggestions_panel(
    state: &AppState,
    cx: &Cx<AppState>,
    theme: &Theme,
    suggestions: &[Suggestion],
    [x, y, width, height]: [f32; 4],
) -> El {
    // Flush with the field, which has no border while the suggestions hang from it.
    let top = y + height;
    let available = (cx.window_size().1 - top).min(theme::OMNIBOX_MAX_HEIGHT);
    let radius = if state.horizontal_bar() {
        theme::HORIZONTAL_TAB_RADIUS + theme::TOOLBAR_RESULTS_PADDING
    } else {
        DROPDOWN_RADIUS
    };
    let panel = col()
        .key("address-suggestions")
        .absolute(x, top)
        .w(width)
        .padding(theme::TOOLBAR_RESULTS_PADDING)
        .corners([0.0, 0.0, radius, radius])
        .continuous_corners()
        .fill(theme.overlay_panel)
        .preserve_focus_on_press(true)
        .transition(Transition::none())
        .child(results(
            state,
            suggestions,
            theme,
            available - 2.0 * theme::TOOLBAR_RESULTS_PADDING,
        ));
    let panel = if state.horizontal_bar() {
        panel
    } else {
        panel.shadow(
            theme::OMNIBOX_SHADOW_Y,
            theme::OMNIBOX_SHADOW_BLUR,
            theme.overlay_shadow,
        )
    };
    match &state.address_error {
        Some(error) => panel.child(
            text(error)
                .font(type_::LABEL)
                .color(theme.text_muted)
                .px(theme::ROW_PADDING),
        ),
        None => panel,
    }
}
