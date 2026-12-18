// SPDX-License-Identifier: GPL-3.0-only

//! Frame history, metric selection and virtualized rows.

mod detail;
mod graph;

use super::{choice_button, section_title};
use crate::ui::performance_inspector::{GraphMetric, State, model};
use crate::ui::theme::Theme;
use elaris_ui::performance::FrameRecord;
use elaris_ui::tok::{space, type_};
use elaris_ui::{El, ScrollSpec, col, el, row, text};
use elaris_ui_kit::Kit;

const FRAME_ROW_HEIGHT: f32 = 27.0;

pub(super) fn view(state: &State, theme: &Theme, kit: &Kit) -> El {
    let controls = row().w_full().center_y().gap(space::S1).children([
        graph_metric_button(state, kit, GraphMetric::Cpu, "CPU"),
        graph_metric_button(state, kit, GraphMetric::Wall, "Wall"),
        graph_metric_button(state, kit, GraphMetric::GpuExecution, "GPU execution"),
        graph_metric_button(state, kit, GraphMetric::GpuRenderPass, "GPU pass"),
    ]);
    let chart = graph::chart(state, theme);
    let list = frame_list(state, theme);
    col()
        .w_full()
        .gap(space::S3)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(section_title("Frame history", theme))
                .child(controls),
        )
        .child(chart)
        .child(detail::frame_detail(state, theme))
        .child(section_title("Captured frames", theme))
        .child(list)
}

fn graph_metric_button(state: &State, kit: &Kit, metric: GraphMetric, label: &'static str) -> El {
    choice_button(kit, label, state.graph_metric == metric, move |state| {
        state.graph_metric = metric;
    })
}

fn frame_list(state: &State, theme: &Theme) -> El {
    let frames = state.frames();
    let row_theme = FrameRowTheme {
        text: theme.text,
        muted: theme.text_muted,
        selection: theme.selection,
        window: theme.window,
    };
    let rows = col()
        .key("performance-frame-rows")
        .w_full()
        .growth(elaris_ui::GrowthSpec::default())
        .virtual_rows(
            frames.len(),
            FRAME_ROW_HEIGHT,
            |state: &State, index| state.frames()[index].frame_id.value().to_string().into(),
            move |state: &State, index| {
                let frame = state.frames()[index];
                frame_row(
                    &frame,
                    state.selected_frame == Some(frame.frame_id),
                    row_theme,
                )
            },
        );
    let columns = row()
        .w_full()
        .h(FRAME_ROW_HEIGHT)
        .center_y()
        .gap(space::S3)
        .children([
            text("Frame")
                .w(70.0)
                .font(type_::LABEL)
                .color(theme.text_muted),
            text("CPU")
                .w(92.0)
                .font(type_::LABEL)
                .color(theme.text_muted),
            text("Wall")
                .w(92.0)
                .font(type_::LABEL)
                .color(theme.text_muted),
            text("Target")
                .grow(1.0)
                .font(type_::LABEL)
                .color(theme.text_muted),
        ]);
    col().w_full().gap(space::S1).child(columns).child(
        col()
            .key("performance-frame-list-scroll")
            .w_full()
            .h(220.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(if frames.is_empty() {
                col().w_full().padding(space::S3).child(
                    text("No frames in this capture")
                        .font(type_::LABEL)
                        .color(theme.text_muted),
                )
            } else {
                rows
            }),
    )
}

#[derive(Clone, Copy)]
struct FrameRowTheme {
    text: elaris_ui::Color,
    muted: elaris_ui::Color,
    selection: elaris_ui::Color,
    window: elaris_ui::Color,
}

fn frame_row(frame: &FrameRecord, selected: bool, theme: FrameRowTheme) -> El {
    let id = frame.frame_id;
    let values = row()
        .w_full()
        .h(FRAME_ROW_HEIGHT)
        .center_y()
        .gap(space::S3)
        .py(space::S1)
        .px(space::S2)
        .fill(if selected {
            theme.selection.alpha(0.35)
        } else {
            theme.window
        })
        .children([
            text(model::frame_id_label(frame))
                .w(70.0)
                .font(type_::MONO_CAPTION.mono())
                .color(theme.text),
            text(model::format_ms(model::duration_ms(
                frame.timings.total_cpu,
            )))
            .w(92.0)
            .font(type_::MONO_CAPTION.mono())
            .color(theme.text),
            text(model::format_ms(model::duration_ms(
                frame.timings.total_wall,
            )))
            .w(92.0)
            .font(type_::MONO_CAPTION.mono())
            .color(theme.text),
            text(model::format_ms(
                frame
                    .refresh_interval
                    .map(|interval| interval.as_secs_f64() * 1000.0),
            ))
            .grow(1.0)
            .font(type_::MONO_CAPTION.mono())
            .color(theme.muted),
        ]);
    el().w_full()
        .h(FRAME_ROW_HEIGHT)
        .on_press(move |state: &mut State| state.select_frame(id))
        .child(values)
}
