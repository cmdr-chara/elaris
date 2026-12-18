// SPDX-License-Identifier: GPL-3.0-only

//! The split view's draggable dividers, which resize the panes on either side.
use crate::platform::haptics::{self, Haptic};

use crate::app::AppState;
use crate::browser::split;
use crate::ui::components::hover_highlight;
use crate::ui::theme::Theme;
use elaris_ui::{El, MotionSource, Phase, el};

pub(super) fn preview_divider(state: &AppState, theme: &Theme) -> El {
    notch(state, "split-divider".to_owned(), false, theme)
}

fn notch(state: &AppState, key: String, live: bool, theme: &Theme) -> El {
    let hovered = live && hover_highlight::hovered(state, &key);
    let handle = el()
        .key(key.clone())
        .w(split::DIVIDER)
        .h_full()
        .center()
        .diagnostic_animation_source(MotionSource::SplitView)
        .child(
            el().w(if hovered { 2.0 } else { 1.0 })
                .h(if hovered { 32.0 } else { 24.0 })
                .radius(1.0)
                .fill(if hovered {
                    theme.accent
                } else {
                    theme.overlay_border
                })
                .inert(),
        );
    if !live {
        return handle;
    }
    handle
        .cursor(elaris_ui::Cursor::ResizeColumn)
        .label("Resize split panes")
        .help("Drag to resize, double-click to even out")
        .on_hover_change(move |state: &mut AppState, inside, tx| {
            hover_highlight::update(state, &key, inside, tx);
        })
}

pub(super) fn live_divider(state: &AppState, key: String, index: usize, theme: &Theme) -> El {
    notch(state, key, true, theme).on_drag(move |state: &mut AppState, drag, tx| {
        if drag.phase == Phase::Down {
            if drag.clicks == 2 {
                state.browser.even_split();
                tx.animated();
            }
            if let Some(split) = state.browser.displayed_split()
                && let Some(start) = split.divider_position(state.browser.content_width(), index)
            {
                drag.data = start;
            }
        } else if !drag.cancelled() && drag.clicks < 2 {
            if state.browser.resize_split(index, drag.data + drag.dx) {
                haptics::play(Haptic::Snap);
            }
            tx.instant();
        }
    })
}
