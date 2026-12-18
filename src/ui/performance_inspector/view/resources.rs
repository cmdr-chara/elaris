// SPDX-License-Identifier: GPL-3.0-only

//! GPU diagnostics and recorder storage.

use super::{metric_row, note};
use crate::ui::performance_inspector::{self as inspector, State};
use crate::ui::theme::Theme;
use elaris_ui::performance::GpuResourceCounts;
use elaris_ui::tok::space;
use elaris_ui::{El, col};
use elaris_ui_kit::{Button, ButtonVariant, Kit};

pub(super) fn view(state: &State, theme: &Theme, kit: &Kit) -> El {
    let browser = state.selected_browser();
    let retained =
        browser.map(|browser| format_bytes(browser.snapshot.retained_frame_bytes as u64));
    let gpu = browser.map(|browser| browser.snapshot.gpu_resources);
    let enabled = browser.is_some_and(|browser| browser.snapshot.gpu_diagnostics_enabled);
    let control = Button::new(if enabled {
        "Disable GPU diagnostics"
    } else {
        "Enable GPU diagnostics"
    })
    .variant(ButtonVariant::GhostMuted)
    .disabled(browser.is_none())
    .on_press(inspector::toggle_gpu_diagnostics)
    .build(kit);
    let backend = browser
        .and_then(|browser| browser.snapshot.rendering_backend)
        .unwrap_or(if enabled {
            "Waiting for a sample"
        } else {
            "Disabled"
        });
    let unavailable = if enabled {
        support_message(gpu.and_then(|stats| stats.supported))
    } else {
        Some("Disabled".to_owned())
    };
    let current = gpu.and_then(|stats| stats.current);
    let peak = gpu.and_then(|stats| stats.peak);
    let latest_layer = state.frames().last().and_then(|frame| frame.layer_targets);

    let resource_value = |get: fn(GpuResourceCounts) -> u64| {
        unavailable
            .clone()
            .or_else(|| current.map(|counts| get(counts).to_string()))
    };
    let layer_count = unavailable
        .clone()
        .or_else(|| latest_layer.map(|stats| stats.live_targets.to_string()));
    let alloc_release = if let Some(message) = &unavailable {
        Some(message.clone())
    } else {
        gpu.map(|stats| {
            format!(
                "{} / {} sampled net changes",
                stats.sampled_allocations.textures + stats.sampled_allocations.buffers,
                stats.sampled_releases.textures + stats.sampled_releases.buffers
            )
        })
    };
    let estimated_bytes = |counts: Option<GpuResourceCounts>| {
        unavailable
            .clone()
            .or_else(|| support_message(gpu.and_then(|stats| stats.estimated_bytes_supported)))
            .or_else(|| counts.map(|counts| format_bytes(counts.estimated_tracked_bytes)))
    };
    let memory_allocations = unavailable
        .clone()
        .or_else(|| support_message(gpu.and_then(|stats| stats.memory_allocation_count_supported)))
        .or_else(|| current.map(|counts| counts.memory_allocations.to_string()));
    let rows = col().w_full().gap(space::S1).children([
        metric_row("Rendering backend", Some(backend.to_owned()), theme),
        metric_row("Recorder frame-history storage", retained, theme),
        metric_row(
            "Shared-device textures",
            resource_value(|counts| counts.textures),
            theme,
        ),
        metric_row(
            "Shared-device buffers",
            resource_value(|counts| counts.buffers),
            theme,
        ),
        metric_row(
            "Render pipelines",
            resource_value(|counts| counts.render_pipelines),
            theme,
        ),
        metric_row("GPU memory allocations", memory_allocations, theme),
        metric_row("Window layer targets", layer_count, theme),
        metric_row(
            "Layer-target bytes",
            latest_layer
                .filter(|_| unavailable.is_none())
                .map(|stats| format_bytes(stats.estimated_tracked_bytes))
                .or_else(|| unavailable.clone()),
            theme,
        ),
        metric_row(
            "Layer-target peak",
            latest_layer
                .filter(|_| unavailable.is_none())
                .map(|stats| {
                    format!(
                        "{} · {}",
                        stats.peak_live_targets,
                        format_bytes(stats.peak_estimated_tracked_bytes)
                    )
                })
                .or_else(|| unavailable.clone()),
            theme,
        ),
        metric_row(
            "Layer allocations / releases / reuses",
            latest_layer
                .map(|stats| {
                    format!(
                        "{} / {} / {}",
                        stats.allocations, stats.releases, stats.reuses
                    )
                })
                .or_else(|| unavailable.clone()),
            theme,
        ),
        metric_row("Shared texture/buffer changes", alloc_release, theme),
        metric_row(
            "Estimated shared-device bytes",
            estimated_bytes(current),
            theme,
        ),
        metric_row("Peak shared-device bytes", estimated_bytes(peak), theme),
        metric_row(
            "Glyph atlases and image caches",
            unavailable
                .clone()
                .or_else(|| Some("Included in shared texture counts; not separated".to_owned())),
            theme,
        ),
        metric_row(
            "Backend resource samples",
            if let Some(message) = &unavailable {
                Some(message.clone())
            } else {
                gpu.map(|stats| stats.sample_count.to_string())
            },
            theme,
        ),
    ]);
    col().w_full().gap(space::S3).child(control).child(rows).child(note(
        theme,
        "Shared-device counters include Elaris UI resources and wgpu import wrappers but do not identify physical residency or ownership by subsystem. External Ladybird surface allocations are not counted as Elaris-owned memory; atlases and image caches are not split out.",
    ))
}

fn support_message(supported: Option<bool>) -> Option<String> {
    match supported {
        Some(true) => None,
        Some(false) => Some("Unavailable on this backend".to_owned()),
        None => Some("Waiting for a sample".to_owned()),
    }
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{:.1} KiB", bytes as f64 / KIB)
    }
}
