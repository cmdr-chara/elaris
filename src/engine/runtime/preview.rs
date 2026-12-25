// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::thumbnails::{self, Sample};
use super::{TabId, Thumbnail, Update, View, ViewCommand};

const THUMBNAIL_INTERVAL: Duration = Duration::from_secs(10);
const THUMBNAIL_RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// How often scrolling resamples the page edge that the compact toolbar takes its colour from.
const EDGE_SAMPLE_INTERVAL: Duration = Duration::from_millis(200);
const SCROLL_PAUSE: Duration = Duration::from_millis(120);
const MAX_SCROLL_SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
enum EdgeRefresh {
    #[default]
    Idle,
    Requested,
    AwaitingPaint,
    Trailing,
}

/// Capture attempts stay on the engine thread; missing replies retry without blocking frames.
#[derive(Default)]
pub(super) struct ThumbnailCapture {
    last_attempt: Option<Instant>,
    awaiting_size: Option<(u32, u32)>,
    generation: u64,
    received: bool,
    settle_requested: bool,
    refresh: EdgeRefresh,
    scroll_pause: Option<Instant>,
}

impl ThumbnailCapture {
    fn invalidate(&mut self) {
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Self::default()
        };
    }

    /// The page moved, so what sits under the toolbar may have changed colour.
    pub(super) fn resample_edges(&mut self) {
        self.refresh = EdgeRefresh::Requested;
    }

    pub(super) fn begin_paint(&mut self) {
        if matches!(self.refresh, EdgeRefresh::AwaitingPaint) {
            self.refresh = EdgeRefresh::Trailing;
        }
    }

    fn refresh_deadline(&self) -> Option<Instant> {
        self.last_attempt
            .filter(|_| matches!(self.refresh, EdgeRefresh::Requested | EdgeRefresh::Trailing))
            .map(|last| {
                let earliest = last + EDGE_SAMPLE_INTERVAL;
                self.scroll_pause.map_or(earliest, |pause| {
                    pause.clamp(earliest, last + MAX_SCROLL_SAMPLE_INTERVAL)
                })
            })
    }

    fn requested(&mut self) {
        self.scroll_pause = None;
        self.generation = self.generation.wrapping_add(1);
        self.refresh = match self.refresh {
            EdgeRefresh::Requested => EdgeRefresh::AwaitingPaint,
            _ => EdgeRefresh::Idle,
        };
        self.settle_requested |= self.received && self.last_attempt.is_some();
        self.last_attempt = Some(Instant::now());
        self.received = false;
    }

    pub(super) fn completed(&mut self, received: bool) {
        self.received = received;
    }

    fn due(&self, visible: bool) -> bool {
        if let Some(at) = self.refresh_deadline() {
            return visible && Instant::now() >= at;
        }
        let interval = if self.received && self.settle_requested {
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

#[derive(Default)]
pub(super) struct Previews {
    cache: thumbnails::Cache,
    pending: HashMap<TabId, Instant>,
}

impl Previews {
    pub(super) fn refresh_timeout(&self) -> Option<Duration> {
        self.pending
            .values()
            .min()
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    pub(super) fn remove(&mut self, tab: TabId) {
        self.pending.remove(&tab);
        self.cache.remove(tab);
    }

    pub(super) fn restart(&mut self, tab: TabId, view: &mut View) {
        self.pending.remove(&tab);
        view.thumbnail_capture.invalidate();
    }

    pub(super) fn navigate(&mut self, tab: TabId, view: &mut View) {
        self.cache.remove(tab);
        self.restart(tab, view);
    }

    pub(super) fn before_command(&mut self, tab: TabId, view: &mut View, command: &ViewCommand) {
        if let ViewCommand::Mouse(event) = command
            && event.kind == super::MouseKind::Wheel
        {
            let capture = &mut view.thumbnail_capture;
            capture.resample_edges();
            if cfg!(target_os = "macos") && view.hosted {
                capture.scroll_pause = Some(Instant::now() + SCROLL_PAUSE);
                if let Some(at) = self.pending.get_mut(&tab)
                    && let Some(deadline) = capture.refresh_deadline()
                {
                    *at = deadline;
                }
            }
            return;
        }
        if command.invalidates_preview() {
            // Count the applied requests, rather than reading the UI's counter, which can
            // already include commands still in flight.
            view.preview_revision += 1;
            view.preview_committed = false;
            self.navigate(tab, view);
        } else if let ViewCommand::Resize { width, height, .. } = command {
            self.restart(tab, view);
            view.thumbnail_capture.awaiting_size = Some((*width as u32, *height as u32));
        } else if matches!(command, ViewCommand::SetZoom(_)) {
            self.restart(tab, view);
        }
    }

    pub(super) fn record(&mut self, tab: TabId, view: &View, sample: Sample) -> Option<Update> {
        view.thumbnail_update(tab, sample, &mut self.cache)
    }

    pub(super) fn after_paint(&mut self, tab: TabId, view: &View) {
        if let Some(at) = view.thumbnail_capture.refresh_deadline() {
            self.pending.insert(tab, at);
        } else if !self.pending.is_empty() {
            self.pending.remove(&tab);
        }
    }

    pub(super) fn hidden(&mut self, tab: TabId, view: &mut View) -> Option<Update> {
        let at = self.pending.remove(&tab)?;
        view.finish_refresh(tab, at, &mut self.cache)
    }

    pub(super) fn refresh(&mut self, views: &mut HashMap<TabId, View>, updates: &mut Vec<Update>) {
        if self.pending.is_empty() {
            return;
        }
        let now = Instant::now();
        for (tab, at) in self.pending.extract_if(|_, at| *at <= now) {
            if let Some(view) = views.get_mut(&tab)
                && view.visible
            {
                updates.extend(view.finish_refresh(tab, at, &mut self.cache));
            }
        }
    }
}

impl View {
    pub(super) fn request_snapshot(&mut self) -> Result<(), String> {
        self.thumbnail_capture.requested();
        self.view
            .request_snapshot(self.thumbnail_capture.generation)
    }

    pub(super) fn accepts_snapshot(&self, generation: u64) -> bool {
        self.preview_committed
            && generation == self.thumbnail_capture.generation
            && self.surface.preview_source.revision() == self.preview_revision
    }

    pub(super) fn sample_layout_ready(&mut self, frame: Option<&elaris::ladybird::Frame>) -> bool {
        let Some(size) = self.thumbnail_capture.awaiting_size else {
            return true;
        };
        let remote = cfg!(target_os = "macos") && self.hosted;
        if remote {
            self.thumbnail_capture.resample_edges();
        } else if !frame.is_some_and(|frame| {
            (frame.width, frame.height) == size && self.gate.matches_scale(frame.scale)
        }) {
            return false;
        }
        self.thumbnail_capture.awaiting_size = None;
        true
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) fn uses_snapshots(&self) -> bool {
        self.surface
            .gpu
            .as_ref()
            .is_some_and(|gpu| !gpu.shows_bitmap())
    }

    fn finish_refresh(
        &mut self,
        tab: TabId,
        at: Instant,
        cache: &mut thumbnails::Cache,
    ) -> Option<Update> {
        if self.thumbnail_capture.refresh_deadline() != Some(at)
            || !self.preview_committed
            || self.surface.preview_source.revision() != self.preview_revision
            || self.showing_fallback
            || self.laying_out.is_some()
        {
            return None;
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.uses_snapshots() {
            if self.visible
                && let Err(error) = request_thumbnail(self, true)
            {
                elaris_core::log::warn!("engine", "cannot refresh the preview: {error}");
            }
            return None;
        }
        let pixels = self.surface.pixels.clone();
        let sample = pixels
            .with_rgba(|w, h, rgba| self.sample_bitmap(w, h, rgba))
            .flatten()?;
        self.thumbnail_update(tab, sample, cache)
    }

    pub(super) fn sample_bitmap(&mut self, width: u32, height: u32, rgba: &[u8]) -> Option<Sample> {
        self.thumbnail_capture.requested();
        self.surface.note_edges(width, height, rgba);
        let sample = thumbnails::sample(width, height, rgba);
        self.thumbnail_capture.completed(sample.is_some());
        sample
    }

    fn thumbnail_update(
        &self,
        tab: TabId,
        sample: Sample,
        cache: &mut thumbnails::Cache,
    ) -> Option<Update> {
        let pixels = cache.store(tab, sample, &self.surface)?;
        Some(Update::Thumbnail(
            tab,
            Thumbnail {
                source: self.surface.preview_source.clone(),
                revision: self.preview_revision,
                pixels,
            },
        ))
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn request_thumbnail(view: &mut View, sample: bool) -> Result<(), String> {
    if sample && wants_thumbnail(view) {
        view.request_snapshot()?;
    }
    Ok(())
}

/// Whether the view's newest frame should refresh its thumbnail.
pub(super) fn wants_thumbnail(view: &View) -> bool {
    view.surface.preview_source.revision() == view.preview_revision
        && view.thumbnail_capture.due(view.visible)
}

#[cfg(test)]
mod tests {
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
        use super::{EDGE_SAMPLE_INTERVAL, ThumbnailCapture};
        use std::time::Instant;
        let mut capture = ThumbnailCapture::default();
        capture.requested();
        capture.completed(true);
        capture.resample_edges();
        assert!(!capture.due(true));
        capture.last_attempt = Some(Instant::now() - EDGE_SAMPLE_INTERVAL);
        assert!(capture.due(true));
        capture.requested();
        assert!(!capture.due(true));
    }

    #[test]
    fn a_scroll_capture_watches_for_one_more_paint_without_polling_an_idle_tab() {
        use super::{EDGE_SAMPLE_INTERVAL, ThumbnailCapture};
        use std::time::Instant;
        let mut capture = ThumbnailCapture::default();
        capture.resample_edges();
        capture.begin_paint();
        capture.requested();
        assert!(capture.refresh_deadline().is_none());
        capture.begin_paint();
        let at = capture.refresh_deadline().unwrap();
        assert!(!capture.due(true));
        for _ in 0..60 {
            capture.begin_paint();
            assert_eq!(capture.refresh_deadline(), Some(at));
        }
        capture.last_attempt = Some(Instant::now() - EDGE_SAMPLE_INTERVAL);
        assert!(capture.due(true));
        assert!(!capture.due(false));
        capture.requested();
        capture.begin_paint();
        assert!(capture.refresh_deadline().is_none());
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
    #[ignore = "requires a built Ladybird bridge and helper processes"]
    fn hiding_flushes_only_the_current_scroll_and_releases_its_wake() {
        use super::super::{Event, Runtime, TabId};
        use crate::engine::backend::Backend;
        use crate::engine::{Command, Surface, Update, ViewCommand};

        let profile = tempfile::tempdir().unwrap();
        let (mut runtime, _) = Runtime::start(profile.path().to_owned(), None).unwrap();
        let tab = TabId::from_raw(1);
        let surface = Surface {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            gpu: None,
            ..Default::default()
        };
        runtime.apply(Command::Open(tab, surface.clone(), false, 60.0.into(), 0));
        let arm = |runtime: &mut Runtime| {
            let view = runtime.views.get_mut(&tab).unwrap();
            view.preview_committed = true;
            view.thumbnail_capture.requested();
            view.thumbnail_capture.resample_edges();
            runtime.previews.after_paint(tab, view);
            assert!(runtime.previews.refresh_timeout().is_some());
        };
        surface
            .pixels
            .set(32, 18, [0, 128, 255, 255].repeat(32 * 18));
        arm(&mut runtime);
        let hide = Command::View(tab, ViewCommand::Visible(false));
        let update = runtime.apply(hide);
        assert!(runtime.previews.refresh_timeout().is_none());
        let Some(Update::Thumbnail(id, preview)) = update else {
            panic!("hiding left the preview at its pre-scroll position");
        };
        assert_eq!(id, tab);
        assert_eq!(
            &preview.get(&surface).unwrap().rgba()[..4],
            &[0, 128, 255, 255]
        );

        assert!(
            runtime
                .apply(Command::View(tab, ViewCommand::Visible(true)))
                .is_none()
        );
        arm(&mut runtime);
        surface.request_preview_invalidation();
        let hide = Command::View(tab, ViewCommand::Visible(false));
        assert!(runtime.apply(hide).is_none());
        assert!(runtime.previews.refresh_timeout().is_none());
        assert!(preview.get(&surface).is_none());
        runtime.apply(Command::View(tab, ViewCommand::Visible(true)));
        for command in [
            ViewCommand::Resize {
                width: 640,
                height: 360,
                scale: 1.0,
            },
            ViewCommand::SetZoom(125),
        ] {
            arm(&mut runtime);
            assert!(runtime.apply(Command::View(tab, command)).is_none());
            assert!(runtime.previews.refresh_timeout().is_none());
        }
        for event in [
            Event::Loading(false),
            Event::Navigation("about:blank".into()),
            Event::NavigationCommitted("about:blank".into()),
        ] {
            arm(&mut runtime);
            runtime.events.borrow_mut().push((tab.raw(), event));
            runtime.handle_events();
            assert!(runtime.previews.refresh_timeout().is_none());
        }
        arm(&mut runtime);
        runtime.apply(Command::View(tab, ViewCommand::Load("about:blank".into())));
        assert!(runtime.previews.refresh_timeout().is_none());
        arm(&mut runtime);
        runtime.close_view(tab);
        assert!(runtime.previews.refresh_timeout().is_none());
        runtime.close();
    }
}
