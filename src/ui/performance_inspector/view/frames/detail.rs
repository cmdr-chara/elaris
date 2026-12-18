// SPDX-License-Identifier: GPL-3.0-only

//! Timing and pipeline breakdown for the selected frame.

use crate::ui::performance_inspector::view::{metric_row, note, section_title};
use crate::ui::performance_inspector::{State, model};
use crate::ui::theme::Theme;
use elaris_ui::performance::{FrameRecord, PresentationClassification};
use elaris_ui::tok::space;
use elaris_ui::{El, col};

pub(super) fn frame_detail(state: &State, theme: &Theme) -> El {
    let Some(frame) = model::selected_frame(state) else {
        if let Some(selected) = state.selected_frame {
            return note(
                theme,
                &format!(
                    "Frame {} was evicted from the bounded 600-frame history.",
                    selected.value()
                ),
            );
        }
        return note(
            theme,
            "Select a graph sample or frame row to inspect its timing details.",
        );
    };
    col()
        .key("performance-frame-detail")
        .w_full()
        .gap(space::S2)
        .child(section_title("Selected frame", theme))
        .child(frame_metrics(frame, theme))
        .child(section_title("Pipeline stages · wall time", theme))
        .child(stage_table(frame, theme))
        .child(note(theme, "Pipeline stages can overlap or include nested work (for example, commit includes view and layout). Do not add stage durations to estimate the frame total."))
}

fn frame_metrics(frame: &FrameRecord, theme: &Theme) -> El {
    col().w_full().gap(space::S1).children([
        metric_row("Frame", Some(model::frame_id_label(frame)), theme),
        duration_row("CPU frame", frame.timings.total_cpu, theme),
        duration_row("Wall frame", frame.timings.total_wall, theme),
        duration_row("Target budget", frame.refresh_interval, theme),
        duration_row(
            "Request-to-processing delay",
            frame.timings.request_to_processing,
            theme,
        ),
        duration_row("Drawable acquisition", frame.timings.acquire, theme),
        duration_row("Submission (CPU)", frame.timings.gpu_submit, theme),
        duration_row("GPU execution", frame.gpu_execution, theme),
        duration_row("GPU render pass", frame.gpu_render_pass, theme),
        metric_row(
            "Redraw requests / coalesced",
            Some(format!(
                "{} / {}",
                frame.invalidations.total_requests, frame.invalidations.coalesced_requests
            )),
            theme,
        ),
        metric_row(
            "Active animation tracks",
            Some(frame.animations.active_tracks.to_string()),
            theme,
        ),
        metric_row(
            "Animation tracks started / retargeted / completed / cancelled",
            Some(format!(
                "{} / {} / {} / {}",
                frame.animations.tracks_started,
                frame.animations.tracks_retargeted,
                frame.animations.tracks_completed,
                frame.animations.tracks_cancelled
            )),
            theme,
        ),
        metric_row(
            "Presentation classification",
            frame.presentation.classification.map(|classification| {
                match classification {
                    PresentationClassification::OnTime => "On time",
                    PresentationClassification::LateWithinRefresh => "Late within one refresh",
                    PresentationClassification::LateOneOrMoreRefreshes => {
                        "At least one refresh late"
                    }
                    _ => "Other classification",
                }
                .to_owned()
            }),
            theme,
        ),
        metric_row(
            "Presentation target",
            model::timestamp_offset_ms(frame.presentation.target, frame.started.as_nanos())
                .map(|ms| model::format_signed_ms(Some(ms))),
            theme,
        ),
        metric_row(
            "Presentation feedback",
            model::timestamp_offset_ms(frame.presentation.presented, frame.started.as_nanos())
                .map(|ms| model::format_signed_ms(Some(ms))),
            theme,
        ),
        metric_row(
            "Animation active",
            Some(
                if frame.counters.animating {
                    "Yes"
                } else {
                    "No"
                }
                .to_owned(),
            ),
            theme,
        ),
        metric_row(
            "Rendering counters",
            Some(format!(
                "{} nodes · {} shaped · {} instances",
                frame.counters.nodes, frame.counters.shaped, frame.counters.instances
            )),
            theme,
        ),
    ])
}

fn stage_table(frame: &FrameRecord, theme: &Theme) -> El {
    let stages = frame.stages;
    let stage_rows = [
        ("Update", frame.timings.update),
        ("View", stages.view.map(|stage| stage.wall)),
        ("Commit", stages.commit.map(|stage| stage.wall)),
        ("Layout", stages.layout.map(|stage| stage.wall)),
        ("Text", stages.text.map(|stage| stage.wall)),
        ("Paint", stages.paint.map(|stage| stage.wall)),
        ("Apply", stages.apply.map(|stage| stage.wall)),
        ("Render prepare", frame.timings.render_prepare),
        ("Encode", frame.timings.encode),
        ("Present path", frame.timings.present_path),
    ];
    col().w_full().gap(space::S1).children(
        stage_rows
            .into_iter()
            .map(|(label, value)| duration_row(label, value, theme)),
    )
}

fn duration_row(label: &str, value: Option<std::time::Duration>, theme: &Theme) -> El {
    metric_row(
        label,
        model::duration_ms(value).map(|ms| model::format_ms(Some(ms))),
        theme,
    )
}
