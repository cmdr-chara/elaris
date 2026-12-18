// SPDX-License-Identifier: GPL-3.0-only

//! Two-finger horizontal trackpad swipes across the sidebar that page between spaces.
//!
//! The numbers are Arc's, measured: the content follows the fingers at half their distance, a
//! gesture becomes a swipe once it has travelled a few points sideways, a flick or half a page
//! commits, and past the first or last space the content rubber-bands. A vertical gesture is
//! never claimed, so the tab list scrolls as usual; a horizontal one is claimed whole, momentum
//! included, so nothing scrolls while the sidebar pages.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use elaris_ui::{GesturePhase, WheelEvent};

/// Travel in points before a gesture is told apart as sideways or vertical.
const LOCK_DISTANCE: f32 = 6.0;
/// How much more sideways than vertical a gesture must be to page.
const LOCK_RATIO: f32 = 1.2;
/// Pages the content moves per page of finger travel.
const TRACKING: f32 = 0.5;
/// Pages per second above which a release commits whatever the position.
const FLICK_VELOCITY: f32 = 0.8;
/// How far past this a release at rest commits, in pages.
const COMMIT_POSITION: f32 = 0.5;
/// The recent travel a release reads its velocity from.
const VELOCITY_WINDOW: Duration = Duration::from_millis(80);
/// The resistance past the first or last space, and the most it gives, in pages.
const BAND_STIFFNESS: f32 = 0.55;
const BAND_REACH: f32 = 0.5;

/// Past the last space, Arc offers a new one (`NewSpaceSwipe`): the tab list overscrolls on a
/// band softer than the space swipe's own, and the feedback at the edge is fully out at
/// `NEW_SHOW` points of it and its ring full at `NEW_FILL`. A lift makes a space if the ring had
/// been full for `NEW_HOLD`.
pub(crate) const NEW_SHOW: f32 = 15.0;
pub(crate) const NEW_FILL: f32 = 22.5;
const NEW_HOLD: Duration = Duration::from_millis(100);

/// How far the tab list overscrolls, in points, for `travel` points of fingers past the last
/// space on a `page` wide sidebar: Arc's band, `page(1 - 1 / (0.15 (travel / 2) / page + 1))`.
pub(crate) fn overscroll(travel: f32, page: f32) -> f32 {
    if travel <= 0.0 || page <= 0.0 {
        return 0.0;
    }
    page * (1.0 - 1.0 / (0.15 * (travel / 2.0) / page + 1.0))
}

/// What a release does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Back to the space on screen.
    Stay,
    /// To the space this many places on: `-1` is the one before.
    Switch(isize),
    /// Past the last space with the ring full: a space is made.
    NewSpace,
}

/// What the sidebar does with one wheel event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    /// Not a space swipe: the list scrolls as it would.
    Pass,
    /// A swipe, now `position` pages toward the next space (negative toward the previous).
    Track { position: f32 },
    /// The fingers lifted: the swipe ends with `Outcome`.
    End(Outcome),
    /// Momentum after a swipe, which nothing may scroll.
    Swallow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Axis {
    Idle,
    Undecided { dx: f32, dy: f32 },
    Horizontal,
    Vertical,
}

#[derive(Debug)]
pub(crate) struct SpaceSwipe {
    axis: Axis,
    /// Travel in points in the fingers' direction, positive rightward.
    travel: f32,
    /// Recent `(when, travel)`, for the release's velocity.
    samples: VecDeque<(Instant, f32)>,
    /// A released swipe's momentum is still arriving.
    coasting: bool,
    /// Since when the pull past the last space has had its ring full, if it has.
    full_since: Option<Instant>,
}

impl Default for SpaceSwipe {
    fn default() -> Self {
        Self {
            axis: Axis::Idle,
            travel: 0.0,
            samples: VecDeque::new(),
            coasting: false,
            full_since: None,
        }
    }
}

/// Resistance past an end: 0 at rest, approaching 1 as `x` grows.
fn band(x: f32) -> f32 {
    1.0 - 1.0 / (BAND_STIFFNESS * x + 1.0)
}

impl SpaceSwipe {
    /// Whether a swipe is under way, so the sidebar draws its pages shifted.
    pub(crate) fn active(&self) -> bool {
        self.axis == Axis::Horizontal
    }

    /// Handles one wheel event over a sidebar `width` points wide, with `before` and `after`
    /// whether a space lies on either side.
    pub(crate) fn wheel_at(
        &mut self,
        event: &WheelEvent,
        now: Instant,
        width: f32,
        before: bool,
        after: bool,
    ) -> Step {
        if event.momentum {
            if self.coasting {
                if event.phase == GesturePhase::Ended {
                    self.coasting = false;
                }
                return Step::Swallow;
            }
            return Step::Pass;
        }
        // Only a trackpad pages: a notched wheel or a touchscreen has other uses for sideways.
        if !event.precise || event.notch || event.touch || width <= 0.0 {
            return Step::Pass;
        }
        if event.phase == GesturePhase::Began {
            *self = Self::default();
            self.axis = Axis::Undecided { dx: 0.0, dy: 0.0 };
        } else if self.axis == Axis::Idle {
            // A gesture seen from its middle, such as one that began elsewhere.
            self.coasting = false;
            self.axis = Axis::Undecided { dx: 0.0, dy: 0.0 };
        }
        if let Axis::Undecided { dx, dy } = self.axis {
            let (dx, dy) = (dx + event.dx, dy + event.dy);
            if dx.abs().max(dy.abs()) <= LOCK_DISTANCE {
                self.axis = Axis::Undecided { dx, dy };
            } else if dx.abs() > LOCK_RATIO * dy.abs() {
                self.axis = Axis::Horizontal;
                // What came before the lock was part of the swipe.
                self.travel = dx - event.dx;
                self.samples.clear();
            } else {
                self.axis = Axis::Vertical;
            }
        }
        match self.axis {
            Axis::Horizontal => {
                if event.dx != 0.0 {
                    self.travel += event.dx;
                    self.samples.push_back((now, self.travel));
                }
                while self
                    .samples
                    .front()
                    .is_some_and(|(at, _)| now.duration_since(*at) > VELOCITY_WINDOW)
                {
                    self.samples.pop_front();
                }
                // The ring fills as the overscroll passes `NEW_FILL`, and starts over if it
                // falls back.
                let pulled = if after {
                    0.0
                } else {
                    overscroll(-self.travel, width)
                };
                if pulled >= NEW_FILL {
                    self.full_since.get_or_insert(now);
                } else {
                    self.full_since = None;
                }
                if event.phase == GesturePhase::Ended {
                    let outcome = self.release(now, width, before, after);
                    self.axis = Axis::Idle;
                    self.coasting = true;
                    return Step::End(outcome);
                }
                Step::Track {
                    position: self.position(width, before, after),
                }
            }
            // Until the gesture shows its direction the sidebar holds it, for the runtime hands a
            // declined gesture to scrolling for good and never asks again. The few points held
            // are what a vertical scroll gives up.
            Axis::Undecided { .. } => {
                if event.phase == GesturePhase::Ended {
                    self.axis = Axis::Idle;
                    return Step::Pass;
                }
                Step::Swallow
            }
            Axis::Vertical | Axis::Idle => {
                if event.phase == GesturePhase::Ended {
                    self.axis = Axis::Idle;
                }
                Step::Pass
            }
        }
    }

    /// The pages toward the next space the content is drawn at, with the first and last space
    /// resisting.
    fn position(&self, width: f32, before: bool, after: bool) -> f32 {
        if !after && self.travel < 0.0 {
            return overscroll(-self.travel, width) / width;
        }
        let pages = (-self.travel * TRACKING / width).clamp(-1.0, 1.0);
        let resisted = |blocked: bool, pages: f32| {
            if blocked {
                pages.signum() * BAND_REACH * band(pages.abs())
            } else {
                pages
            }
        };
        if pages > 0.0 {
            resisted(!after, pages)
        } else {
            resisted(!before, pages)
        }
    }

    /// Pages per second toward the next space over the last moments of the swipe.
    fn velocity(&self, width: f32) -> f32 {
        let (Some((first, start)), Some((last, end))) = (self.samples.front(), self.samples.back())
        else {
            return 0.0;
        };
        let span = last.duration_since(*first).as_secs_f32();
        if span <= f32::EPSILON {
            return 0.0;
        }
        // The first event's delta happened before the measured interval.
        let travel = end - start;
        -travel * TRACKING / width / span
    }

    fn release(&self, now: Instant, width: f32, before: bool, after: bool) -> Outcome {
        if self
            .full_since
            .is_some_and(|since| now.duration_since(since) > NEW_HOLD)
        {
            return Outcome::NewSpace;
        }
        let pages = (-self.travel * TRACKING / width).clamp(-1.0, 1.0);
        let velocity = self.velocity(width);
        let step = if velocity.abs() > FLICK_VELOCITY {
            velocity.signum()
        } else if pages.abs() > COMMIT_POSITION {
            pages.signum()
        } else {
            return Outcome::Stay;
        };
        match (step > 0.0, before, after) {
            (true, _, true) => Outcome::Switch(1),
            (false, true, _) => Outcome::Switch(-1),
            _ => Outcome::Stay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 260.0;

    fn pad(dx: f32, dy: f32, phase: GesturePhase) -> WheelEvent {
        WheelEvent::new(dx, dy).phase(phase).precise(true)
    }

    /// A swipe of `moves` sideways deltas 10 ms apart, then the lift. Returns the last step.
    fn swipe(machine: &mut SpaceSwipe, moves: &[f32], before: bool, after: bool) -> Step {
        let start = Instant::now();
        let mut step = Step::Pass;
        for (index, dx) in moves.iter().enumerate() {
            let phase = if index == 0 {
                GesturePhase::Began
            } else {
                GesturePhase::Moved
            };
            let at = start + Duration::from_millis(10 * index as u64);
            step = machine.wheel_at(&pad(*dx, 0.0, phase), at, WIDTH, before, after);
        }
        step
    }

    fn lift(machine: &mut SpaceSwipe, after: Duration, before: bool, after_space: bool) -> Step {
        let at = Instant::now() + after;
        machine.wheel_at(
            &pad(0.0, 0.0, GesturePhase::Ended),
            at,
            WIDTH,
            before,
            after_space,
        )
    }

    #[test]
    fn a_vertical_scroll_is_never_claimed() {
        let mut machine = SpaceSwipe::default();
        for index in 0..10 {
            let phase = if index == 0 {
                GesturePhase::Began
            } else {
                GesturePhase::Moved
            };
            let step = machine.wheel_at(&pad(1.0, 12.0, phase), Instant::now(), WIDTH, true, true);
            assert_eq!(step, Step::Pass);
        }
        assert!(!machine.active());
    }

    #[test]
    fn a_sideways_gesture_is_held_until_it_locks_and_then_replays_what_it_held() {
        let mut machine = SpaceSwipe::default();
        let first = machine.wheel_at(
            &pad(-4.0, 0.0, GesturePhase::Began),
            Instant::now(),
            WIDTH,
            true,
            true,
        );
        // Held, not passed: a declined gesture would go to scrolling for good.
        assert_eq!(first, Step::Swallow);
        let second = machine.wheel_at(
            &pad(-4.0, 0.0, GesturePhase::Moved),
            Instant::now(),
            WIDTH,
            true,
            true,
        );
        // Eight points of leftward travel at half tracking: 4 / 260 of a page toward the next.
        let Step::Track { position } = second else {
            panic!("a swipe, got {second:?}");
        };
        assert!((position - 4.0 / WIDTH).abs() < 1e-4, "{position}");
        assert!(machine.active());
    }

    #[test]
    fn fingers_moving_left_page_toward_the_next_space() {
        let mut machine = SpaceSwipe::default();
        let Step::Track { position } = swipe(&mut machine, &[-20.0, -20.0], true, true) else {
            panic!("a swipe");
        };
        assert!(position > 0.0);
    }

    #[test]
    fn releasing_past_half_a_page_commits_in_that_direction() {
        let mut machine = SpaceSwipe::default();
        // 600 points of slow leftward travel is more than half a page at half tracking.
        let moves = [-30.0; 20];
        let mut steps = Vec::new();
        let start = Instant::now();
        for (index, dx) in moves.iter().enumerate() {
            let phase = if index == 0 {
                GesturePhase::Began
            } else {
                GesturePhase::Moved
            };
            // Slow: 400 ms apart, so no flick.
            let at = start + Duration::from_millis(400 * index as u64);
            steps.push(machine.wheel_at(&pad(*dx, 0.0, phase), at, WIDTH, true, true));
        }
        let end = machine.wheel_at(
            &pad(0.0, 0.0, GesturePhase::Ended),
            start + Duration::from_secs(9),
            WIDTH,
            true,
            true,
        );
        assert_eq!(end, Step::End(Outcome::Switch(1)));
    }

    #[test]
    fn a_short_slow_swipe_springs_back() {
        let mut machine = SpaceSwipe::default();
        let start = Instant::now();
        for (index, dx) in [-8.0, -8.0, -8.0].iter().enumerate() {
            let phase = if index == 0 {
                GesturePhase::Began
            } else {
                GesturePhase::Moved
            };
            machine.wheel_at(
                &pad(*dx, 0.0, phase),
                start + Duration::from_millis(300 * index as u64),
                WIDTH,
                true,
                true,
            );
        }
        let end = machine.wheel_at(
            &pad(0.0, 0.0, GesturePhase::Ended),
            start + Duration::from_secs(2),
            WIDTH,
            true,
            true,
        );
        assert_eq!(end, Step::End(Outcome::Stay));
    }

    #[test]
    fn a_short_swipe_slowing_after_lock_does_not_flick() {
        for sign in [-1.0, 1.0] {
            let mut machine = SpaceSwipe::default();
            // Only 3 points fall within the measured 10 ms: 0.58 pages/s, below a flick.
            swipe(&mut machine, &[sign * 8.0, sign * 3.0], true, true);
            let end = lift(&mut machine, Duration::from_millis(20), true, true);
            assert_eq!(end, Step::End(Outcome::Stay));
        }
    }

    #[test]
    fn a_fast_flick_commits_however_short() {
        let mut machine = SpaceSwipe::default();
        // 30 points between the first and last sample: 15 / 260 pages over 30 ms.
        swipe(&mut machine, &[-10.0, -10.0, -10.0, -10.0], true, true);
        let end = lift(&mut machine, Duration::from_millis(40), true, true);
        assert_eq!(end, Step::End(Outcome::Switch(1)));
    }

    #[test]
    fn a_flick_toward_a_missing_space_stays() {
        let mut machine = SpaceSwipe::default();
        swipe(&mut machine, &[10.0, 10.0, 10.0, 10.0], false, true);
        let end = lift(&mut machine, Duration::from_millis(40), false, true);
        assert_eq!(end, Step::End(Outcome::Stay));
    }

    #[test]
    fn past_the_end_the_content_resists_and_never_passes_half_a_page() {
        let mut machine = SpaceSwipe::default();
        let Step::Track { position } = swipe(&mut machine, &[-500.0, -500.0], true, false) else {
            panic!("a swipe");
        };
        assert!(position > 0.0 && position < BAND_REACH, "{position}");
    }

    #[test]
    fn momentum_after_a_swipe_is_swallowed_until_it_ends() {
        let mut machine = SpaceSwipe::default();
        swipe(&mut machine, &[-30.0, -30.0], true, true);
        lift(&mut machine, Duration::from_millis(30), true, true);
        let coast = |phase| {
            WheelEvent::new(-5.0, 0.0)
                .phase(phase)
                .precise(true)
                .momentum(true)
        };
        let now = Instant::now();
        assert_eq!(
            machine.wheel_at(&coast(GesturePhase::Began), now, WIDTH, true, true),
            Step::Swallow
        );
        assert_eq!(
            machine.wheel_at(&coast(GesturePhase::Moved), now, WIDTH, true, true),
            Step::Swallow
        );
        assert_eq!(
            machine.wheel_at(&coast(GesturePhase::Ended), now, WIDTH, true, true),
            Step::Swallow
        );
        assert_eq!(
            machine.wheel_at(&coast(GesturePhase::Moved), now, WIDTH, true, true),
            Step::Pass
        );
    }

    #[test]
    fn mouse_wheels_and_touch_never_page() {
        let mut machine = SpaceSwipe::default();
        let now = Instant::now();
        for event in [
            WheelEvent::new(-40.0, 0.0),
            pad(-40.0, 0.0, GesturePhase::Moved).notch(true),
            pad(-40.0, 0.0, GesturePhase::Moved).touch(true),
        ] {
            assert_eq!(machine.wheel_at(&event, now, WIDTH, true, true), Step::Pass);
        }
    }

    #[test]
    fn a_new_gesture_starts_clean() {
        let mut machine = SpaceSwipe::default();
        swipe(&mut machine, &[-30.0, -30.0], true, true);
        lift(&mut machine, Duration::from_millis(30), true, true);
        let step = machine.wheel_at(
            &pad(0.0, 14.0, GesturePhase::Began),
            Instant::now(),
            WIDTH,
            true,
            true,
        );
        assert_eq!(step, Step::Pass);
        assert!(!machine.active());
    }

    /// Pulls `moves` sideways at `step` apart, lifts `hold` after the last, and returns the lift.
    fn pull_past_last(moves: &[f32], step: Duration, hold: Duration) -> Step {
        let mut machine = SpaceSwipe::default();
        let start = Instant::now();
        let mut at = start;
        for (index, dx) in moves.iter().enumerate() {
            let phase = if index == 0 {
                GesturePhase::Began
            } else {
                GesturePhase::Moved
            };
            machine.wheel_at(&pad(*dx, 0.0, phase), at, WIDTH, true, false);
            at += step;
        }
        machine.wheel_at(
            &pad(0.0, 0.0, GesturePhase::Ended),
            at + hold,
            WIDTH,
            true,
            false,
        )
    }

    #[test]
    fn a_long_pull_past_the_last_space_that_is_held_makes_a_space() {
        let moves = [-40.0; 12];
        let step = Duration::from_millis(10);
        let lift = pull_past_last(&moves, step, Duration::from_millis(150));
        assert_eq!(lift, Step::End(Outcome::NewSpace));
    }

    #[test]
    fn a_pull_lifted_the_moment_the_ring_fills_makes_nothing() {
        let moves = [-40.0; 12];
        let step = Duration::from_millis(10);
        let lift = pull_past_last(&moves, step, Duration::ZERO);
        assert_eq!(lift, Step::End(Outcome::Stay));
    }

    #[test]
    fn a_short_pull_past_the_last_space_makes_nothing() {
        let lift = pull_past_last(
            &[-40.0; 3],
            Duration::from_millis(10),
            Duration::from_secs(1),
        );
        assert_eq!(lift, Step::End(Outcome::Stay));
    }

    #[test]
    fn overscroll_follows_arcs_band() {
        assert_eq!(overscroll(0.0, WIDTH), 0.0);
        // 330 points of fingers in a 254 point sidebar fill the ring.
        assert!((overscroll(330.0, 254.0) - NEW_FILL).abs() < 1.0);
        assert!(overscroll(10_000.0, WIDTH) < WIDTH);
    }
}
