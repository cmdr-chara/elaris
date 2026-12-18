// SPDX-License-Identifier: GPL-3.0-only

//! Snapshot summary and presentation counts.

use super::{metric_row, note, stat_label};
use crate::ui::performance_inspector::{State, model};
use crate::ui::theme::Theme;
use elaris_ui::performance::{FrameRecord, Metric, PresentationClassification};
use elaris_ui::tok::space;
use elaris_ui::{El, col};

pub(super) fn view(state: &State, theme: &Theme) -> El {
    let frames = state.frames();
    let animation_activity = frames
        .last()
        .map(|frame| format!("{} active tracks", frame.animations.active_tracks));
    let presentation = model::presentation_stats(state);
    let classification = presentation_classifications(frames);
    let invalidations = state
        .selected_browser()
        .and_then(|browser| browser.snapshot.windows.first())
        .map(|window| &window.invalidation_statistics);
    let capture_status = state.selected_browser().map_or_else(
        || "Unavailable".to_owned(),
        |browser| {
            if browser.enabled {
                format!("{} frames", frames.len())
            } else {
                format!("{} frames · recording stopped", frames.len())
            }
        },
    );
    let stats = col()
        .key("performance-overview-metrics")
        .w_full()
        .gap(space::S1)
        .children([
            metric_row(
                "Display target rate",
                model::refresh_rate_hz(state).map(|hz| format!("{hz:.2} Hz")),
                theme,
            ),
            metric_row(
                "Target frame budget",
                model::frame_budget_ms(state).map(|ms| model::format_ms(Some(ms))),
                theme,
            ),
            metric_row("CPU frame", stat_label(state, Metric::TotalCpu), theme),
            metric_row("Wall frame", stat_label(state, Metric::TotalWall), theme),
            metric_row(
                "GPU execution",
                stat_label(state, Metric::GpuExecution),
                theme,
            ),
            metric_row(
                "GPU render span",
                stat_label(state, Metric::GpuRenderPass),
                theme,
            ),
            metric_row(
                "Observed active frame rate",
                model::active_render_rate_fps(state).map(|fps| format!("{fps:.1} fps")),
                theme,
            ),
            metric_row(
                "Latest frame-start interval",
                frames
                    .last()
                    .and_then(|frame| model::duration_ms(frame.timings.frame_interval))
                    .map(|ms| model::format_ms(Some(ms))),
                theme,
            ),
            metric_row(
                "Frame scheduling delay",
                stat_label(state, Metric::RequestToProcessing),
                theme,
            ),
            metric_row(
                "Observed presentation cadence",
                stat_label(state, Metric::PresentationInterval),
                theme,
            ),
            metric_row(
                "Presentation target lateness",
                presentation.map(|stats| {
                    format!(
                        "mean {} · p50 {} · p95 {} · p99 {} · n={}",
                        model::format_signed_ms(Some(stats.mean_ms)),
                        model::format_signed_ms(Some(stats.median_ms)),
                        model::format_signed_ms(Some(stats.p95_ms)),
                        model::format_signed_ms(Some(stats.p99_ms)),
                        stats.samples
                    )
                }),
                theme,
            ),
            metric_row("Presentation classifications", classification, theme),
            metric_row("Animation activity", animation_activity, theme),
            metric_row(
                "Redraw frequency",
                invalidations
                    .and_then(|stats| stats.redraw_requests_per_second)
                    .map(|rate| format!("{rate:.2} requests/s")),
                theme,
            ),
            metric_row("Captured frames", Some(capture_status), theme),
        ]);
    col().w_full().gap(space::S3).child(stats).child(
        note(theme, "CPU submission, GPU render-pass execution, and presentation feedback are separate measurements. GPU and presentation values remain unavailable when the backend cannot report them."),
    )
}

fn presentation_classifications(frames: &[FrameRecord]) -> Option<String> {
    let mut counts = [0usize; 4];
    for classification in frames
        .iter()
        .filter_map(|frame| frame.presentation.classification)
    {
        counts[match classification {
            PresentationClassification::OnTime => 0,
            PresentationClassification::LateWithinRefresh => 1,
            PresentationClassification::LateOneOrMoreRefreshes => 2,
            _ => 3,
        }] += 1;
    }
    let samples = counts.iter().sum::<usize>();
    (samples > 0).then(|| {
        format!(
            "on time {} · <1 refresh late {} · ≥1 refresh late {} · other {} · n={samples}",
            counts[0], counts[1], counts[2], counts[3]
        )
    })
}
