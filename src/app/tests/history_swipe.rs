// SPDX-License-Identifier: GPL-3.0-only

//! A two-finger swipe over a page draws an arrow that follows the fingers and leaves by what the
//! release did, through the real window.

use elaris_ui::{ElementInfo, Env, GesturePhase, Runtime, WheelEvent};

use super::*;
use crate::engine::{Engine, FakeEngine, TabUpdate, Update};

const SIZE: (f32, f32) = (1080.0, 720.0);

fn window() -> (Runtime<AppState>, FakeEngine) {
    let mut state = AppState::new(Some("swipe.example"));
    state.settings.glass_enabled = false;
    let (engine, fake) = Engine::fake();
    state.browser.connect(engine);
    let id = state.browser.active_tab().unwrap().id();
    let tab = state.browser.tab_mut(id).unwrap();
    tab.can_go_back = true;
    tab.can_go_forward = true;
    let mut window = Runtime::new(state, crate::ui::view, SIZE, Env::default());
    window.poll = Some(crate::app::poll);
    for _ in 0..10 {
        window.frame(0.016);
    }
    (window, fake)
}

fn wheel(window: &mut Runtime<AppState>, dx: f32, phase: GesturePhase) {
    // Positive is the fingers moving right, whichever way this machine scrolls.
    let dx = if crate::platform::trackpad::natural_scrolling() {
        dx
    } else {
        -dx
    };
    window.wheel_event(
        WheelEvent::new(dx, 0.0)
            .phase(phase)
            .precise(true)
            .at(640.0, 360.0),
    );
    window.frame(0.016);
}

/// Starts a swipe the way `sign` points, with no travel of its own yet.
fn begin(window: &mut Runtime<AppState>, fake: &FakeEngine, sign: f32) {
    let id = window.state.browser.active_tab().unwrap().id();
    wheel(window, 20.0 * sign, GesturePhase::Began);
    fake.updates
        .send(Update::Tab(
            id,
            TabUpdate::WheelResult {
                cancelled: false,
                scrolled_horizontally: false,
            },
        ))
        .unwrap();
    window.frame(0.016);
    assert!(window.state.browser.swipe().is_some());
}

#[test]
fn history_swipes_release_the_pages_elastic_scroll() {
    use crate::engine::{Command, ViewCommand};
    use elaris::engine_api::{MouseKind, WheelPhase};

    for travel in [8.0, 200.0] {
        let (mut window, fake) = window();
        begin(&mut window, &fake, 1.0);
        wheel(&mut window, travel, GesturePhase::Moved);
        wheel(&mut window, 2.0, GesturePhase::Ended);
        let mut wheels = fake
            .commands
            .try_iter()
            .filter_map(|command| match command {
                Command::View(_, ViewCommand::Mouse(event)) if event.kind == MouseKind::Wheel => {
                    Some((event.phase, event.wheel))
                }
                _ => None,
            });
        assert_eq!(wheels.next().unwrap().0, WheelPhase::Ongoing);
        assert_eq!(wheels.next(), Some((WheelPhase::Ended, (0.0, 0.0))));
        assert_eq!(wheels.next(), None);
    }
}

fn element(window: &Runtime<AppState>, key: &str) -> Option<ElementInfo> {
    window
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
}

fn x(window: &Runtime<AppState>) -> f32 {
    element(window, "swipe-indicator").unwrap().rect[0]
}

fn gone(window: &mut Runtime<AppState>) {
    for _ in 0..90 {
        window.frame(0.016);
    }
    assert!(element(window, "swipe-indicator").is_none());
    assert!(element(window, "swipe-glow").is_none());
}

#[test]
fn the_arrow_follows_the_fingers_and_stretches_past_the_commit_distance() {
    for sign in [1.0, -1.0] {
        let (mut window, fake) = window();
        begin(&mut window, &fake, sign);
        let mut path = vec![x(&window)];
        for _ in 0..6 {
            wheel(&mut window, 40.0 * sign, GesturePhase::Moved);
            path.push(x(&window));
        }
        assert!(window.state.browser.swipe().unwrap().armed);
        let steps: Vec<_> = path.windows(2).map(|p| (p[1] - p[0]) * sign).collect();
        assert!(steps.iter().all(|step| *step > 0.0), "{path:?}");
        // The further it is pulled the heavier it gets.
        assert!(steps[5] < steps[0] / 2.0, "{path:?}");
    }
}

#[test]
fn a_committed_swipe_carries_the_arrow_on_and_a_short_one_sends_it_back() {
    for sign in [1.0, -1.0] {
        for (travel, onward) in [(200.0, 1.0), (70.0, -1.0)] {
            let (mut window, fake) = window();
            begin(&mut window, &fake, sign);
            wheel(&mut window, travel * sign, GesturePhase::Moved);
            for _ in 0..60 {
                window.frame(0.016);
            }
            let held = x(&window);
            wheel(&mut window, 0.0, GesturePhase::Ended);
            for _ in 0..4 {
                window.frame(0.016);
            }
            let leaving = element(&window, "swipe-indicator").expect("it leaves over time");
            assert!(leaving.exiting);
            let moved = (leaving.rect[0] - held) * sign * onward;
            assert!(moved > 1.0, "travel {travel}: {held} {:?}", leaving.rect);
            gone(&mut window);
        }
    }
}

#[test]
fn reduced_motion_removes_the_arrow_at_once() {
    for travel in [200.0, 70.0] {
        let (mut window, fake) = window();
        window.state.settings.reduce_motion = true;
        begin(&mut window, &fake, 1.0);
        wheel(&mut window, travel, GesturePhase::Moved);
        let disc = element(&window, "swipe-indicator-disc").unwrap();
        assert_eq!(disc.scale, 1.0);
        wheel(&mut window, 0.0, GesturePhase::Ended);
        window.frame(0.016);
        assert!(element(&window, "swipe-indicator").is_none_or(|e| e.opacity == 0.0));
    }
}
