// SPDX-License-Identifier: GPL-3.0-only

//! Opt-in material-style press feedback for interactive surfaces.

use std::time::Duration;

use elaris_ui::{Anim, El, PointerButton, Tx, el};

use crate::app::{AppState, PressRipple};

use super::theme::{self, Theme};

/// Adds the shared press ripple to an interactable. The ripple is absent unless this modifier is
/// applied, and is skipped when Reduce Motion is enabled.
pub(crate) fn attach(
    mut element: El,
    key: impl Into<String>,
    state: &AppState,
    theme: &Theme,
    corner_radius: f32,
    reduced_motion: bool,
) -> El {
    if reduced_motion {
        return element;
    }

    let key = key.into();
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
        element = element.child(
            el().key(format!("press-ripple-{}", ripple.id))
                .absolute(ripple.x - ripple.radius, ripple.y - ripple.radius)
                .size(diameter, diameter)
                .radius(ripple.radius)
                .scale(ripple.scale)
                .scale_motion(Anim::INSTANT)
                .opacity(ripple.opacity)
                .opacity_motion(Anim::INSTANT)
                .fill(theme.accent.alpha(theme::PRESS_RIPPLE_ALPHA))
                .inert()
                .a11y_hidden()
                .paint_order(-1),
        );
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
