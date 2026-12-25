// SPDX-License-Identifier: GPL-3.0-only

//! Opt-in material-style press feedback for interactive surfaces.

use std::time::Duration;

use elaris_ui::{Anim, Color, El, PointerButton, Tx, el};

use crate::app::{AppState, PressRipple};

use super::theme::{self, Theme};

enum Ripple {
    Ink(Color),
    Glass(f32),
}

pub(crate) fn glass(element: El, key: &str, state: &AppState, width: f32, radius: f32) -> El {
    if state.reduced_motion() {
        return element;
    }
    with_ripple(element, key.into(), state, radius, Ripple::Glass(width))
}

/// Adds the shared press ripple to an interactable. The ripple is absent unless this modifier is
/// applied, and is skipped when Reduce Motion is enabled.
pub(crate) fn attach(
    element: El,
    key: impl Into<String>,
    state: &AppState,
    theme: &Theme,
    corner_radius: f32,
    reduced_motion: bool,
) -> El {
    if reduced_motion {
        return element;
    }

    with_ripple(
        element,
        key.into(),
        state,
        corner_radius,
        Ripple::Ink(theme.accent),
    )
}

fn with_ripple(
    mut element: El,
    key: String,
    state: &AppState,
    corner_radius: f32,
    style: Ripple,
) -> El {
    let event_key = key.clone();
    element = element.clip_rounded(corner_radius).on_any_press(
        move |state: &mut AppState, button, point, tx| {
            if button == PointerButton::Primary
                && (0.0..=point.w).contains(&point.x)
                && (0.0..=point.h).contains(&point.y)
            {
                start(state, &event_key, point.x, point.y, point.w, point.h, tx);
            }
        },
    );

    for ripple in state
        .press_ripples
        .iter()
        .filter(|ripple| ripple.key == key)
    {
        let diameter = ripple.radius * 2.0;
        let wave = el()
            .key(format!("press-ripple-{}", ripple.id))
            .absolute(ripple.x - ripple.radius, ripple.y - ripple.radius)
            .size(diameter, diameter)
            .radius(ripple.radius)
            .scale(ripple.scale)
            .scale_motion(Anim::INSTANT)
            .opacity(ripple.opacity)
            .opacity_motion(Anim::INSTANT)
            .inert()
            .a11y_hidden()
            .paint_order(-1);
        let wave = match style {
            Ripple::Ink(color) => wave.fill(color.alpha(theme::PRESS_RIPPLE_ALPHA)),
            Ripple::Glass(width) => {
                let pull = (ripple.x / width.max(1.0) - 0.5) * (1.0 - ripple.scale);
                element = element.origin(0.5 - pull, 0.5);
                wave.radial_gradient(
                    [0.5, 0.5],
                    [ripple.radius; 2],
                    [
                        (0.0, Color::WHITE.alpha(0.0)),
                        (0.62, Color::WHITE.alpha(0.03)),
                        (0.83, Color::WHITE.alpha(0.19)),
                        (1.0, Color::WHITE.alpha(0.0)),
                    ],
                )
            }
        };
        element = element.child(wave);
    }
    element
}

fn start(state: &mut AppState, key: &str, x: f32, y: f32, width: f32, height: f32, tx: &mut Tx) {
    let started = tx.clock();
    state.press_ripple_id = state.press_ripple_id.wrapping_add(1);
    state.press_ripples.push(PressRipple {
        key: key.to_owned(),
        x,
        y,
        radius: x.max(width - x).hypot(y.max(height - y)),
        scale: theme::PRESS_RIPPLE_START_SCALE,
        opacity: 1.0,
        id: state.press_ripple_id,
        started,
        until: started + theme::PRESS_RIPPLE_SECONDS,
    });
    tx.wake_after(Duration::from_millis(16));
    tx.animated();
}

/// Advances every active ripple and schedules the next frame while any remain.
pub(crate) fn advance(state: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    if state.press_ripples.is_empty() {
        return false;
    }

    let mut changed = false;
    state.press_ripples.retain_mut(|ripple| {
        if clock >= ripple.until {
            changed = true;
            return false;
        }
        let age = (clock - ripple.started).max(0.0);
        let expand = (age / theme::PRESS_RIPPLE_EXPAND_SECONDS).clamp(0.0, 1.0) as f32;
        let fade = ((age - theme::PRESS_RIPPLE_FADE_START_SECONDS)
            / (theme::PRESS_RIPPLE_SECONDS - theme::PRESS_RIPPLE_FADE_START_SECONDS))
            .clamp(0.0, 1.0) as f32;
        ripple.scale = theme::PRESS_RIPPLE_START_SCALE
            + (1.0 - theme::PRESS_RIPPLE_START_SCALE) * (1.0 - (1.0 - expand).powi(3));
        ripple.opacity = 1.0 - fade;
        changed = true;
        true
    });

    if !state.press_ripples.is_empty() {
        tx.wake_after(Duration::from_millis(16));
    }
    if changed {
        tx.animated();
    }
    changed
}
