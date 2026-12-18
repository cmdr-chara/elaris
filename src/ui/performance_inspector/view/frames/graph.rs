// SPDX-License-Identifier: GPL-3.0-only

//! Refresh-aware timing chart and interactive samples.

use crate::ui::performance_inspector::{
    GraphMetric, State,
    model::{self, GraphPoint},
};
use crate::ui::theme::Theme;
use elaris_ui::tok::{space, type_};
use elaris_ui::{El, col, el, row, text};

const GRAPH_HEIGHT: f32 = 112.0;

pub(super) fn chart(state: &State, theme: &Theme) -> El {
    let model::FrameGraph { points, scale_ms } = model::frame_graph(state, state.graph_metric);
    let Some(scale_ms) = scale_ms.filter(|_| points.iter().any(|point| point.value_ms.is_some()))
    else {
        return col().w_full().h(GRAPH_HEIGHT).center_y().child(
            text(empty_message(state))
                .font(type_::LABEL)
                .color(theme.text_muted),
        );
    };
    let scale = scale_ms as f32;
    let bars = row()
        .key("performance-frame-graph")
        .w_full()
        .h(GRAPH_HEIGHT)
        .gap(1.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], theme.separator)
        .children(points.iter().map(|point| graph_column(point, scale, theme)));
    col().w_full().gap(space::S2).child(bars).child(
        row().w_full().justify_between().children([
            text(format!("0–{scale_ms:.2} ms"))
                .font(type_::MONO_CAPTION.mono())
                .color(theme.text_muted),
            text(format!(
                "{} samples · target per frame",
                state.frames().len()
            ))
            .font(type_::LABEL)
            .color(theme.text_muted),
        ]),
    )
}

fn graph_column(point: &GraphPoint, scale_ms: f32, theme: &Theme) -> El {
    let selected = point.selected;
    let value = point
        .value_ms
        .map(|ms| ((ms as f32 / scale_ms) * GRAPH_HEIGHT).clamp(1.0, GRAPH_HEIGHT));
    let target_y = point
        .target_ms
        .map(|ms| GRAPH_HEIGHT - ((ms as f32 / scale_ms) * GRAPH_HEIGHT).clamp(0.0, GRAPH_HEIGHT));
    let selected_id = point.frame_id;
    let color = if point.expensive {
        theme.danger
    } else {
        theme.accent
    };
    let content = el().w_full().h_full().children(
        [
            target_y.map(|y| {
                el().absolute(0.0, y)
                    .w_full()
                    .h(1.0)
                    .fill(theme.text_muted.alpha(0.65))
            }),
            value.map(|height| {
                el().absolute(0.0, GRAPH_HEIGHT - height)
                    .w_full()
                    .h(height)
                    .fill(color)
            }),
        ]
        .into_iter()
        .flatten(),
    );
    col()
        .key(format!("frame-graph-{}", point.frame_id.value()))
        .grow(1.0)
        .h(GRAPH_HEIGHT)
        .fill(if selected {
            theme.selection.alpha(0.45)
        } else {
            theme.window
        })
        .child(content)
        .help(format!(
            "Frame {} · {} · target {}",
            point.frame_id.value(),
            model::format_ms(point.value_ms),
            model::format_ms(point.target_ms)
        ))
        .on_press(move |state: &mut State| state.select_frame(selected_id))
}

fn empty_message(state: &State) -> &'static str {
    if state.frames().is_empty() {
        return "No frame measurements captured";
    }
    match state.graph_metric {
        GraphMetric::GpuExecution => match state.selected_browser().map(|browser| {
            (
                browser.snapshot.gpu_diagnostics_enabled,
                browser.snapshot.gpu_execution_timing_supported,
            )
        }) {
            Some((false, _)) => "GPU diagnostics are disabled for this capture",
            Some((true, Some(false))) => {
                "GPU command-buffer timestamps are unsupported by this backend"
            }
            Some((true, Some(true))) => "No GPU command-buffer samples completed in this capture",
            _ => "GPU command-buffer timing capability is unknown until a frame is recorded",
        },
        GraphMetric::GpuRenderPass => match state.selected_browser().map(|browser| {
            (
                browser.snapshot.gpu_diagnostics_enabled,
                browser.snapshot.gpu_timing_supported,
            )
        }) {
            Some((false, _)) => "GPU diagnostics are disabled for this capture",
            Some((true, Some(false))) => {
                "GPU render-pass timestamps are unsupported by this backend"
            }
            Some((true, Some(true))) => "No GPU render-pass samples completed in this capture",
            _ => "GPU render-pass timing capability is unknown until a frame is recorded",
        },
        GraphMetric::Cpu | GraphMetric::Wall => {
            "Selected frame timing is unavailable in this capture"
        }
    }
}
