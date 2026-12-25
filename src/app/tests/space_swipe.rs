// SPDX-License-Identifier: GPL-3.0-only

//! A two-finger swipe across the sidebar pages between spaces, through the real window.

use elaris_ui::{Env, GesturePhase, Runtime, WheelEvent};

use elaris_session::spaces::SpaceId;

use super::*;

/// A window with two spaces, the first on screen, laid out.
fn window() -> Runtime<AppState> {
    let mut state = AppState::new(Some("elaris://newtab"));
    state.settings.glass_enabled = false;
    let second = state.browser.create_space("Work", None, None).unwrap();
    // Enough tabs for the list to scroll, which is when it contends for the gesture.
    for _ in 0..40 {
        state.browser.open_tab("elaris://history").unwrap();
    }
    state.browser.focus_space(state.browser.spaces().first());
    let _ = second;
    let mut window = Runtime::new(state, crate::ui::view, (1080.0, 720.0), Env::default());
    for _ in 0..10 {
        window.frame(0.016);
    }
    window
}

#[test]
fn pressing_a_space_moves_the_whole_glass_pill() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    let [x, y, w, h] = window
        .presented(&format!("space-tab-{}", second.raw()))
        .unwrap()
        .0;
    let width = |window: &mut Runtime<AppState>| {
        window
            .capture_subtree_pixels("space-pill")
            .unwrap()
            .size()
            .0
    };
    let rest = width(&mut window);
    window.pointer_move(x + w / 2.0, y + h / 2.0);
    window.pointer_down(x + w / 2.0, y + h / 2.0);
    for _ in 0..12 {
        window.frame(0.016);
    }
    let pressed = width(&mut window);
    assert!(pressed > rest, "{pressed} vs {rest}");
    assert!(window.state.press_ripples.is_empty());
    for _ in 0..30 {
        window.frame(0.016);
    }
    assert!(width(&mut window) > rest);
    window.pointer_up(x + w / 2.0, y + h / 2.0);
    for _ in 0..60 {
        window.frame(0.016);
    }
    assert_eq!(width(&mut window), rest);
    assert_eq!(window.state.browser.active_space(), second);
}

fn pad(dx: f32, dy: f32, phase: GesturePhase) -> WheelEvent {
    WheelEvent::new(dx, dy)
        .phase(phase)
        .precise(true)
        .at(100.0, 300.0)
}

/// Feeds a gesture of `deltas` over the tab list, one frame apart, without lifting.
fn drag(window: &mut Runtime<AppState>, deltas: &[(f32, f32)]) {
    for (index, &(dx, dy)) in deltas.iter().enumerate() {
        let phase = if index == 0 {
            GesturePhase::Began
        } else {
            GesturePhase::Moved
        };
        window.wheel_event(pad(dx, dy, phase));
        window.frame(0.016);
    }
}

#[test]
fn a_space_preview_builds_only_enough_rows_to_fill_the_window() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.neighbour_space(1).unwrap();
    window.update(|state, _| {
        state.browser.focus_space(second);
        for _ in 0..280 {
            state.browser.open_tab("elaris://history").unwrap();
        }
        state.browser.focus_space(first);
    });
    window.frame(0.0);
    drag(&mut window, &[(-105.0, 0.0)]);
    for height in [720.0, 1680.0, 460.0] {
        window.set_viewport((1080.0, height), 1.0);
        window.frame(0.0);
        window.frame(1.0);
        window.frame(0.0);
        let preview = window.presented("space-ghost").unwrap().0;
        let rows: Vec<_> = window
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.key.as_deref().is_some_and(|key| {
                        key.strip_prefix("ghost-")
                            .is_some_and(|suffix| suffix.parse::<u64>().is_ok())
                    })
            })
            .collect();
        let limit = (height / crate::ui::theme::ROW_HEIGHT).ceil() as usize + 1;
        assert!(
            rows.len() <= limit,
            "{} rows for {height} points",
            rows.len()
        );
        assert!(
            rows.iter()
                .any(|e| e.rect[1] + e.rect[3] >= preview[1] + preview[3] - 1.0)
        );
    }
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    window.frame(1.0);
    assert_eq!(window.state.browser.active_space(), first);
}

#[test]
fn new_space_indicator_stays_put_across_the_release_threshold() {
    let mut window = window();
    window.update(|state, _| {
        let last = state.browser.spaces().all().last().unwrap().id;
        state.browser.focus_space(last);
    });
    let mut bounds = |delta: f32| {
        window.update(|state, _| {
            let pull = crate::app::space_swipe::NEW_FILL + delta;
            state
                .spaces_ui
                .set_position_for_capture(pull / state.sidebar.width);
        });
        for _ in 0..60 {
            window.frame(0.016);
        }
        window.presented("space-edge-disc").unwrap().0
    };
    let before = bounds(-0.5);
    assert_eq!(bounds(0.5), before);
    assert_eq!(bounds(-0.5), before);
}

#[test]
fn a_sideways_swipe_over_the_tab_list_follows_the_fingers() {
    let mut window = window();
    // Small first deltas, as a real trackpad begins, then a steady pull left.
    drag(
        &mut window,
        &[
            (-1.0, 0.0),
            (-2.0, 0.0),
            (-6.0, 0.0),
            (-20.0, 0.0),
            (-20.0, 0.0),
        ],
    );
    assert!(
        window.state.spaces_ui.position > 0.0,
        "position {}",
        window.state.spaces_ui.position
    );
}

/// Runs a frame per event, or as many frames without them, and returns how many times the view
/// ran and how many events said it need not.
fn view_runs(window: &mut Runtime<AppState>, events: &[WheelEvent], send: bool) -> (u64, u64) {
    // The debug check of live-only handlers commits now and then, which would count here.
    window.check_live_only(false);
    let before = (window.stats.rebuilds, window.live_only_events());
    for &event in events {
        if send {
            window.wheel_event(event);
        }
        window.frame(0.016);
    }
    let runs = (
        window.stats.rebuilds - before.0,
        window.live_only_events() - before.1,
    );
    window.check_live_only(true);
    runs
}

/// Fingers resting on the trackpad jitter without showing a direction.
#[test]
fn an_undecided_gesture_runs_no_view() {
    let events: Vec<_> = (0..12)
        .map(|index| match index {
            0 => pad(-0.5, 0.0, GesturePhase::Began),
            _ if index % 2 == 0 => pad(-0.5, 0.0, GesturePhase::Moved),
            _ => pad(0.5, 0.0, GesturePhase::Moved),
        })
        .collect();
    let (idle, idle_skips) = view_runs(&mut window(), &events, false);
    let mut window = window();
    let (runs, skips) = view_runs(&mut window, &events, true);
    assert_eq!(runs, idle, "view runs for {} events", events.len());
    assert_eq!(skips - idle_skips, events.len() as u64);

    // The sidebar still holds the gesture once it turns sideways.
    window.wheel_event(pad(-20.0, 0.0, GesturePhase::Moved));
    window.frame(0.016);
    assert!(window.state.spaces_ui.position > 0.0);
}

#[test]
fn momentum_after_a_swipe_runs_no_view_and_settles_the_same() {
    let events = [pad(-6.0, 0.0, GesturePhase::Moved).momentum(true); 20];
    let coast = |send: bool| {
        let mut window = window();
        let first = window.state.browser.active_space();
        let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
        let travel = window.state.sidebar.width * 1.2;
        drag(&mut window, &[(-travel, 0.0)]);
        window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
        window.frame(0.016);
        assert_eq!(window.state.browser.active_space(), second);
        let mut path = Vec::new();
        let (mut runs, mut skips) = (0, 0);
        for event in &events {
            let counts = view_runs(&mut window, std::slice::from_ref(event), send);
            runs += counts.0;
            skips += counts.1;
            path.push(page_x(&window, second).unwrap());
        }
        (runs, skips, path)
    };
    let (idle, idle_skips, settled) = coast(false);
    let (runs, skips, path) = coast(true);
    assert_eq!(runs, idle, "view runs for {} events", events.len());
    assert_eq!(skips - idle_skips, events.len() as u64);
    assert!(
        path.iter().zip(&settled).all(|(a, b)| (a - b).abs() < 0.5),
        "{path:?} vs {settled:?}"
    );
}

#[test]
fn a_swipe_released_past_half_a_page_switches_space() {
    let mut window = window();
    let first = window.state.browser.active_space();
    // One sample has no flick velocity. At half-speed tracking, this moves the page 60%.
    let travel = window.state.sidebar.width * 1.2;
    drag(&mut window, &[(-travel, 0.0)]);
    assert!(window.state.spaces_ui.position > 0.5);
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    for _ in 0..30 {
        window.frame(0.016);
    }
    assert_ne!(window.state.browser.active_space(), first);
    assert_eq!(window.state.spaces_ui.position, 0.0);
}

#[test]
fn a_vertical_gesture_still_scrolls_the_tab_list() {
    let mut window = window();
    drag(&mut window, &[(0.0, -3.0), (0.0, -10.0), (0.0, -10.0)]);
    assert_eq!(window.state.spaces_ui.position, 0.0);
}

#[test]
fn a_swipe_that_starts_a_little_vertical_still_pages() {
    let mut window = window();
    // Fingers rarely land square: the first deltas lean down before the pull sideways takes over.
    drag(
        &mut window,
        &[
            (-0.5, 1.0),
            (-1.0, 1.5),
            (-8.0, 1.0),
            (-20.0, 1.0),
            (-20.0, 0.5),
        ],
    );
    assert!(
        window.state.spaces_ui.position > 0.0,
        "position {}",
        window.state.spaces_ui.position
    );
}

#[test]
fn the_tab_list_moves_on_screen_with_the_swipe() {
    let mut window = window();
    let key = format!("space-page-{}", window.state.browser.active_space().raw());
    let ([before, ..], _) = window.presented(&key).expect("the tab list's page");
    drag(
        &mut window,
        &[(-1.0, 0.0), (-8.0, 0.0), (-40.0, 0.0), (-40.0, 0.0)],
    );
    for _ in 0..5 {
        window.frame(0.016);
    }
    let ([after, ..], _) = window.presented(&key).expect("the tab list's page");
    assert!(after < before - 1.0, "{before} -> {after}");
}

#[test]
fn the_bottom_row_fits_inside_the_sidebar_with_the_dock_centred() {
    let window = window();
    let ([row_x, _, row_w, _], _) = window
        .presented("sidebar-bottom-controls")
        .expect("the bottom row");
    let width = row_x + row_w;
    let ([x, _, w, _], _) = window
        .presented("sidebar-settings")
        .expect("settings button");
    let ([dock_x, _, dock_w, _], _) = window.presented("space-dock").expect("the dock");
    assert!(x + w <= width, "settings ends at {} of {width}", x + w);
    // The dock sits in the middle of the row, give or take the buttons' uneven sides.
    let off = (dock_x + dock_w / 2.0 - (row_x + row_w / 2.0)).abs();
    assert!(off < 8.0, "the dock is {off} points off centre");
}

/// Where space `id`'s page is drawn, in points from the sidebar's left edge.
fn page_x(window: &Runtime<AppState>, id: SpaceId) -> Option<f32> {
    window
        .presented(&format!("space-page-{}", id.raw()))
        .map(|(rect, _)| rect[0])
}

/// Letting go past half a page carries on from where the fingers were: the pages never jump,
/// and the new one comes to rest in place.
#[test]
fn a_release_carries_on_from_where_the_swipe_let_go() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    let home = page_x(&window, first).unwrap();
    drag(
        &mut window,
        &[(-4.0, 0.0), (-90.0, 0.0), (-90.0, 0.0), (-80.0, 0.0)],
    );
    let held = page_x(&window, second).expect("the next page is drawn while swiping");
    std::thread::sleep(std::time::Duration::from_millis(100));
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    let mut previous = held;
    let mut rest = None;
    for index in 0..60 {
        // The trackpad keeps sending the fingers' momentum after the lift.
        if index < 20 {
            window.wheel_event(pad(-6.0, 0.0, GesturePhase::Moved).momentum(true));
        }
        window.frame(0.016);
        let x = page_x(&window, second).expect("the new page stays drawn");
        assert!(
            (x - previous).abs() < 60.0,
            "frame {index}: the page jumped from {previous} to {x}"
        );
        assert!(
            x <= previous + 0.5,
            "frame {index}: it went back, {previous} -> {x}"
        );
        previous = x;
        if (x - home).abs() < 0.5 {
            rest = Some(index);
            break;
        }
    }
    assert_eq!(window.state.browser.active_space(), second);
    assert!(rest.is_some(), "it never came to rest, at {previous}");
    // The page it left is beside it, and does not vanish while it leaves.
    assert!(page_x(&window, first).is_some());
}

/// Letting go before half a page settles back without switching, as one motion.
#[test]
fn a_release_short_of_half_a_page_settles_back() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let home = page_x(&window, first).unwrap();
    drag(&mut window, &[(-4.0, 0.0), (-30.0, 0.0), (-20.0, 0.0)]);
    std::thread::sleep(std::time::Duration::from_millis(100));
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    let mut previous = page_x(&window, first).unwrap();
    for index in 0..60 {
        window.frame(0.016);
        let x = page_x(&window, first).unwrap();
        assert!(x >= previous - 0.5, "frame {index}: {previous} -> {x}");
        previous = x;
    }
    assert!((previous - home).abs() < 0.5, "it rests at {previous}");
    assert_eq!(window.state.browser.active_space(), first);
}

/// A dock click slides the old page out and the new one in, in one motion, never a jump.
#[test]
fn a_dock_click_slides_both_pages_together() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    let home = page_x(&window, first).unwrap();
    window.update(|state, tx| state.switch_space(second, tx));
    let gap = |window: &Runtime<AppState>| {
        page_x(window, second).unwrap() - page_x(window, first).unwrap()
    };
    let mut seen = vec![];
    for _ in 0..40 {
        window.frame(0.016);
        seen.push(page_x(&window, second).unwrap());
        // The pages stay a page apart: they move as one surface.
        assert!((gap(&window) - window.state.sidebar.width).abs() < 0.5);
    }
    assert!(
        seen.windows(2).all(|pair| pair[1] <= pair[0] + 0.01),
        "{seen:?}"
    );
    assert!(seen[0] > home + 20.0, "it began at once: {}", seen[0]);
    assert!((seen[39] - home).abs() < 0.5, "it ended at {}", seen[39]);
}

/// Site controls, the page's menus and an address error belong to the page that was on screen.
#[test]
fn switching_space_closes_what_the_page_left_open() {
    use crate::shortcuts::{Shortcut, dispatch};
    use crate::ui::ZoomAnchor;
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    // The other space has a page of its own, which the site controls would otherwise move to.
    window.update(|state, tx| state.switch_space(second, tx));
    window.state.browser.open_tab("elaris://history").unwrap();
    window.update(|state, tx| state.switch_space(first, tx));
    let tab = window.state.browser.active_tab().unwrap().id();
    window.update(|state, _| {
        state.site_permissions_open = true;
        state.zoom_menu = Some((tab, ZoomAnchor::AddressBar));
        state.translate_menu = Some(tab);
        state.pane_menu = Some(tab);
        state.address_error = Some("Not an address".to_owned());
    });

    // The space on screen is not a change of page.
    window.update(|state, tx| state.switch_space(first, tx));
    assert!(window.state.site_permissions_open);
    assert!(window.state.zoom_menu.is_some());

    window.update(|state, tx| dispatch(state, Shortcut::NextSpace, tx));
    let state = &window.state;
    assert_eq!(state.browser.active_space(), second);
    assert_ne!(state.browser.active_tab().unwrap().id(), tab);
    assert!(!state.site_permissions_open);
    assert_eq!(state.zoom_menu, None);
    assert_eq!(state.translate_menu, None);
    assert_eq!(state.pane_menu, None);
    assert_eq!(state.address_error, None);
}

#[test]
fn a_space_searches_with_the_engine_it_chose() {
    use elaris_core::address::SearchEngine;
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    let default = window.state.settings.search_engine;
    assert_eq!(window.state.default_search_engine(), default);
    window
        .state
        .browser
        .set_space_search_engine(second, Some(SearchEngine::Brave.config_key(&[]).to_owned()));
    // Only the space that chose it searches with it.
    assert_eq!(window.state.default_search_engine(), default);
    window.update(|state, tx| state.switch_space(second, tx));
    assert_eq!(window.state.default_search_engine(), SearchEngine::Brave);
    window.update(|state, tx| state.switch_space(first, tx));
    assert_eq!(window.state.default_search_engine(), default);
}

#[test]
fn editing_a_space_keeps_the_actions_inside_the_panel() {
    let mut window = window();
    let first = window.state.browser.active_space();
    window.update(|state, tx| state.open_space_editor(Some(first), tx));
    for _ in 0..30 {
        window.frame(0.016);
    }
    let ([left, top, width, height], _) = window.presented("space-editor").unwrap();
    assert!((left + width / 2.0 - 540.0).abs() < 0.5);
    assert!((top + height / 2.0 - 360.0).abs() < 0.5);
    for key in [
        "space-new",
        "space-move--1",
        "space-move-1",
        "space-delete",
        "space-cancel",
        "space-save",
    ] {
        let ([x, y, w, h], _) = window.presented(key).unwrap();
        assert!(x >= left && x + w <= left + width, "{key} outside panel");
        assert!(y >= top && y + h <= top + height, "{key} outside panel");
    }
}

#[test]
fn keyboard_creates_a_space_and_jumps_back_by_number() {
    use elaris_ui::{Key, KeyEvent, Mods};
    let mut window = window();
    window.on_key = Some(crate::shortcuts::on_key);
    let first = window.state.browser.active_space();
    let chord = |c| KeyEvent {
        key: Key::Command(c),
        mods: Mods {
            cmd: true,
            alt: true,
            ..Default::default()
        },
    };
    window.key(chord('n'));
    window.frame(0.016);
    assert!(window.state.making_space());
    assert!(
        window
            .elements()
            .iter()
            .any(|el| el.focused && el.key.as_deref() == Some("space-name"))
    );
    for key in [Key::Text("Reading".into()), Key::Enter] {
        window.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        window.frame(0.016);
    }
    let browser = &window.state.browser;
    assert_eq!(
        browser.spaces().get(browser.active_space()).unwrap().name,
        "Reading"
    );
    window.key(chord('1'));
    window.frame(0.016);
    assert_eq!(window.state.browser.active_space(), first);
}

#[test]
fn creating_a_space_from_the_page_keeps_its_name_and_engine() {
    let mut window = window();
    window.update(|state, tx| state.open_space_editor(None, tx));
    window.state.spaces_ui.editor.as_mut().unwrap().name = elaris_ui::TextEdit::new("Reading");
    window.state.spaces_ui.editor.as_mut().unwrap().engine = Some("brave".into());
    window.update(|state, tx| state.save_space_editor(tx));
    let spaces = window.state.browser.spaces();
    let made = spaces.get(window.state.browser.active_space()).unwrap();
    assert_eq!(made.name, "Reading");
    assert_eq!(made.search_engine.as_deref(), Some("brave"));
    assert!(window.state.spaces_ui.editor.is_none());
}

/// A trackpad sends events faster than frames: the last moves and the lift can land in one frame,
/// and the release must still settle on its spring rather than snap.
#[test]
fn a_lift_in_the_same_frame_as_the_last_moves_still_settles() {
    let mut window = window();
    let first = window.state.browser.active_space();
    let second = window.state.browser.spaces().neighbour(first, 1).unwrap();
    drag(&mut window, &[(-4.0, 0.0), (-90.0, 0.0), (-90.0, 0.0)]);
    std::thread::sleep(std::time::Duration::from_millis(100));
    window.wheel_event(pad(-30.0, 0.0, GesturePhase::Moved));
    window.wheel_event(pad(-30.0, 0.0, GesturePhase::Moved));
    window.wheel_event(pad(0.0, 0.0, GesturePhase::Ended));
    window.frame(0.016);
    let start = page_x(&window, second).unwrap();
    window.frame(0.016);
    let next = page_x(&window, second).unwrap();
    // Neither frame has landed: it is still on its way.
    assert!(start > 30.0 && next > 6.5, "snapped: {start} then {next}");
}

#[test]
fn the_creator_leaves_the_window_untinted_as_the_card_lands_in_the_dock() {
    for reduced in [false, true] {
        let mut window = window();
        window.set_system_reduced_motion(reduced);
        window.update(|state, tx| state.open_space_editor(None, tx));
        let draft = window.state.spaces_ui.editor.as_mut().unwrap();
        draft.name = elaris_ui::TextEdit::new("Reading");
        let id = window.state.browser.spaces().next_id().unwrap();
        let tint = format!("space-tint-{}", id.raw());
        let mark = format!("space-mark-{}", id.raw());
        window.frame(1.0);
        assert!(window.presented(&tint).is_none());
        let start = window.presented("space-name-row").unwrap().0;
        window.update(|state, tx| state.save_space_editor(tx));
        assert_eq!(window.state.browser.active_space(), id);
        let mut path = Vec::new();
        for _ in 0..60 {
            window.frame(0.016);
            assert!(window.presented(&tint).is_none());
            path.push(window.presented(&mark).unwrap().0[1]);
        }
        let end = *path.last().unwrap();
        if reduced {
            assert!((path[0] - end).abs() < 0.5, "{path:?}");
        } else {
            assert!(path[0] < (start[1] + end) / 2.0, "{path:?}");
            assert!(path.windows(2).all(|p| p[1] >= p[0] - 0.5), "{path:?}");
        }
    }
}

#[test]
fn new_space_modal_centres_toggles_and_discards_without_creating() {
    let mut window = window();
    window.update(|state, tx| state.open_space_editor(None, tx));
    window.frame(1.0);
    let [x, y, width, height] = window.presented("space-creator").unwrap().0;
    assert_eq!([x + width / 2.0, y + height / 2.0], [540.0, 360.0]);
    let click = |window: &mut Runtime<AppState>, key: &str| {
        let [x, y, w, h] = window.presented(key).unwrap().0;
        window.pointer_move(x + w / 2.0, y + h / 2.0);
        window.pointer_down(x + w / 2.0, y + h / 2.0);
        window.pointer_up(x + w / 2.0, y + h / 2.0);
        window.frame(1.0);
    };
    let separate = |window: &Runtime<AppState>| {
        window
            .state
            .spaces_ui
            .editor
            .as_ref()
            .unwrap()
            .separate_profile
    };
    let before = separate(&window);
    click(&mut window, "space-separate-profile");
    assert_ne!(separate(&window), before);
    click(&mut window, "space-cancel");
    assert!(!window.state.making_space());
    assert_eq!(window.state.browser.spaces().len(), 2);
}

#[test]
fn space_modal_dismisses_the_dropdown_before_the_editor() {
    let mut window = window();
    let first = window.state.browser.active_space();
    window.update(|state, tx| state.open_space_editor(Some(first), tx));
    window.frame(1.0);
    let ([x, y, w, h], _) = window.presented("space-search-engine-field").unwrap();
    window.pointer_move(x + w / 2.0, y + h / 2.0);
    window.pointer_down(x + w / 2.0, y + h / 2.0);
    window.pointer_up(x + w / 2.0, y + h / 2.0);
    window.frame(1.0);
    assert_eq!(window.state.open_dropdown, Some("space-search-engine"));
    window.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Escape,
        mods: Default::default(),
    });
    window.frame(1.0);
    assert!(window.state.open_dropdown.is_none());
    assert!(window.state.spaces_ui.editor.is_some());
    window.pointer_move(20.0, 100.0);
    window.pointer_down(20.0, 100.0);
    window.pointer_up(20.0, 100.0);
    window.frame(1.0);
    assert!(window.state.spaces_ui.editor.is_none());
}

#[test]
fn the_space_engine_dropdown_sits_above_its_editor_and_dismisses_first() {
    let mut window = window();
    let first = window.state.browser.active_space();
    window.update(|state, tx| state.open_space_editor(Some(first), tx));
    let settle = |window: &mut Runtime<AppState>| {
        for _ in 0..40 {
            window.frame(0.016);
        }
    };
    let click = |window: &mut Runtime<AppState>, (x, y)| {
        window.pointer_move(x, y);
        window.pointer_down(x, y);
        window.pointer_up(x, y);
        settle(window);
    };
    settle(&mut window);

    let trigger = window.find("space-search-engine-field").unwrap();
    click(&mut window, trigger);
    let [left, top, width, height] = window.presented("space-editor").unwrap().0;
    let overlapping_choice = window
        .elements()
        .into_iter()
        .filter_map(|item| Some((item.key?, item.rect)))
        .filter(|(key, _)| {
            key.starts_with("space-search-engine-item") && key != "space-search-engine-item0"
        })
        .find_map(|(key, [x, y, w, h])| {
            let (x, y) = (x + w / 2.0, y + h / 2.0);
            (x > left && x < left + width && y > top && y < top + height).then_some((key, (x, y)))
        })
        .expect("a menu choice overlaps the owning dialog");
    let (x, y) = overlapping_choice.1;
    assert_eq!(
        window
            .element_at_with(x, y, elaris_ui::Pick::new().interactive(true))
            .and_then(|picked| picked.key().map(str::to_owned)),
        Some(overlapping_choice.0),
        "the visible menu row must win over the editor and its backdrop",
    );
    click(&mut window, (x, y));
    assert!(window.state.open_dropdown.is_none());
    assert!(
        window
            .state
            .spaces_ui
            .editor
            .as_ref()
            .unwrap()
            .engine
            .is_some()
    );

    click(&mut window, trigger);
    window.key(elaris_ui::KeyEvent {
        key: elaris_ui::Key::Escape,
        mods: elaris_ui::Mods::default(),
    });
    settle(&mut window);
    assert!(window.state.open_dropdown.is_none());
    assert!(
        window.state.spaces_ui.editor.is_some(),
        "Escape must close only the child first"
    );

    click(&mut window, trigger);
    click(&mut window, (1000.0, 600.0));
    assert!(window.state.open_dropdown.is_none());
    assert!(
        window.state.spaces_ui.editor.is_some(),
        "outside press must close only the child first"
    );
    click(&mut window, (1000.0, 600.0));
    assert!(window.state.spaces_ui.editor.is_none());
}

#[test]
fn a_crowded_dock_leaves_room_for_the_buttons_beside_it() {
    for count in [6, 16] {
        let mut state = AppState::new(Some("elaris://newtab"));
        state.settings.glass_enabled = false;
        state.sidebar.width = crate::ui::theme::SIDEBAR_MIN_WIDTH;
        for at in 1..count {
            state
                .browser
                .create_space(&format!("Space {at}"), None, None)
                .unwrap();
        }
        let mut window = Runtime::new(state, crate::ui::view, (1080.0, 720.0), Env::default());
        for _ in 0..10 {
            window.frame(0.016);
        }
        let rect = |key: &str| window.presented(key).expect(key).0;
        let [row_x, _, row_w, _] = rect("toolbar-end");
        let [dock_x, _, dock_w, _] = rect("space-dock");
        let [settings_x, _, settings_w, _] = rect("sidebar-settings");
        assert!(
            dock_x + dock_w <= settings_x,
            "the dock ends at {} over Settings at {settings_x}",
            dock_x + dock_w
        );
        assert!(
            settings_x + settings_w <= row_x + row_w,
            "Settings ends at {} past the row's end at {}",
            settings_x + settings_w,
            row_x + row_w
        );
    }
}

#[test]
fn a_crowded_customized_dock_keeps_its_cells_visible() {
    use elaris_core::settings::ToolbarItem::*;
    let mut state = AppState::new(Some("elaris://newtab"));
    state.settings.glass_enabled = false;
    state.sidebar.width = crate::ui::theme::SIDEBAR_MIN_WIDTH;
    state.settings.toolbar.end = vec![Spacer, Spaces, Spacer, Settings, Bookmarks, History];
    for at in 1..16 {
        state
            .browser
            .create_space(&format!("Space {at}"), None, None)
            .unwrap();
    }
    let ids: Vec<_> = state
        .browser
        .spaces()
        .all()
        .iter()
        .map(|space| space.id)
        .collect();
    let mut window = Runtime::new(state, crate::ui::view, (1080.0, 720.0), Env::default());
    for at in 0..10 {
        window.update(|state, tx| {
            crate::app::poll(state, at as f64 * 0.016, tx);
        });
        window.frame(0.016);
    }
    let rect = |key: &str| window.presented(key).expect(key).0;
    let [row_x, _, row_w, _] = rect("toolbar-end");
    let [dock_x, _, dock_w, _] = rect("space-dock");
    let [settings_x, _, _, _] = rect("sidebar-settings");
    let [last_x, _, last_w, _] = rect("toolbar-history");
    assert!(dock_w >= 16.0 * crate::ui::theme::SPACE_DOT_SQUEEZED);
    assert!(dock_x + dock_w <= settings_x + 0.5);
    assert!(last_x + last_w <= row_x + row_w + 0.5);
    for id in ids {
        let [_, _, width, _] = rect(&format!("space-tab-{}", id.raw()));
        assert!(width >= crate::ui::theme::SPACE_DOT_SQUEEZED);
    }
}

#[test]
fn a_window_spanning_dock_does_not_use_the_sidebar_budget() {
    use elaris_core::settings::ToolbarItem::*;
    let mut state = AppState::new(Some("elaris://newtab"));
    state.settings.glass_enabled = false;
    state.settings.collapsed_toolbar = true;
    state.sidebar.collapsed = true;
    state.sidebar.width = crate::ui::theme::SIDEBAR_MIN_WIDTH;
    state.settings.toolbar.start = vec![Spaces];
    state.settings.toolbar.end.retain(|item| *item != Spaces);
    for at in 1..10 {
        state
            .browser
            .create_space(&format!("Space {at}"), None, None)
            .unwrap();
    }
    let mut window = Runtime::new(state, crate::ui::view, (1080.0, 720.0), Env::default());
    for _ in 0..10 {
        window.frame(0.016);
    }
    let dock = window
        .presented("space-dock")
        .expect("the window-spanning dock")
        .0;
    assert_eq!(dock[2], 10.0 * crate::ui::theme::SPACE_CELL_MAX);
}

#[test]
fn tab_reaches_settings_and_the_arrows_stay_among_the_spaces() {
    use elaris_ui::{Key, KeyEvent, Mods};

    let mut window = window();
    let ids: Vec<_> = window
        .state
        .browser
        .spaces()
        .all()
        .iter()
        .map(|space| format!("space-tab-{}", space.id.raw()))
        .collect();
    let press = |window: &mut Runtime<AppState>, key: Key| {
        window.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        for _ in 0..5 {
            window.frame(0.016);
        }
        let mut focused = None;
        window.update(|_, tx| focused = tx.focused().map(str::to_owned));
        focused
    };
    let focus = |window: &mut Runtime<AppState>, key: &str| {
        let key = key.to_owned();
        window.update(move |_, tx| tx.focus(key.as_str(), true));
        window.frame(0.016);
    };

    focus(&mut window, &ids[0]);
    assert_eq!(
        press(&mut window, Key::Tab).as_deref(),
        Some("sidebar-settings"),
        "Tab leaves the space radiogroup for Settings"
    );
    focus(&mut window, &ids[1]);
    assert_eq!(
        press(&mut window, Key::Right).as_deref(),
        Some(ids[0].as_str()),
        "Right wraps from the last space to the first"
    );
}
