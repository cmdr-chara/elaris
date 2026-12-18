// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::OsStr;
use std::time::{Duration, Instant};

use elaris::ladybird::GpuPoll;

use super::Verdict;
use super::View;
use super::thumbnails::{self, Sample};
use elaris_core::perf::{self, Count, Stage};

pub(super) const RETAINED_HIDDEN_FRAMES: usize = 2;
const FALLBACK_MAX_SIDE: u32 = 160;
const THUMBNAIL_INTERVAL: Duration = Duration::from_secs(10);
const THUMBNAIL_RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// How often scrolling resamples the page edge that the compact toolbar takes its colour from.
const SCROLL_SAMPLE_INTERVAL: Duration = Duration::from_millis(200);

/// Capture attempts stay on the engine thread; missing replies retry without blocking frames.
#[derive(Default)]
pub(super) struct ThumbnailCapture {
    last_attempt: Option<Instant>,
    received: bool,
    settle_requested: bool,
    scrolled: bool,
}

impl ThumbnailCapture {
    pub(super) fn invalidate(&mut self) {
        *self = Self::default();
    }

    /// The page moved, so what sits under the toolbar may have changed colour.
    pub(super) fn scrolled(&mut self) {
        self.scrolled = true;
    }

    fn requested(&mut self) {
        self.scrolled = false;
        self.settle_requested |= self.received && self.last_attempt.is_some();
        self.last_attempt = Some(Instant::now());
        self.received = false;
    }

    pub(super) fn completed(&mut self, received: bool) {
        self.received = received;
    }

    fn due(&self, visible: bool) -> bool {
        let interval = if self.scrolled {
            SCROLL_SAMPLE_INTERVAL
        } else if self.received && self.settle_requested {
            THUMBNAIL_INTERVAL
        } else {
            THUMBNAIL_RETRY_INTERVAL
        };
        visible
            && self
                .last_attempt
                .is_none_or(|last| last.elapsed() >= interval)
    }
}

pub(super) fn evict_frame(view: &mut View) -> bool {
    // A GPU frame costs no CPU memory to keep, and has no pixels to shrink.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if view
        .surface
        .gpu
        .as_ref()
        .is_some_and(|gpu| !gpu.shows_bitmap())
    {
        return false;
    }
    let Ok(Some(frame)) = view.view.frame() else {
        return false;
    };
    // Reuse the displayed bitmap only when it is still Ladybird's latest frame.
    let cached = if view.gate.check(frame.serial, frame.scale) == Verdict::Duplicate {
        view.surface.pixels.with_rgba(frame_fallback)
    } else {
        None
    };
    let (width, height, fallback) = match cached {
        Some(fallback) => fallback,
        None => {
            let Ok(rgba) = view.view.copy_frame(&frame) else {
                return false;
            };
            frame_fallback(frame.width, frame.height, &rgba)
        }
    };
    view.surface.pixels.set(width, height, fallback);
    view.showing_fallback = true;
    view.gate.forget_frame();
    true
}

fn frame_fallback(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let longest = u64::from(width.max(height));
    let side = u64::from(FALLBACK_MAX_SIDE).min(longest);
    let scaled = |size| (u64::from(size) * side / longest).max(1) as usize;
    let (w, h) = (scaled(width), scaled(height));
    let (width, height) = (width as usize, height as usize);
    let mut fallback = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = ((2 * y + 1) * height / (2 * h)) * width;
        for x in 0..w {
            let offset = (row + (2 * x + 1) * width / (2 * w)) * 4;
            fallback.extend_from_slice(&rgba[offset..offset + 4]);
        }
    }
    (w as u32, h as u32, fallback)
}

/// Shows the view's newest frame in its surface if the gate lets it through.
pub(super) fn show_frame(view: &mut View, sample: bool) -> Result<Option<Sample>, String> {
    if view.showing_fallback && !view.visible {
        return Ok(None);
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if view.surface.gpu.is_some() {
        return show_gpu_frame(view, sample);
    }
    let Some(frame) = view.view.frame()? else {
        return Ok(None);
    };
    let skipped = match view.gate.check(frame.serial, frame.scale) {
        Verdict::Show { skipped } => skipped,
        Verdict::Duplicate => {
            perf::count(Count::Duplicate, 1);
            return Ok(None);
        }
        Verdict::Stale => {
            perf::count(Count::Stale, 1);
            return Ok(None);
        }
    };
    show_bitmap(view, sample, &frame, skipped)
}

fn show_bitmap(
    view: &mut View,
    sample: bool,
    frame: &elaris::ladybird::Frame,
    skipped: u64,
) -> Result<Option<Sample>, String> {
    let rgba = perf::time(Stage::Copy, || view.view.copy_frame(frame))?;
    let thumbnail = if sample && wants_thumbnail(view) {
        view.thumbnail_capture.requested();
        view.surface.note_edges(frame.width, frame.height, &rgba);
        let thumbnail = thumbnails::sample(frame.width, frame.height, &rgba);
        view.thumbnail_capture.completed(true);
        thumbnail
    } else {
        None
    };
    view.surface.count_frame();
    view.timing.shown(frame.width, frame.height, skipped);
    view.gate.shown(frame.serial);
    view.showing_fallback = false;
    perf::time(Stage::Set, || {
        view.surface.pixels.set(frame.width, frame.height, rgba)
    });
    Ok(thumbnail)
}

/// Shows the view's newest frame from GPU memory: a copy Rune draws on macOS, and on Linux the
/// dmabuf itself, in the tab's own Wayland subsurface or drawn by Rune. On Linux, Ladybird can
/// also return a bitmap when it cannot share a dmabuf.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn show_gpu_frame(view: &mut View, sample: bool) -> Result<Option<Sample>, String> {
    // A macOS remote layer shows the Compositor's frames itself.
    #[cfg(target_os = "macos")]
    if view.hosted {
        show_hosted_frame(view, sample)?;
        return Ok(None);
    }
    if view.gpu_waiting {
        return Ok(None);
    }
    // Whether the frame is new comes before the copy, which takes one of few surfaces.
    let Some(cpu) = view.view.frame()? else {
        return Ok(None);
    };
    let skipped = match view.gate.check(cpu.serial, cpu.scale) {
        Verdict::Show { skipped } => skipped,
        Verdict::Duplicate => {
            perf::count(Count::Duplicate, 1);
            return Ok(None);
        }
        Verdict::Stale => {
            perf::count(Count::Stale, 1);
            return Ok(None);
        }
    };
    let frame = match perf::time(Stage::Copy, || view.view.gpu_frame())? {
        GpuPoll::Frame(frame) => frame,
        #[cfg(target_os = "linux")]
        GpuPoll::Bitmap => {
            let sample = show_bitmap(view, sample, &cpu, skipped)?;
            if let Some(gpu) = &view.surface.gpu {
                if !view.bitmap_requested && !gpu.shows_bitmap() {
                    elaris_core::log::warn!(
                        "engine",
                        "Ladybird returned a bitmap-only frame, switching to bitmaps"
                    );
                }
                gpu.set_bitmap(true);
                gpu.complete_bitmap(cpu.serial);
            }
            return Ok(sample);
        }
        GpuPoll::NoFrame => return Ok(None),
        GpuPoll::Busy => {
            // Rune's GPU still holds every surface; the engine tries again as it finishes one.
            view.gpu_waiting = true;
            return Ok(None);
        }
    };
    let thumbnail = if sample && wants_thumbnail(view) {
        view.thumbnail_capture.requested();
        thumbnail_of(view, &cpu)?
    } else {
        None
    };
    let Some(gpu) = view.surface.gpu.as_ref() else {
        return Err("a GPU frame arrived for a surface without a GPU".to_owned());
    };
    let (width, height, serial) = (frame.width, frame.height, frame.serial);
    #[cfg(target_os = "linux")]
    if view.bitmap_requested {
        // A frame queued before the switch can still arrive while we wait for fresh pixels.
        return Ok(None);
    }
    #[cfg(target_os = "linux")]
    if gpu.shows_bitmap() && view.hosted {
        gpu.set_hosted(true);
    }
    use super::super::gpu::Shown;
    match perf::time(Stage::Set, || gpu.show(frame))? {
        Shown::Rune => {}
        #[cfg(target_os = "linux")]
        Shown::RuneWaiting => {}
        #[cfg(target_os = "linux")]
        Shown::Subsurface => {}
        #[cfg(target_os = "linux")]
        Shown::Waiting => {
            view.gpu_waiting = true;
            return Ok(None);
        }
        #[cfg(target_os = "linux")]
        Shown::NeedsBitmap => {
            view.view.set_gpu_frames(false)?;
            view.bitmap_requested = true;
            return Ok(None);
        }
    }
    #[cfg(target_os = "linux")]
    gpu.set_bitmap(false);
    view.surface.count_frame();
    view.timing.shown(width, height, skipped);
    view.gate.shown(serial);
    view.showing_fallback = false;
    Ok(thumbnail)
}

/// A thumbnail of a GPU frame: read back from the bridge's copy on macOS, and on Linux, whose
/// dmabufs the CPU can't read, a snapshot that arrives as `Event::Snapshot`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn thumbnail_of(
    view: &mut View,
    frame: &elaris::ladybird::Frame,
) -> Result<Option<Sample>, String> {
    #[cfg(target_os = "linux")]
    {
        let _ = frame;
        view.view.request_snapshot(view.preview_revision)?;
        Ok(None)
    }
    #[cfg(target_os = "macos")]
    {
        let thumbnail = view.view.copy_frame(frame).ok().and_then(|rgba| {
            view.surface.note_edges(frame.width, frame.height, &rgba);
            thumbnails::sample(frame.width, frame.height, &rgba)
        });
        view.thumbnail_capture.completed(thumbnail.is_some());
        Ok(thumbnail)
    }
}

/// The Compositor showed a frame in the view's own layer, which the window server shows: the
/// window has nothing to draw. Its thumbnail follows the shared capture schedule and comes as
/// a snapshot (`Event::Snapshot`), since the frame is in no memory the engine can read.
#[cfg(target_os = "macos")]
fn show_hosted_frame(view: &mut View, sample: bool) -> Result<(), String> {
    if let Some(frame) = view.view.frame()? {
        // The first frame is what the window waits for before it cuts the layer's hole.
        if view.surface.frames() == 0 {
            view.surface.count_frame();
        }
        view.timing.shown(frame.width, frame.height, 0);
    }
    if sample && wants_thumbnail(view) {
        view.thumbnail_capture.requested();
        view.view.request_snapshot(view.preview_revision)?;
    }
    Ok(())
}

/// Whether the view's newest frame should refresh its thumbnail.
fn wants_thumbnail(view: &View) -> bool {
    view.surface.preview_source.revision() == view.preview_revision
        && view.thumbnail_capture.due(view.visible)
}

/// Development timing (`ELARIS_PERF`): the last frame shown, the oldest input not yet on screen,
/// and the newest size not yet on screen. Each view owns its timing so another view cannot
/// consume its pending samples.
#[derive(Default)]
pub(super) struct Timing {
    last_frame: Option<Instant>,
    pending_input: Option<Instant>,
    pending_resize: Option<((u32, u32), Instant)>,
}

impl Timing {
    pub(super) fn input(&mut self) {
        if perf::enabled() {
            self.pending_input.get_or_insert_with(Instant::now);
        }
    }

    pub(super) fn resized(&mut self, size: (u32, u32)) {
        if perf::enabled() {
            self.pending_resize = Some((size, Instant::now()));
        }
    }

    fn shown(&mut self, width: u32, height: u32, skipped: u64) {
        if !perf::enabled() {
            return;
        }
        perf::count(Count::Shown, 1);
        perf::count(Count::Skipped, skipped);
        self.record_frame((width, height), Instant::now(), perf::record);
    }

    fn record_frame(
        &mut self,
        size: (u32, u32),
        now: Instant,
        mut record: impl FnMut(Stage, Duration),
    ) {
        if let Some(last) = self.last_frame.replace(now) {
            record(Stage::FrameInterval, now - last);
        }
        if let Some(input) = self.pending_input.take() {
            record(Stage::InputToFrame, now - input);
        }
        if let Some((pending, since)) = self.pending_resize
            && pending == size
        {
            record(Stage::ResizeToFrame, now - since);
            self.pending_resize = None;
        }
    }
}

/// Hidden-frame eviction is on unless a development build sets `ELARIS_EVICT_HIDDEN_FRAMES=0`.
pub(super) fn eviction_enabled(setting: Option<&OsStr>) -> bool {
    setting.is_none_or(|value| value != "0")
}

#[cfg(test)]
mod tests {
    use super::eviction_enabled;
    use std::ffi::OsStr;

    #[test]
    fn a_frame_only_answers_its_own_views_pending_samples() {
        use super::{Duration, Instant, Stage, Timing};

        let start = Instant::now();
        let size = (800, 600);
        let mut first = Timing {
            last_frame: Some(start),
            pending_input: Some(start),
            pending_resize: Some((size, start)),
        };
        let mut second = Timing::default();
        second.record_frame(size, start + Duration::from_millis(5), |stage, _| {
            panic!("another view recorded {stage:?}")
        });
        let mut samples = Vec::new();
        let elapsed = Duration::from_millis(16);
        first.record_frame(size, start + elapsed, |stage, time| {
            samples.push((stage, time))
        });
        assert_eq!(
            samples,
            [
                (Stage::FrameInterval, elapsed),
                (Stage::InputToFrame, elapsed),
                (Stage::ResizeToFrame, elapsed),
            ],
        );
    }

    #[test]
    fn visible_previews_are_resampled_even_after_an_empty_or_dropped_reply() {
        use super::{THUMBNAIL_RETRY_INTERVAL, ThumbnailCapture};
        use std::time::Instant;
        let mut capture = ThumbnailCapture::default();
        assert!(capture.due(true));
        assert!(!capture.due(false));
        capture.requested();
        assert!(!capture.due(true));
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_RETRY_INTERVAL);
        assert!(capture.due(true));
        assert!(!capture.due(false));
        capture.requested();
        capture.completed(false);
        assert!(!capture.due(true));
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_RETRY_INTERVAL);
        assert!(capture.due(true));
    }

    #[test]
    fn scrolling_resamples_the_page_edge_sooner_than_the_idle_interval() {
        use super::{SCROLL_SAMPLE_INTERVAL, ThumbnailCapture};
        use std::time::Instant;
        let mut capture = ThumbnailCapture::default();
        capture.requested();
        capture.completed(true);
        capture.scrolled();
        assert!(!capture.due(true));
        capture.last_attempt = Some(Instant::now() - SCROLL_SAMPLE_INTERVAL);
        assert!(capture.due(true));
        capture.requested();
        assert!(!capture.due(true));
    }

    #[test]
    fn page_changes_capture_again_after_one_second_then_use_the_long_fallback() {
        use super::{THUMBNAIL_INTERVAL, THUMBNAIL_RETRY_INTERVAL, ThumbnailCapture};
        use std::time::Instant;
        let mut capture = ThumbnailCapture::default();
        capture.requested();
        capture.completed(true);
        capture.invalidate();
        // An older reply cannot consume the capture required by the page change.
        capture.completed(true);
        assert!(capture.due(true));
        assert!(!capture.due(false));
        capture.requested();
        capture.completed(true);
        assert!(!capture.due(true));
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_RETRY_INTERVAL);
        assert!(capture.due(true));
        assert!(!capture.due(false));
        capture.requested();
        capture.completed(true);
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_RETRY_INTERVAL);
        assert!(!capture.due(true));
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_INTERVAL);
        assert!(capture.due(true));
        assert!(!capture.due(false));
        capture.requested();
        capture.completed(true);
    }

    #[test]
    fn a_page_change_restarts_the_settle_capture() {
        use super::{THUMBNAIL_RETRY_INTERVAL, ThumbnailCapture};
        use std::time::Instant;
        let mut capture = ThumbnailCapture::default();
        capture.requested();
        capture.completed(true);
        capture.invalidate();
        assert!(capture.due(true));
        capture.requested();
        capture.completed(true);
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_RETRY_INTERVAL);
        assert!(capture.due(true));
    }

    #[test]
    fn failed_captures_do_not_consume_the_settle_capture() {
        use super::{THUMBNAIL_RETRY_INTERVAL, ThumbnailCapture};
        use std::time::Instant;
        let mut capture = ThumbnailCapture::default();
        capture.requested();
        capture.completed(false);
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_RETRY_INTERVAL);
        assert!(capture.due(true));
        capture.requested();
        capture.completed(true);
        capture.last_attempt = Some(Instant::now() - THUMBNAIL_RETRY_INTERVAL);
        assert!(capture.due(true));
    }

    #[test]
    fn hidden_frame_eviction_is_on_unless_set_to_zero() {
        assert!(eviction_enabled(None));
        assert!(!eviction_enabled(Some(OsStr::new("0"))));
        assert!(eviction_enabled(Some(OsStr::new(""))));
        assert!(eviction_enabled(Some(OsStr::new("1"))));
        assert!(eviction_enabled(Some(OsStr::new("true"))));
    }
}
