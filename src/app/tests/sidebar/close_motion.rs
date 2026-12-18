// SPDX-License-Identifier: GPL-3.0-only

//! Frame-by-frame checks for closing sidebar tabs, including engine-approved closes.

use super::{AppState, SidebarSide, TabSection, element_rect, settle};
use crate::engine::{Engine, Update};
use elaris_core::settings::NewTabPosition;
use elaris_ui::{Env, PointerButton, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn top(window: &Runtime<AppState>) -> f32 {
    element_rect(window, "new-tab").unwrap()[1]
}

fn check_glide(window: &mut Runtime<AppState>, from: f32) {
    let mut positions = vec![from];
    for _ in 0..30 {
        window.frame(FRAME);
        positions.push(top(window));
    }
    let travel = from - positions.last().unwrap();
    assert!(
        travel > 1.0 && positions[1] < from,
        "delayed start: {positions:?}"
    );
    let mut previous = travel;
    for (frame, pair) in positions.windows(2).enumerate() {
        let step = pair[0] - pair[1];
        assert!(
            (-0.01..=travel * 0.4).contains(&step),
            "jump at {frame}: {positions:?}"
        );
        // A leftover gap or a second divider used to move the button a second time.
        if frame >= 3 {
            assert!(
                step <= previous + 0.5,
                "late jump at {frame}: {positions:?}"
            );
        }
        previous = step;
    }
    settle(window);
    assert!((top(window) - positions.last().unwrap()).abs() < 0.1);
}

#[test]
fn new_tab_follows_the_last_pin_or_regular_row_as_one_fold() {
    for side in SidebarSide::ALL {
        for position in [NewTabPosition::Top, NewTabPosition::Bottom] {
            for pinned in [false, true] {
                let mut state = AppState::new(Some("one.example"));
                state.settings.sidebar_side = side;
                state.settings.new_tab_position = position;
                let closing = state.browser.active_tab().unwrap().id();
                if pinned {
                    state
                        .browser
                        .move_tab_to(closing, TabSection::Pinned, 0)
                        .unwrap();
                    state.browser.open_tab("two.example").unwrap();
                }
                let (engine, fake) = Engine::fake();
                state.browser.connect(engine);
                state.browser.tab_mut(closing).unwrap().engine.pending_load = None;
                let mut window =
                    Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
                settle(&mut window);
                let from = top(&window);
                window.update(|state, _| state.close_now(closing));
                window.frame(FRAME);
                assert!(window.state.browser.tab(closing).unwrap().awaiting_close);
                assert_eq!(top(&window), from);
                fake.updates
                    .send(Update::CloseDecision(closing, true))
                    .unwrap();
                window.update(|state, tx| {
                    let polled = state.browser.poll();
                    state.poll_tab_close(&polled, tx);
                });
                check_glide(&mut window, from);
                assert!(window.state.browser.tab(closing).is_none());
            }
        }
    }
}

#[test]
fn closing_a_sidebar_row_replaces_the_page_immediately_but_respects_motion() {
    for reduced in [false, true] {
        let mut state = AppState::new(Some("one.example"));
        state.settings.new_tab_position = NewTabPosition::Bottom;
        state.settings.reduce_motion = reduced;
        let closing = state.browser.active_tab().unwrap().id();
        let remaining = state.browser.open_tab("two.example").unwrap();
        let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
        settle(&mut window);
        let from = top(&window);
        let (x, y) = window.find(&format!("tab-{}", closing.raw())).unwrap();
        window.pointer_move(x, y);
        window.button_down(x, y, PointerButton::Middle);
        window.button_up(x, y, PointerButton::Middle);
        window.frame(FRAME);
        assert!(window.state.browser.tab(closing).is_none());
        assert_eq!(
            window
                .presented(&format!("web-pane-{}", remaining.raw()))
                .unwrap()
                .1,
            1.0
        );
        let moving = top(&window);
        assert!(moving < from);
        settle(&mut window);
        if reduced {
            assert_eq!(moving, top(&window));
        } else {
            assert!(moving > top(&window));
        }
    }
}

#[test]
fn consecutive_sidebar_closes_keep_the_button_moving_from_its_current_position() {
    let mut state = AppState::new(Some("one.example"));
    state.settings.new_tab_position = NewTabPosition::Bottom;
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    let mut window = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    settle(&mut window);
    let mut last = top(&window);
    for id in [third, second] {
        window.update(|state, tx| {
            state.close_now(id);
            tx.animated();
        });
        for _ in 0..3 {
            window.frame(FRAME);
            let step = last - top(&window);
            assert!(
                step > 0.0 && step < crate::ui::theme::ROW_HEIGHT / 2.0,
                "{step}"
            );
            last = top(&window);
        }
    }
    settle(&mut window);
    assert!(top(&window) < last);
    super::press_center(&mut window, "new-tab");
    assert!(window.state.omnibox.open);
}
