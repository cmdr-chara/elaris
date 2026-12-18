// SPDX-License-Identifier: GPL-3.0-only

//! Animation and invalidation activity over retained frames.

use super::{metric_row, note, section_title, stat_label};
use crate::ui::performance_inspector::{State, model};
use crate::ui::theme::Theme;
use elaris_ui::performance::{Metric, RedrawReason};
use elaris_ui::tok::space;
use elaris_ui::{El, col};

pub(super) fn animations(state: &State, theme: &Theme) -> El {
    let frames = state.frames();
    let latest = frames.last();
    let sum = |get: fn(&elaris_ui::performance::FrameRecord) -> u32| {
        frames.iter().map(get).map(u64::from).sum::<u64>()
    };
    let active = latest.map(|frame| frame.animations.active_tracks);
    let sources = elaris_ui::MotionSource::ALL.into_iter().filter_map(|source| {
        let mut started = 0u64;
        let mut retargeted = 0u64;
        let mut completed = 0u64;
        let mut cancelled = 0u64;
        let mut active = 0u64;
        let mut hidden = 0u64;
        for frame in frames {
            let stats = frame.animations.sources[source.id() as usize];
            started += u64::from(stats.tracks_started);
            retargeted += u64::from(stats.tracks_retargeted);
            completed += u64::from(stats.tracks_completed);
            cancelled += u64::from(stats.tracks_cancelled);
            active = active.max(u64::from(stats.active_tracks));
            hidden = hidden.max(u64::from(stats.hidden_active_tracks));
        }
        (started + retargeted + completed + cancelled + active > 0).then(|| {
            metric_row(
                source.name(),
                Some(format!("start {started} · retarget {retargeted} · complete {completed} · cancel {cancelled} · active peak {active} · hidden peak {hidden}")),
                theme,
            )
        })
    });
    let rows = col().w_full().gap(space::S1).children([
        metric_row(
            "Active tracks in latest frame",
            active.map(|active| active.to_string()),
            theme,
        ),
        metric_row(
            "Tracks started",
            Some(sum(|frame| frame.animations.tracks_started).to_string()),
            theme,
        ),
        metric_row(
            "Tracks retargeted",
            Some(sum(|frame| frame.animations.tracks_retargeted).to_string()),
            theme,
        ),
        metric_row(
            "Tracks completed",
            Some(sum(|frame| frame.animations.tracks_completed).to_string()),
            theme,
        ),
        metric_row(
            "Tracks cancelled",
            Some(sum(|frame| frame.animations.tracks_cancelled).to_string()),
            theme,
        ),
        metric_row(
            "Animation update time",
            stat_label(state, Metric::AnimationUpdate),
            theme,
        ),
        metric_row(
            "Animation redraw requests",
            Some(
                frames
                    .iter()
                    .map(|frame| {
                        u64::from(frame.invalidations.requests_for(RedrawReason::Animation))
                    })
                    .sum::<u64>()
                    .to_string(),
            ),
            theme,
        ),
    ]);
    col().w_full().gap(space::S3).child(rows)
        .child(section_title("Animation sources · retained frames", theme))
        .children(sources)
        .child(note(theme, "Source activity is counted from retained frames. Hidden-track counts are the peak observed for each source in this capture."))
}

pub(super) fn invalidation(state: &State, theme: &Theme) -> El {
    let frames = state.frames();
    let stats = state
        .selected_browser()
        .and_then(|browser| browser.snapshot.windows.first())
        .map(|window| &window.invalidation_statistics);
    let rows = col().w_full().gap(space::S1).children([
        metric_row(
            "Observed active render rate",
            model::active_render_rate_fps(state).map(|fps| format!("{fps:.1} fps")),
            theme,
        ),
        metric_row("Recorded frames", Some(frames.len().to_string()), theme),
        metric_row(
            "Invalidation frequency",
            stats
                .and_then(|stats| stats.redraw_requests_per_second)
                .map(|rate| format!("{rate:.2} requests/s")),
            theme,
        ),
        metric_row(
            "Total requests",
            stats.map(|stats| stats.total_requests.to_string()),
            theme,
        ),
        metric_row(
            "Coalesced requests",
            stats.map(|stats| stats.coalesced_requests.to_string()),
            theme,
        ),
        metric_row(
            "Layout / paint requests",
            stats.map(|stats| format!("{} / {}", stats.layout_requests, stats.paint_requests)),
            theme,
        ),
        metric_row(
            "External surface requests",
            stats.map(|stats| stats.external_surface_requests.to_string()),
            theme,
        ),
        metric_row(
            "Frames with / without active tracks",
            stats.map(|stats| {
                format!(
                    "{} / {}",
                    stats.frames_with_active_tracks, stats.frames_without_active_tracks
                )
            }),
            theme,
        ),
        metric_row(
            "Requests on active / idle frames",
            stats.map(|stats| {
                format!(
                    "{} / {}",
                    stats.requests_on_frames_with_active_tracks,
                    stats.requests_on_frames_without_active_tracks
                )
            }),
            theme,
        ),
    ]);
    let causes = stats
        .into_iter()
        .flat_map(|stats| stats.causes.iter())
        .filter(|cause| cause.requests > 0)
        .map(|cause| {
            metric_row(
                cause.reason.name(),
                Some(format!(
                    "{} requests · {} frames · {}",
                    cause.requests,
                    cause.frames,
                    cause.requests_per_second.map_or_else(
                        || "rate unavailable".to_owned(),
                        |rate| format!("{rate:.2}/s")
                    )
                )),
                theme,
            )
        });
    col().w_full().gap(space::S3).child(rows)
        .child(section_title("Request causes · retained frames", theme))
        .children(causes)
        .child(note(theme, "Cause counts describe Elaris UI redraw requests. External surface updates are tracked separately from browser-chrome paint."))
}
