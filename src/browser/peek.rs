// SPDX-License-Identifier: GPL-3.0-only

//! Owns the temporary page and transfers its existing view into the tab strip on promotion.

use super::split::Split;
use super::{Browser, Command, Tab, TabId, ViewCommand};

pub(crate) const OUTSET: f32 = 4.0;
pub(crate) const ACTION_SIZE: f32 = 32.0;
pub(crate) const ACTION_GAP: f32 = 8.0;

pub(crate) struct PeekState {
    pub(crate) page: Tab,
    pub(crate) extension: Option<ExtensionPopup>,
    /// The tab whose link opened this preview, kept when a link inside Peek replaces it.
    pub(crate) source: TabId,
    /// Click position relative to the entire content region, in logical points.
    pub(crate) origin: [f32; 2],
}

/// Ladybird keeps a popup within these CSS-pixel bounds, so the card and the engine's viewport
/// are held to the same ones.
const EXTENSION_POPUP_MIN: [f32; 2] = [25.0, 25.0];
const EXTENSION_POPUP_MAX: [f32; 2] = [800.0, 600.0];
/// What the card and its frame leave of the content region, and where the site-controls button
/// sits above it.
const EXTENSION_POPUP_MARGIN: [f32; 2] = [48.0, 96.0];

/// An extension uses the temporary page's surface and input routing, but owns its size.
pub(crate) struct ExtensionPopup {
    pub(crate) name: String,
    pub(crate) preferred: [f32; 2],
    pub(crate) bounds: Option<[f32; 4]>,
    /// Shown once the page has reported its size, so it never opens at a guess and then jumps.
    pub(crate) ready: bool,
    /// When to show it anyway, for a page that never reports a size.
    pub(crate) reveal_at: Option<f64>,
}

impl ExtensionPopup {
    /// The page's size, as the card shows it and the engine lays it out: what the page asked for,
    /// within Ladybird's limits and the room in the content region (the page scrolls past that).
    /// Both read this, so the viewport never waits on a layout pass to catch up with the card.
    pub(crate) fn size(&self, room: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|axis| {
            let most = EXTENSION_POPUP_MAX[axis]
                .min(room[axis] - EXTENSION_POPUP_MARGIN[axis])
                .max(EXTENSION_POPUP_MIN[axis]);
            self.preferred[axis].clamp(EXTENSION_POPUP_MIN[axis], most)
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Tab,
    Split,
}

pub(crate) struct Geometry {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Geometry {
    pub(crate) fn page_size(&self) -> [f32; 2] {
        [self.width, self.height]
    }
}

pub(crate) fn geometry([width, height]: [f32; 2]) -> Geometry {
    // Reserve matching margins so the detached controls fit without shifting the card.
    let panel_width = (width * 0.86).min((width - 2.0 * (ACTION_SIZE + ACTION_GAP)).max(0.0));
    Geometry {
        x: (width - panel_width) / 2.0,
        y: -OUTSET,
        width: panel_width,
        height: height + 2.0 * OUTSET,
    }
}

pub(crate) fn shift_only(mods: elaris_ui::Mods) -> bool {
    mods.shift && !(mods.cmd || mods.ctrl || mods.alt || mods.logo)
}

impl Browser {
    pub(crate) fn page(&self, id: TabId) -> Option<&Tab> {
        self.peek
            .as_ref()
            .map(|peek| &peek.page)
            .filter(|page| page.id() == id)
            .or_else(|| self.tab(id))
    }

    pub(crate) fn input_page(&self) -> Option<TabId> {
        self.peek
            .as_ref()
            .map(|peek| peek.page.id())
            .or(self.selection.active())
    }

    pub(super) fn open_peek(&mut self, source: TabId, url: String, request: u64) -> bool {
        let is_preview = self
            .peek
            .as_ref()
            .is_some_and(|peek| peek.page.id() == source);
        if (!is_preview && !self.visible_tabs().contains(&Some(source)))
            || !matches!(
                url.split_once(':').map(|(scheme, _)| scheme),
                Some("http" | "https" | "file")
            )
            || self.engine.is_none()
        {
            self.send(source, ViewCommand::DiscardPrepared(request));
            return false;
        }
        self.reset_input();
        let previous = self.peek.take();
        let opener = previous
            .as_ref()
            .filter(|old| old.page.id() == source)
            .map_or(source, |old| old.source);
        let [width, height] = self.window.viewport;
        let origin = self
            .peek_origin
            .take()
            .filter(|(owner, _)| *owner == source)
            .map_or([width / 2.0, height / 2.0], |(_, point)| point);
        let id = TabId::next();
        let mut page = Tab::new(id, url);
        page.engine.pending_load = None;
        page.loading = true;
        if let Some(engine) = &self.engine {
            if let Some(old) = &previous
                && old.page.engine.focused
            {
                engine.send(Command::View(old.page.id(), ViewCommand::Focus(false)));
            }
            engine.open(id, page.surface.clone(), self.private, self.display);
            page.engine.opened = true;
            if self.default_zoom != 100 {
                engine.send(Command::View(id, ViewCommand::SetZoom(self.default_zoom)));
            }
        }
        self.peek = Some(PeekState {
            page,
            extension: None,
            source: opener,
            origin,
        });
        self.sync_engine();
        // A replacement originating inside Peek still needs the previous view's descriptor.
        self.send(id, ViewCommand::LoadPrepared { source, request });
        if let Some(old) = previous {
            self.destroy_peek(old);
        }
        true
    }

    pub(crate) fn extension_popup(&self) -> Option<&ExtensionPopup> {
        self.peek.as_ref()?.extension.as_ref()
    }

    /// Adopt Ladybird's already running popup. No navigation or tab-strip entry is needed.
    pub(super) fn open_extension_popup(
        &mut self,
        source: TabId,
        request: u64,
        name: String,
    ) -> bool {
        if self.private || self.engine.is_none() || self.tab(source).is_none() {
            return false;
        }
        self.dismiss_peek();
        self.reset_input();
        let id = TabId::next();
        let mut page = Tab::new(id, "about:blank".into());
        page.engine.pending_load = None;
        page.zoom_override = Some(100);
        if let Some(engine) = &self.engine {
            self.view_setup()
                .open(&engine.batch(), &mut page, Some((source, request)));
        }
        // A late reply must release its native view without stealing focus from a new tab.
        if self.selection.active() != Some(source) {
            self.send_engine(Command::Close(id));
            id.release();
            return false;
        }
        self.peek = Some(PeekState {
            page,
            source,
            origin: [0.0; 2],
            extension: Some(ExtensionPopup {
                name,
                preferred: [320.0, 360.0],
                bounds: None,
                ready: false,
                reveal_at: None,
            }),
        });
        self.sync_engine();
        true
    }

    pub(crate) fn layout_extension_popup(&mut self, id: TabId, rect: [f32; 4]) {
        if let Some(popup) = self
            .peek
            .as_mut()
            .filter(|p| p.page.id() == id)
            .and_then(|p| p.extension.as_mut())
            && popup.bounds != Some(rect)
        {
            popup.bounds = Some(rect);
            self.sync_engine();
        }
    }

    pub(crate) fn dismiss_peek(&mut self) -> bool {
        if self.peek.is_none() {
            return false;
        }
        self.reset_input();
        if let Some(peek) = self.peek.take() {
            self.destroy_peek(peek);
        }
        true
    }

    fn destroy_peek(&self, peek: PeekState) {
        peek.page.id().release();
        if let Some(engine) = &self.engine {
            engine.send(Command::Close(peek.page.id()));
            engine.discard_tab_updates(peek.page.id());
        }
    }

    /// The split Add to Split View puts the Peek page in and its pane there, as
    /// [`Self::promote_peek`] lays it out. `None` when the page starts a split of its own beside
    /// the page on screen, on the right.
    pub(crate) fn peek_split_pane(&self) -> Option<(Split, usize)> {
        let source = self.peek.as_ref()?.source;
        let mut split = self.displayed_split()?;
        if split.panes[0].is_none() {
            split.panes.swap(0, 1);
        }
        let side = self.link_side_in(&split, source);
        Some((
            if side < split.pane_count {
                split
            } else {
                split.grown()
            },
            side,
        ))
    }

    pub(crate) fn promote_peek(&mut self, destination: Destination) -> Option<TabId> {
        if self.extension_popup().is_some() {
            return None;
        }
        self.reset_input();
        let PeekState { page, source, .. } = self.peek.take()?;
        let id = page.id();
        if page.committed_url != "about:blank" && page.error.is_none() {
            self.promoted_visit = Some((id, page.committed_url.clone(), page.title.clone()));
        }
        self.tabs.push(page);
        self.join_source_folder(id, source);
        self.apply_committed_zoom(id);
        self.bump_tab_membership_revision();
        self.mark_session_changed();
        match destination {
            Destination::Tab => {
                self.park_split();
                self.activate_tab(id);
            }
            Destination::Split => {
                // If the split picker was on the left, keep the existing right page on the left.
                if self.split.is_some_and(|split| split.panes[0].is_none()) {
                    self.swap_split();
                }
                self.place_split(id, self.link_side(source));
            }
        }
        Some(id)
    }

    /// Remembers where in tab `id`'s pane a Peek of its link starts, so the card grows from there.
    pub(crate) fn note_peek_origin(&mut self, id: TabId, point: [f32; 2]) {
        let [x, y] = if self.peek.as_ref().is_some_and(|peek| peek.page.id() == id) {
            let layout = geometry(self.window.viewport);
            [layout.x, layout.y]
        } else if let Some(split) = self.split
            && let Some(index) = split.panes().iter().position(|pane| *pane == Some(id))
        {
            let [x, y, _, _] = split.pane_rect(
                [0.0, 0.0, self.window.viewport[0], self.window.viewport[1]],
                index,
            );
            [x, y]
        } else {
            [0.0; 2]
        };
        self.record_peek_origin(id, [x + point[0], y + point[1]]);
    }

    pub(crate) fn record_peek_origin(&mut self, id: TabId, content_point: [f32; 2]) {
        self.peek_origin = Some((id, content_point));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Engine, FakeEngine, TabUpdate, Update};

    const TARGET: &str = "https://preview.example/";
    const SOURCE: &str = "https://source.example/";

    fn browser() -> (Browser, FakeEngine, TabId) {
        let mut browser = Browser::default();
        let (engine, fake) = Engine::fake();
        browser.connect(engine);
        let source = browser.open_tab(SOURCE).unwrap();
        browser.note_dark(false);
        browser.set_viewport([1000.0, 600.0]);
        browser.poll();
        fake.commands.try_iter().for_each(drop);
        (browser, fake, source)
    }

    fn open(browser: &mut Browser, fake: &FakeEngine, source: TabId, request: u64) -> TabId {
        fake.updates
            .send(Update::Peek(source, TARGET.into(), request))
            .unwrap();
        assert!(browser.poll().changed);
        browser.peek.as_ref().unwrap().page.id()
    }

    #[test]
    fn opens_a_temporary_page_without_recording_visits() {
        let (mut browser, fake, source) = browser();
        browser.note_peek_origin(source, [24.0, 38.0]);
        let preview = open(&mut browser, &fake, source, 1);
        assert_eq!(browser.tabs().len(), 1);
        assert_eq!(browser.selection.active(), Some(source));
        assert_eq!(browser.input_page(), Some(preview));
        assert_eq!(browser.peek.as_ref().unwrap().origin, [24.0, 38.0]);
        let commands: Vec<_> = fake.commands.try_iter().collect();
        assert!(matches!(commands.first(), Some(Command::Open(id, _, _, _, _)) if *id == preview));
        assert!(
            matches!(commands.last(), Some(Command::View(id, ViewCommand::LoadPrepared { source: from, request: 1 })) if *id == preview && *from == source)
        );
        fake.updates
            .send(Update::Tab(
                preview,
                TabUpdate::NavigationCommitted(TARGET.into()),
            ))
            .unwrap();
        fake.updates
            .send(Update::Tab(preview, TabUpdate::Title("Preview".into())))
            .unwrap();
        let polled = browser.poll();
        assert!(polled.committed.is_empty());
        assert!(polled.titles.is_empty());
        assert_eq!(browser.page(preview).unwrap().title, "Preview");
    }

    #[test]
    fn replacing_a_preview_loads_from_its_view_before_closing_it() {
        let (mut browser, fake, source) = browser();
        let first = open(&mut browser, &fake, source, 1);
        fake.commands.try_iter().for_each(drop);
        let second = open(&mut browser, &fake, first, 2);
        assert_ne!(first, second);
        let commands: Vec<_> = fake.commands.try_iter().collect();
        assert_eq!(
            commands[commands.len() - 2..],
            [
                Command::View(
                    second,
                    ViewCommand::LoadPrepared {
                        source: first,
                        request: 2
                    }
                ),
                Command::Close(first)
            ]
        );
        fake.updates
            .send(Update::Tab(first, TabUpdate::Title("Stale".into())))
            .unwrap();
        browser.poll();
        assert_ne!(browser.page(second).unwrap().title, "Stale");
        assert_eq!(browser.tabs().len(), 1);
    }

    #[test]
    fn dismisses_once_and_leaves_the_source_intact() {
        let (mut browser, fake, source) = browser();
        let preview = open(&mut browser, &fake, source, 1);
        fake.commands.try_iter().for_each(drop);
        assert!(browser.dismiss_peek());
        assert!(!browser.dismiss_peek());
        assert_eq!(
            fake.commands.try_iter().collect::<Vec<_>>(),
            [Command::Close(preview)]
        );
        assert_eq!(browser.input_page(), Some(source));
        assert_eq!(browser.tabs()[0].url, SOURCE);
        assert_eq!(browser.recent_tabs(), [source]);
    }

    #[test]
    fn promotes_the_same_live_view_into_a_tab_and_records_its_visit() {
        let (mut browser, fake, source) = browser();
        let preview = open(&mut browser, &fake, source, 1);
        fake.updates
            .send(Update::Tab(
                preview,
                TabUpdate::NavigationCommitted(TARGET.into()),
            ))
            .unwrap();
        browser.poll();
        let surface = browser.page(preview).unwrap().surface.clone();
        fake.commands.try_iter().for_each(drop);
        assert_eq!(browser.promote_peek(Destination::Tab), Some(preview));
        assert!(browser.peek.is_none());
        assert_eq!(browser.selection.active(), Some(preview));
        assert_eq!(browser.tabs().len(), 2);
        assert_eq!(browser.tab(preview).unwrap().surface, surface);
        assert_eq!(
            browser.poll().committed,
            [(preview, TARGET.into(), String::new())]
        );
        assert!(fake.commands.try_iter().all(|command| matches!(
            command,
            Command::View(
                _,
                ViewCommand::Resize { .. } | ViewCommand::Visible(_) | ViewCommand::Focus(_)
            )
        )));
    }

    #[test]
    fn promotes_to_the_right_pane_and_leaves_replaced_tabs_open() {
        let (mut browser, fake, source) = browser();
        let first = open(&mut browser, &fake, source, 1);
        assert_eq!(browser.promote_peek(Destination::Split), Some(first));
        assert_eq!(browser.visible_tabs(), [Some(source), Some(first)]);
        let second = open(&mut browser, &fake, first, 2);
        assert_eq!(browser.promote_peek(Destination::Split), Some(second));
        // A full split keeps the pane Peek opened from and replaces its neighbour.
        assert_eq!(browser.visible_tabs(), [Some(second), Some(first)]);
        assert_eq!(browser.selection.active(), Some(second));
        assert!(browser.tab(source).is_some());
        assert!(browser.peek.is_none());
    }

    #[test]
    fn promotes_to_the_right_when_the_left_pane_is_a_picker() {
        let (mut browser, fake, source) = browser();
        browser.begin_split(source, 1);
        assert_eq!(browser.visible_tabs(), [None, Some(source)]);
        let preview = open(&mut browser, &fake, source, 1);
        assert_eq!(browser.promote_peek(Destination::Split), Some(preview));
        assert_eq!(browser.visible_tabs(), [Some(source), Some(preview)]);
    }

    #[test]
    fn discards_unsupported_requests_and_reports_load_errors_inline() {
        let (mut browser, fake, source) = browser();
        fake.updates
            .send(Update::Peek(source, "javascript:void(0)".into(), 1))
            .unwrap();
        assert!(!browser.poll().changed);
        assert_eq!(
            fake.commands.try_iter().collect::<Vec<_>>(),
            [Command::View(source, ViewCommand::DiscardPrepared(1))]
        );
        let preview = open(&mut browser, &fake, source, 2);
        fake.updates
            .send(Update::Tab(preview, TabUpdate::LoadError("Offline".into())))
            .unwrap();
        assert!(browser.poll().changed);
        assert_eq!(
            browser.page(preview).unwrap().error.as_deref(),
            Some("Offline")
        );
        assert!(browser.active_tab().unwrap().error.is_none());
    }

    fn split_pair(browser: &mut Browser, source: TabId) -> TabId {
        let other = browser.open_tab("https://other.example/").unwrap();
        browser.place_split(other, 1);
        browser.activate_tab(source);
        assert_eq!(browser.visible_tabs(), [Some(source), Some(other)]);
        other
    }

    #[test]
    fn opening_in_a_new_tab_keeps_the_split_for_later() {
        for from_right in [false, true] {
            let (mut browser, fake, source) = browser();
            let other = split_pair(&mut browser, source);
            let from = if from_right { other } else { source };
            browser.activate_tab(from);
            let preview = open(&mut browser, &fake, from, 1);
            assert_eq!(browser.promote_peek(Destination::Tab), Some(preview));
            assert_eq!(browser.visible_tabs(), [Some(preview), None]);
            browser.activate_tab(from);
            assert_eq!(browser.visible_tabs(), [Some(source), Some(other)]);
        }
    }

    #[test]
    fn adding_to_a_split_below_the_limit_adds_a_pane() {
        for from_right in [false, true] {
            let (mut browser, fake, source) = browser();
            browser.split_view_limit = 3;
            let other = split_pair(&mut browser, source);
            let from = if from_right { other } else { source };
            browser.activate_tab(from);
            let preview = open(&mut browser, &fake, from, 1);
            assert_eq!(browser.promote_peek(Destination::Split), Some(preview));
            assert_eq!(
                browser.visible_tabs(),
                [Some(source), Some(other), Some(preview)]
            );
        }
    }

    #[test]
    fn the_promoted_pane_is_known_before_promotion() {
        let (mut browser, fake, source) = browser();
        browser.split_view_limit = 4;
        let other = split_pair(&mut browser, source);
        let third = browser.open_tab("https://third.example/").unwrap();
        assert!(browser.add_split_pane(false));
        browser.place_split(third, 2);
        browser.activate_tab(source);
        let preview = open(&mut browser, &fake, source, 1);
        let (expected, index) = browser.peek_split_pane().unwrap();
        assert_eq!(index, 3);

        assert_eq!(browser.promote_peek(Destination::Split), Some(preview));
        let split = browser.displayed_split().unwrap();
        assert_eq!(
            split.panes(),
            [Some(source), Some(other), Some(third), Some(preview)]
        );
        assert_eq!(split.panes()[index], Some(preview));
        let viewport = [0.0, 0.0, 1200.0, 800.0];
        assert_eq!(
            split.pane_rect(viewport, index),
            expected.pane_rect(viewport, index)
        );
    }

    #[test]
    fn adding_to_a_full_split_never_replaces_the_source_pane() {
        let (mut browser, fake, source) = browser();
        let other = split_pair(&mut browser, source);
        browser.activate_tab(other);
        let preview = open(&mut browser, &fake, other, 1);
        // A preview opened from inside Peek still belongs to the pane that opened the first one.
        let nested = open(&mut browser, &fake, preview, 2);
        assert_eq!(browser.promote_peek(Destination::Split), Some(nested));
        assert_eq!(browser.visible_tabs(), [Some(nested), Some(other)]);
        assert!(browser.tab(source).is_some());
    }
}
