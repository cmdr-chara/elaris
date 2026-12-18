// SPDX-License-Identifier: GPL-3.0-only

//! Opening, dismissing, and promoting Peek on Rune's frame clock.

use std::time::Duration;

use elaris_ui::{Spring, Tx};

use crate::app::AppState;
use crate::browser::peek::{self, Destination};
use crate::browser::split;
use crate::engine::Surface;
use crate::tab::TabId;

use super::{page_status, theme};
use crate::ui::viewport;

/// The card grows from the link into its settled size.
const OPEN_START_SCALE: f32 = 0.20;
pub(super) const DISMISS_SCALE: f32 = 0.96;
const OPEN_MOTION: Spring = Spring::new(0.32, 0.0);
const OPEN_SETTLE: f32 = 0.45;
const DISMISS_TIME: f64 = 0.20;
const PROMOTE_TIME: f64 = 0.24;

#[derive(Default)]
pub(crate) struct Presentation {
    opening: Option<Opening>,
    pub(super) animation: Option<PeekAnimation>,
}

struct Opening {
    started_at: f64,
    elapsed: f32,
}

impl Presentation {
    pub(crate) fn open(&mut self, clock: f64) {
        self.opening = Some(Opening {
            started_at: clock,
            elapsed: 0.0,
        });
        self.animation = None;
    }

    pub(super) fn opening_time(&self) -> f32 {
        self.opening
            .as_ref()
            .map_or(OPEN_SETTLE, |opening| opening.elapsed)
    }
}

pub(super) struct PeekAnimation {
    pub(super) id: TabId,
    from: [f32; 4],
    started_at: Option<f64>,
    pub(super) progress: f32,
    pub(super) kind: AnimationKind,
}

pub(super) enum AnimationKind {
    Dismiss {
        frame: Surface,
        status: Option<String>,
    },
    Promote(Destination),
}

impl PeekAnimation {
    fn new(id: TabId, from: [f32; 4], kind: AnimationKind) -> Self {
        Self {
            id,
            from,
            started_at: None,
            progress: 0.0,
            kind,
        }
    }

    pub(super) fn rect(&self, state: &AppState) -> [f32; 4] {
        let [_, _, width, height] = state.split_rect;
        let target = match self.kind {
            AnimationKind::Dismiss { .. } => return self.from,
            AnimationKind::Promote(destination) => {
                let viewport = [0.0, theme::VIEWPORT_INSET, width, height];
                match destination {
                    Destination::Tab => viewport,
                    // With no split on screen, the page opens one on the right.
                    Destination::Split => state.browser.peek_split_pane().map_or_else(
                        || {
                            let [left, right] = split::widths(width, 0.5);
                            [left + split::DIVIDER, viewport[1], right, height]
                        },
                        |(split, index)| split.pane_rect(viewport, index),
                    ),
                }
            }
        };
        let t = ease_out(self.progress);
        std::array::from_fn(|i| self.from[i] + (target[i] - self.from[i]) * t)
    }
}

pub(super) struct CardPose {
    pub(super) rect: [f32; 4],
    pub(super) scale: f32,
    pub(super) offset: [f32; 2],
    pub(super) opacity: f32,
}

impl CardPose {
    pub(super) fn drawn_rect(&self) -> [f32; 4] {
        let [x, y, w, h] = self.rect;
        [
            x + self.offset[0] + w * (1.0 - self.scale) / 2.0,
            y + self.offset[1] + h * (1.0 - self.scale) / 2.0,
            w * self.scale,
            h * self.scale,
        ]
    }
}

pub(super) fn opening_pose(
    [_, _, width, height]: [f32; 4],
    origin: [f32; 2],
    elapsed: f32,
    reduced: bool,
) -> CardPose {
    let panel = peek::geometry([width, height]);
    let y = theme::VIEWPORT_INSET + panel.y;
    let [dx, dy] = [
        origin[0] - (panel.x + panel.width / 2.0),
        origin[1] - (panel.y + panel.height / 2.0),
    ];
    let progress = if reduced || elapsed >= OPEN_SETTLE {
        1.0
    } else {
        OPEN_MOTION.sample(0.0, 0.0, 1.0, elapsed).0
    };
    let max_scale = (height + 2.0 * theme::VIEWPORT_INSET) / panel.height;
    let scale = (OPEN_START_SCALE + (1.0 - OPEN_START_SCALE) * progress).min(max_scale);
    let travel = 1.0 - progress.min(1.0);
    CardPose {
        rect: [panel.x, y, panel.width, panel.height],
        scale,
        offset: [dx * travel, dy * travel],
        opacity: if reduced { 1.0 } else { progress.min(1.0) },
    }
}

/// Starts fast and settles. `t³` would do the opposite, holding still while the eye is watching.
pub(super) fn ease_out(progress: f32) -> f32 {
    let remaining = 1.0 - progress.clamp(0.0, 1.0);
    1.0 - remaining * remaining * remaining
}

/// Advance Peek on Rune's frame clock without resizing the Ladybird view during motion.
pub(crate) fn advance(state: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let reduced = state.reduced_motion();
    let presentation = &mut state.peek_presentation;
    if let Some(animation) = &mut presentation.animation {
        let start = *animation.started_at.get_or_insert(clock);
        let duration = match animation.kind {
            AnimationKind::Dismiss { .. } => DISMISS_TIME,
            AnimationKind::Promote(_) => PROMOTE_TIME,
        };
        animation.progress = ((clock - start) / duration).clamp(0.0, 1.0) as f32;
        if animation.progress < 1.0 && !reduced {
            tx.wake_after(Duration::ZERO);
        } else {
            let destination = match animation.kind {
                AnimationKind::Promote(destination)
                    if state
                        .browser
                        .peek
                        .as_ref()
                        .is_some_and(|peek| peek.page.id() == animation.id) =>
                {
                    Some(destination)
                }
                _ => None,
            };
            presentation.animation = None;
            if let Some(destination) = destination {
                state.promote_peek(destination, tx);
                // The destination viewport takes over at the card's final bounds.
                tx.instant();
            }
        }
        return true;
    }
    let Some(opening) = &mut presentation.opening else {
        return false;
    };
    opening.elapsed = (clock - opening.started_at).max(0.0) as f32;
    if reduced || opening.elapsed >= OPEN_SETTLE {
        presentation.opening = None;
    } else {
        tx.wake_after(Duration::ZERO);
    }
    true
}

pub(super) fn promote(state: &mut AppState, tx: &mut Tx, destination: Destination) {
    if state.reduced_motion() {
        state.peek_presentation.opening = None;
        state.promote_peek(destination, tx);
    } else if let Some(peek) = &state.browser.peek {
        let presentation = &mut state.peek_presentation;
        let pose = opening_pose(
            state.split_rect,
            peek.origin,
            presentation.opening_time(),
            false,
        );
        presentation.opening = None;
        presentation.animation = Some(PeekAnimation::new(
            peek.page.id(),
            pose.drawn_rect(),
            AnimationKind::Promote(destination),
        ));
        tx.wake_after(Duration::ZERO);
        tx.animated();
    }
}

pub(crate) fn dismiss(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(peek) = &state.browser.peek else {
        return false;
    };
    let animation = (peek.extension.is_none() && !state.reduced_motion()).then(|| {
        let pose = opening_pose(
            state.split_rect,
            peek.origin,
            state.peek_presentation.opening_time(),
            false,
        );
        let from = state
            .peek_presentation
            .animation
            .as_ref()
            .map_or_else(|| pose.drawn_rect(), |animation| animation.rect(state));
        PeekAnimation::new(
            peek.page.id(),
            from,
            AnimationKind::Dismiss {
                frame: peek.page.surface.clone(),
                status: page_status(&peek.page).map(str::to_owned),
            },
        )
    });
    state.browser.dismiss_peek();
    state.peek_presentation.opening = None;
    state.peek_presentation.animation = animation;
    tx.focus(viewport::focus_key(&state.browser), false);
    if state.peek_presentation.animation.is_some() {
        tx.wake_after(Duration::ZERO);
    }
    tx.animated();
    true
}
