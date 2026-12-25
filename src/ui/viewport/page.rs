// SPDX-License-Identifier: GPL-3.0-only

//! The page surface: the web page element with its pointer, wheel and key handlers, hover link, and swipe arrow.
use crate::platform::haptics::{self, Haptic};

use super::input::{mouse_kind, page_key};
use super::panes::pane_key;
use crate::app::AppState;
use crate::browser::swipe::{Direction, SwipeView};
use crate::ui::icons;
use crate::ui::theme::{self, Theme};
use elaris::engine_api::{FileDragStage, MouseKind};
use elaris_ui::{Anim, El, Phase, PointerButton, Spring, SpringPair, Transition, el, icon};

/// The round arrow a history swipe pulls in from the page's edge. It follows the fingers while a
/// ring fills around it, pops and fills with the accent once releasing will navigate, and
/// stretches a little further past that. A release carries it on into the page or sends it back
/// out past the edge.
///
/// It lives in a layer of its own so that it leaves by its own transition, not the page's
/// `child_exit`.
fn swipe_layer(swipe: Option<SwipeView>, theme: &Theme, reduced_motion: bool) -> El {
    el().key("swipe-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden()
        .children(swipe.map(|swipe| swipe_glow(swipe, theme, reduced_motion)))
        .children(swipe.map(|swipe| swipe_indicator(swipe, theme, reduced_motion)))
}

/// `Some(0.0)` for the side a swipe pulls from, as `(left, right)`.
fn swipe_edge(direction: Direction) -> (Option<f32>, Option<f32>) {
    match direction {
        Direction::Back => (Some(0.0), None),
        Direction::Forward => (None, Some(0.0)),
    }
}

fn swipe_glow(swipe: SwipeView, theme: &Theme, reduced_motion: bool) -> El {
    let (left, right) = swipe_edge(swipe.direction);
    let light = if swipe.armed {
        1.0
    } else {
        theme::SWIPE_GLOW_REST * swipe.progress
    };
    el().key("swipe-glow")
        .pin(left, Some(0.0), right, Some(0.0))
        .w(theme::SWIPE_GLOW_WIDTH)
        .radial_gradient(
            [if left.is_some() { 0.0 } else { 1.0 }, 0.5],
            [theme::SWIPE_GLOW_WIDTH, theme::SWIPE_GLOW_HEIGHT],
            [
                (0.0, theme.accent.alpha(theme::SWIPE_GLOW_ALPHA)),
                (1.0, theme.accent.alpha(0.0)),
            ],
        )
        .opacity(light)
        .opacity_motion(if reduced_motion {
            Anim::INSTANT
        } else {
            theme::SWIPE_INDICATOR_FILL
        })
        .transition(if reduced_motion {
            Transition::none()
        } else {
            Transition::opacity()
        })
}

fn swipe_indicator(swipe: SwipeView, theme: &Theme, reduced_motion: bool) -> El {
    let size = theme::SWIPE_INDICATOR;
    let radius = size / 2.0;
    let ring = theme::SWIPE_INDICATOR_RING;
    let (left, right) = swipe_edge(swipe.direction);
    // `inward` points from the edge into the page.
    let (inward, glyph) = match swipe.direction {
        Direction::Back => (1.0, &icons::BACK),
        Direction::Forward => (-1.0, &icons::FORWARD),
    };
    // From fully hidden past the edge to resting just inside it: quick to show, then heavier.
    let eased = 1.0 - (1.0 - swipe.progress).powi(2);
    let inset = -size
        + (size + theme::SWIPE_INDICATOR_INSET) * eased
        + theme::SWIPE_INDICATOR_STRETCH * swipe.overpull;
    let scale = if swipe.armed || reduced_motion {
        1.0
    } else {
        let start = theme::SWIPE_INDICATOR_START_SCALE;
        start + (theme::SWIPE_INDICATOR_REST_SCALE - start) * eased
    };
    let (pop, fill) = if reduced_motion {
        (Anim::INSTANT, Anim::INSTANT)
    } else {
        (
            Anim::from(theme::SWIPE_INDICATOR_POP),
            theme::SWIPE_INDICATOR_FILL,
        )
    };
    let exit = if reduced_motion {
        Transition::none()
    } else if swipe.armed {
        Transition::offset(inward * theme::SWIPE_INDICATOR_CARRY, 0.0)
            .combined(Transition::scale(1.1))
            .springs(SpringPair::new(Spring::NONE, theme::SWIPE_INDICATOR_COMMIT))
    } else {
        Transition::offset(-inward * (size + inset), 0.0)
            .fade_last(0.5)
            .springs(SpringPair::new(Spring::NONE, theme::SWIPE_INDICATOR_CANCEL))
    };
    let layer = || el().absolute(0.0, 0.0).size(size, size).radius(radius);
    let sweep = (swipe.progress > 0.0 && !swipe.armed).then(|| {
        layer()
            .key("swipe-indicator-ring")
            .transition(Transition::none())
            .conic_gradient(
                [0.5, 0.5],
                0.0,
                [
                    (0.0, theme.accent),
                    (swipe.progress, theme.accent),
                    ((swipe.progress + 0.002).min(1.0), theme.accent.alpha(0.0)),
                    (1.0, theme.accent.alpha(0.0)),
                ],
            )
            .cutout_circle([radius, radius], radius - ring, radius - ring)
    });
    let min = theme::SWIPE_INDICATOR_MIN_OPACITY;
    // A full-height track keeps the circle centred vertically on the page.
    el().key("swipe-indicator")
        .pin(left, Some(0.0), right, Some(0.0))
        .w(size)
        .center()
        .offset(inward * inset, 0.0)
        .offset_motion(Anim::INSTANT)
        .transition(exit)
        .child(
            el().key("swipe-indicator-disc")
                .size(size, size)
                .radius(radius)
                .fill(theme.overlay_panel)
                .scale(scale)
                .scale_motion(pop)
                .border(1.0, theme.overlay_border)
                .shadow(4.0, 16.0, theme.overlay_shadow)
                .opacity(min + (1.0 - min) * eased)
                .opacity_motion(Anim::INSTANT)
                .children(sweep)
                .child(
                    layer()
                        .key("swipe-indicator-fill")
                        .fill(theme.accent)
                        .opacity(if swipe.armed { 1.0 } else { 0.0 })
                        .opacity_motion(fill),
                )
                .child(layer().key("swipe-indicator-arrow").center().child(
                    icon(glyph, theme::SWIPE_INDICATOR_ICON).color(if swipe.armed {
                        theme.page
                    } else {
                        theme.icon
                    }),
                )),
        )
}

pub(in crate::ui) fn page_hover(page: El, tab: &crate::tab::Tab, theme: &Theme) -> El {
    use elaris_ui::tok::{radius, space, type_};

    let page = page.cursor(tab.page_cursor).help(tab.tooltip.as_str());
    if tab.hovered_link.is_empty() {
        return page;
    }
    let mut bubble = elaris_ui::row().key("page-hovered-link");
    if tab.hovered_link_right {
        bubble = bubble.justify_end();
    }
    page.child(
        bubble
            .pin(Some(space::S2), None, Some(space::S2), Some(space::S2))
            .inert()
            .a11y_hidden()
            .child(
                elaris_ui::text(tab.hovered_link.as_str())
                    .min_w(0.0)
                    .truncate()
                    .font(type_::LABEL)
                    .color(theme.text)
                    .fill(theme.overlay_panel)
                    .radius(radius::SM)
                    .px(space::S2)
                    .py(space::S1)
                    .help(tab.hovered_link.as_str()),
            ),
    )
}

fn element_picker(state: &AppState, theme: &Theme) -> El {
    use elaris_ui::{col, row, text, tok::type_};
    use elaris_ui_kit::{Button, ButtonVariant};
    let above = state.picker_above();
    let panel = col()
        .pin(
            Some(theme::ROW_PADDING),
            above.then_some(theme::ROW_PADDING),
            None,
            (!above).then_some(theme::ROW_PADDING),
        )
        .fill(theme.overlay_panel)
        .border(1.0, theme.overlay_border)
        .radius(theme::FIELD_RADIUS)
        .padding(theme::ROW_PADDING)
        .gap(theme::TAB_GAP);
    let Some(review) = state.element_review() else {
        return panel.key("shields-picker-hint").inert().child(
            text("Click to select · Esc to cancel")
                .font(type_::LABEL)
                .color(theme.text),
        );
    };
    let index = review.index;
    let count = review.choices.len();
    let rule = &review.choices[index];
    let (host, selector) = rule.split_once("##").unwrap_or_default();
    let restoring = review.restoring;
    let title = if restoring {
        format!("Hidden on {host} · {} of {count}", index + 1)
    } else {
        format!("Block this element on {host}?")
    };
    let kit = theme.kit(theme.overlay_panel);
    let pending = state.custom_filter_validation.is_pending();
    let mut panel = panel
        .key("shields-picker-review")
        .w(280.0)
        .gap(theme::ROW_PADDING)
        .child(
            text(title)
                .font(type_::LABEL)
                .color(theme.text)
                .single_line()
                .truncate_middle(),
        )
        .child(
            text(selector.to_owned())
                .font(type_::BODY)
                .color(theme.text_muted)
                .single_line()
                .truncate_middle()
                .help(rule.clone()),
        );
    if count > 1 {
        let step = |label: &'static str, to: usize| {
            Button::new(label)
                .variant(ButtonVariant::Neutral)
                .disabled(pending || to >= count)
                .on_press(move |state: &mut AppState| state.select_element(to))
                .build(&kit)
        };
        panel = panel.child(
            row()
                .gap(theme::TAB_GAP)
                .child(step(
                    if restoring { "Previous" } else { "Smaller" },
                    index.wrapping_sub(1),
                ))
                .child(step(if restoring { "Next" } else { "Larger" }, index + 1)),
        );
    }
    if let Some(error) = &state.content_blocking_error {
        panel = panel.child(
            text(error.clone())
                .font(type_::LABEL)
                .color(theme.text)
                .single_line()
                .truncate()
                .help(error.clone()),
        );
    }
    panel.child(
        row()
            .w_full()
            .gap(theme::TAB_GAP)
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Neutral)
                    .on_press(AppState::cancel_shields_picker)
                    .build(&kit),
            )
            .child(el().grow(1.0))
            .child(
                Button::new(if pending {
                    "Checking…"
                } else if restoring {
                    "Restore"
                } else {
                    "Block"
                })
                .variant(ButtonVariant::Submit)
                .disabled(pending)
                .on_press_tx(AppState::save_custom_content_blocker_rules)
                .build(&kit)
                .key("shields-picker-confirm"),
            ),
    )
}

/// The interactive page content above the pane's backing surface.
pub(super) fn page(
    state: &AppState,
    cx: &mut elaris_ui::Cx<AppState>,
    theme: &Theme,
    overlays: &mut Vec<El>,
    reduced_motion: bool,
    side: usize,
) -> El {
    let mut page = el().key(pane_key(side));
    let id = state.browser.visible_tabs()[side];
    let focused = state.browser.focused_side() == side;
    let mut internal = false;
    if let Some(tab) = id.and_then(|id| state.browser.tab(id)) {
        if tab.page_covered {
            return page.w_full().h_full().inert().a11y_hidden();
        }
        if state.picking_element(tab.id()) {
            let id = tab.id();
            return page
                .w_full()
                .h_full()
                .on_screen_layout_tx(move |state: &mut AppState, rect, tx| {
                    state.browser.layout_page_origin(Some(side), rect);
                    tx.live_only();
                })
                .focusable(true)
                .no_focus_ring()
                .cursor(if state.element_review().is_some() {
                    elaris_ui::Cursor::Default
                } else {
                    elaris_ui::Cursor::Crosshair
                })
                .on_pointer_move_local(move |state: &mut AppState, pointer, tx| {
                    state.preview_element(id, [pointer.x, pointer.y]);
                    tx.live_only();
                })
                .label("Pick an element to hide. Press Escape to cancel.")
                .on_key(|state: &mut AppState, event, _| {
                    if event.key == elaris_ui::Key::Escape {
                        state.cancel_shields_picker();
                        return true;
                    }
                    false
                })
                .on_secondary_press_local(|state: &mut AppState, _, _| {
                    state.cancel_shields_picker()
                })
                .on_press_tx(move |state: &mut AppState, tx| {
                    if let Some(p) = tx.press_point() {
                        state.pick_shields_element(id, [p.x, p.y]);
                    }
                })
                .child(element_picker(state, theme));
        }
        if let Some(route) = &tab.internal {
            internal = true;
            let (content, region) =
                crate::ui::internal::view(state, cx, route, theme, overlays, reduced_motion, side);
            page = page.child(content);
            // Focus is on this pane or in the page's search field, and the region that scrolls
            // lies inside the one and beside the other.
            if let Some(region) = region {
                page = page.keys_scroll(region);
            }
        }
        if focused
            && !internal
            && !state.omnibox.open
            && !state.page_menu.open()
            && state.browser.page_focused()
            && let Some(rect) = tab.ime_caret
        {
            let [x, y, w, h] = rect.map(|v| v as f32 / state.browser.scale());
            page = page.child(
                el().key("page-ime-caret")
                    .absolute(x, y)
                    .size(w.max(1.0), h.max(1.0))
                    .ime_cursor(),
            );
        }
        if !internal {
            page = page_hover(page, tab, theme);
        }
        if let Some(crash) = super::crash::crash_page(tab, theme) {
            page = page.child(crash);
        }
        if !internal {
            let swipe = state.browser.swipe().filter(|swipe| swipe.tab == tab.id());
            page = page.child(swipe_layer(swipe, theme, reduced_motion));
        }
    } else {
        internal = true;
        page = page.child(crate::ui::internal::blank_page());
    }
    page = page.children(super::arrange::grip(
        state,
        theme,
        side,
        reduced_motion,
        overlays,
    ));
    page = page.child_exit(if reduced_motion {
        elaris_ui::Transition::none()
    } else {
        elaris_ui::Transition::opacity()
    });
    let mut page = page.w_full().h_full();
    if !internal && let Some(tree) = id.and_then(|id| state.browser.accessibility_tree(id)) {
        page = page.accessibility_graft(tree);
    }
    page = page
        .on_screen_layout_tx(move |state: &mut AppState, rect, tx| {
            state.browser.layout_page_origin(Some(side), rect);
            tx.live_only();
        })
        .focusable(true)
        .no_focus_ring()
        .label("Web page")
        .pointer_buttons([
            PointerButton::Middle,
            PointerButton::Back,
            PointerButton::Forward,
        ])
        .on_secondary_press_local(move |state: &mut AppState, p, tx| {
            let Some(id) = id else { return };
            state.activate(id);
            state.dismiss_find();
            tx.focus(pane_key(side), false);
            state.dismiss_page_menu();
            if internal {
                state.page_menu.open_internal(id, p.window());
                return;
            }
            state.page_menu.anchor = Some((id, p.window()));
            state.page_menu.point_in_page = [p.x, p.y];
            for kind in [MouseKind::Down, MouseKind::Up] {
                state.browser.drag_pointer(
                    kind,
                    [p.x, p.y],
                    PointerButton::Secondary,
                    tx.mods(),
                    1,
                );
            }
        })
        .on_drag(move |state: &mut AppState, drag, tx| {
            if drag.phase == Phase::Down {
                if let Some(id) = id
                    && state.browser.active_tab().map(crate::tab::Tab::id) != Some(id)
                {
                    state.activate(id);
                }
                tx.focus(pane_key(side), false);
            }
            // Ladybird paints a selection as it grows. A press can move focus between panes, and
            // a release can open Peek.
            if drag.phase == Phase::Move && !internal {
                tx.live_only();
            }
            // A mouse's back and forward buttons reach the page like any other, and Ladybird
            // traverses history on their release unless the page cancels it.
            if !internal {
                state.browser.drag_pointer(
                    mouse_kind(drag.phase, drag.cancelled()),
                    [drag.x, drag.y],
                    tx.button(),
                    tx.mods(),
                    drag.clicks,
                );
            }
        })
        .on_pointer_move_local(move |state: &mut AppState, pointer, tx| {
            let mut changed = super::arrange::track_grip(state, side, Some(pointer.y));
            if let Some(id) = id.filter(|_| !internal) {
                state
                    .browser
                    .hover_page(id, MouseKind::Move, [pointer.x, pointer.y], tx.mods());
                changed |= state.browser.tab_mut(id).is_some_and(|tab| {
                    tab.dodge_hovered_link([pointer.x, pointer.y], [pointer.w, pointer.h])
                });
            }
            // The pointer over the page has left the floating toolbar.
            changed |= super::toolbar::hovered(state, false, tx);
            if !changed {
                tx.live_only();
            }
        })
        .on_hover_change(move |state: &mut AppState, inside, tx| {
            if !inside {
                super::arrange::track_grip(state, side, None);
            }
            if let Some(id) = id.filter(|_| !inside && !internal) {
                state
                    .browser
                    .hover_page(id, MouseKind::Leave, [0.0; 2], tx.mods());
            }
        })
        .on_wheel(move |state: &mut AppState, wheel, tx| {
            if let Some(id) = id.filter(|_| !internal) {
                // Ladybird paints the scroll. Only an existing history swipe can move
                // or dismiss the arrow here, and a floating toolbar changing shape.
                // Starting a swipe happens on the engine reply.
                let folded = wheel.dy.abs() > wheel.dx.abs()
                    && super::toolbar::scrolled(state, id, wheel.dy, tx);
                if !folded && state.browser.swipe().is_none() {
                    tx.live_only();
                }
                if state.browser.wheel_page(id, wheel) {
                    haptics::play(Haptic::Snap);
                }
                true
            } else {
                false
            }
        })
        .on_magnify(move |state: &mut AppState, magnify, tx| {
            if let Some(id) = id.filter(|_| !internal) {
                // Ctrl + wheel is page zoom, as Ctrl + and Ctrl - are: kept for the site and
                // across navigations. A trackpad pinch magnifies the page's own viewport.
                if magnify.wheel {
                    // It focuses its pane, as a press does: the zoom shows only for the focused
                    // tab, and notches turned over another pane don't count toward this one.
                    if state.browser.active_tab().map(crate::tab::Tab::id) != Some(id) {
                        state.activate(id);
                        tx.focus(pane_key(side), false);
                    }
                    if let Some(step) = state.browser.wheel_zoom_step(magnify) {
                        state.change_page_zoom(id, step);
                    }
                } else {
                    tx.live_only();
                    state.browser.pinch_page(id, magnify, tx.mods());
                }
                true
            } else {
                false
            }
        })
        // Files dragged in from another app reach the page as Ladybird's drag events.
        .on_drop_hover(move |state: &mut AppState, over, tx| {
            let Some(id) = id.filter(|_| !internal) else {
                return;
            };
            if over {
                let point = tx.drop_point().map_or([0.0; 2], |p| [p.x, p.y]);
                let paths = tx.drag_paths().unwrap_or_default().to_vec();
                state
                    .browser
                    .file_drag_page(id, FileDragStage::Start, point, tx.mods(), paths);
            } else {
                state.browser.file_drag_page(
                    id,
                    FileDragStage::End,
                    [0.0; 2],
                    tx.mods(),
                    Vec::new(),
                );
            }
        })
        .on_drop_move(move |state: &mut AppState, pointer, tx| {
            if let Some(id) = id.filter(|_| !internal) {
                let point = [pointer.x, pointer.y];
                state
                    .browser
                    .file_drag_page(id, FileDragStage::Move, point, tx.mods(), Vec::new());
            }
        })
        .on_drop_files(move |state: &mut AppState, files, tx| {
            if let Some(id) = id.filter(|_| !internal) {
                let point = tx.drop_point().map_or([0.0; 2], |p| [p.x, p.y]);
                state.browser.file_drag_page(
                    id,
                    FileDragStage::Drop,
                    point,
                    tx.mods(),
                    files.to_vec(),
                );
            }
        })
        .on_key(move |state: &mut AppState, key, tx| {
            if state.browser.focused_side() == side {
                page_key(state, key, tx)
            } else {
                false
            }
        })
        .on_key_up(move |state: &mut AppState, key, tx| {
            tx.live_only();
            state.browser.focused_side() == side
                && !internal
                && state.browser.key(key, false, false, tx.physical_key())
        });

    #[cfg(not(feature = "ladybird-bridge"))]
    let page = page.children((!internal).then(|| ui_only_badge(theme)));

    page
}

#[cfg(not(feature = "ladybird-bridge"))]
fn ui_only_badge(theme: &Theme) -> El {
    use elaris_ui::tok::type_;
    use elaris_ui::{row, text};

    row()
        .key("ui-only-mode")
        .inert()
        .pin(
            None,
            None,
            Some(theme::VIEWPORT_BADGE_INSET),
            Some(theme::VIEWPORT_BADGE_INSET),
        )
        .px(theme::ROW_PADDING)
        .py(theme::TAB_GAP)
        .radius(theme::FIELD_RADIUS)
        .fill(theme.overlay_panel)
        .border(theme::OMNIBOX_BORDER_WIDTH, theme.overlay_border)
        .child(
            text("UI Only Mode")
                .font(type_::LABEL)
                .color(theme.text_muted),
        )
}

fn frame_layer(key: &'static str) -> El {
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .transition(elaris_ui::Transition::none())
}

pub(super) fn pixel_layer() -> El {
    frame_layer("page-pixels-surface")
}

/// Shows the page's frames in `pane`: Rune's GPU samples Ladybird's own surface where it can,
/// and otherwise the engine copies each frame into pixels.
pub(in crate::ui) fn page_surface(pane: El, surface: &crate::engine::Surface) -> El {
    // Keep the surface directly under the interactive pane; the pane supplies the Rune clip,
    // while a hosted CALayerHost receives its mask above.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(gpu) = surface.gpu.as_ref().filter(|gpu| !gpu.shows_bitmap()) {
        return pane.child(
            frame_layer("page-native-surface")
                .native_surface(gpu.native(), elaris_ui::SurfaceFit::Fill),
        );
    }
    pane.child(pixel_layer().pixels(&surface.pixels))
}

#[test]
fn page_wheels_reach_the_engine_without_rebuilding_chrome() {
    use crate::engine::{Command, Engine, ViewCommand};
    use elaris_ui::{Env, Runtime};
    use std::cell::Cell;

    thread_local! {
        static BUILDS: Cell<usize> = const { Cell::new(0) };
    }
    let mut state = AppState::new(Some("scroll.example"));
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    let mut window = Runtime::new(
        state,
        |state, cx| {
            BUILDS.set(BUILDS.get() + 1);
            crate::ui::view(state, cx)
        },
        (1080.0, 720.0),
        Env::default(),
    );
    window.check_live_only(false);
    window.frame(0.0);
    window.frame(0.016);
    BUILDS.set(0);
    for i in 2..12 {
        window.wheel_event(elaris_ui::WheelEvent::new(0.0, 12.0).at(640.0, 360.0));
        window.frame(f64::from(i) * 0.016);
    }
    let wheels = fake.commands.try_iter().filter(|command| {
        matches!(command, Command::View(_, ViewCommand::Mouse(event)) if event.kind == MouseKind::Wheel)
    });
    assert_eq!(wheels.count(), 10);
    assert_eq!(BUILDS.get(), 0);
}
