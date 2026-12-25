// SPDX-License-Identifier: GPL-3.0-only

//! Switching, creating, editing and deleting spaces, and the sidebar swipe that pages between
//! them. The window's spaces themselves live in [`crate::browser::Browser`].

use elaris_session::spaces::{MAX_SPACES, SpaceId};
use elaris_ui::{TextEdit, Tx, WheelEvent};

use super::AppState;
use super::space_swipe::{Outcome, SpaceSwipe, Step};
use crate::platform::haptics::{self, Haptic};
use crate::ui::theme;

/// The popover that creates a space or edits one.
pub(crate) struct SpaceEditor {
    /// The space being edited, or `None` while creating one.
    pub(crate) target: Option<SpaceId>,
    pub(crate) name: TextEdit,
    pub(crate) separate_profile: bool,
    pub(crate) color: Option<String>,
    /// The provider the space searches with, by key, or `None` to follow the browser's.
    pub(crate) engine: Option<String>,
    /// Delete was pressed and awaits its confirmation.
    pub(crate) confirm_delete: bool,
    pub(crate) error: Option<String>,
}

/// What the window keeps about spaces besides the spaces themselves.
#[derive(Default)]
pub(crate) struct SpaceUi {
    pub(crate) menu_open: bool,
    pub(crate) editor: Option<SpaceEditor>,
    swipe: SpaceSwipe,
    /// A gesture replaced a swipe but bubbled to list scrolling, so it needs a commit.
    pub(super) settle_pending: bool,
    /// Pages the tab list is drawn shifted toward the next space while a swipe is under way.
    pub(crate) position: f32,
    /// The swipe passed the point where releasing commits, which has given its haptic.
    armed: bool,
    /// The ring at the edge is full, which has given its haptic.
    filled: bool,
    /// The space just left, drawn beside the new one while the strip settles onto it.
    pub(crate) trail: Option<SpaceId>,
    /// The side of the page the last swipe pulled a neighbour in from, `1` for the next space
    /// and `-1` for the previous, or `0` before any. The neighbour stays drawn, out of sight,
    /// while the page settles.
    pub(crate) ghost: isize,
}

impl SpaceUi {
    pub(crate) fn swiping(&self) -> bool {
        self.swipe.active()
    }

    fn reset_tracking(&mut self) {
        self.position = 0.0;
        self.armed = false;
        self.filled = false;
    }

    /// Focus loss can drop the lift event. Never commit a cancelled gesture.
    pub(super) fn cancel_swipe(&mut self) {
        self.swipe = SpaceSwipe::default();
        self.reset_tracking();
    }

    /// How far the tab list is pulled past the last space, in points, for a sidebar `width`
    /// wide: what the new-space feedback at the edge follows.
    pub(crate) fn pulled_past_last(&self, at_last: bool, width: f32) -> f32 {
        if at_last && self.position > 0.0 {
            self.position * width
        } else {
            0.0
        }
    }

    /// Draws the tab list as if a swipe were this far along, for screenshots.
    #[cfg(test)]
    pub(crate) fn set_position_for_capture(&mut self, position: f32) {
        self.position = position;
        self.ghost = position.signum() as isize;
    }
}

impl AppState {
    pub(crate) fn can_add_space(&self) -> bool {
        self.browser.spaces().can_create() || crate::profiles::opened().is_some()
    }

    pub(crate) fn making_space(&self) -> bool {
        self.spaces_ui
            .editor
            .as_ref()
            .is_some_and(|editor| editor.target.is_none())
    }

    /// Whether this window offers spaces: private windows keep none.
    pub(crate) fn has_spaces(&self) -> bool {
        !self.browser.private && !self.is_mini()
    }

    /// Puts `id` on screen and gives the page focus, arriving from the side it lies on.
    pub(crate) fn switch_space(&mut self, id: SpaceId, tx: &mut Tx) {
        self.switch_space_from(id, tx);
    }

    /// Puts `id` on screen. The strip of pages was drawn shifted by `position` and is now centred
    /// on `id`, so it carries on from where the swipe let go and the old page leaves beside it.
    fn switch_space_from(&mut self, id: SpaceId, tx: &mut Tx) {
        let left = self.browser.active_space();
        let [scrolled, _] = self.tab_drag.scroll_live().get();
        if !self.browser.focus_space(id) {
            return;
        }
        self.refresh_active_page();
        // The list being left keeps its place while it slides away; folders show flat there.
        tx.scroll_to_instant("space-trail", 0.0, scrolled);
        self.spaces_ui.menu_open = false;
        self.spaces_ui.trail = Some(left).filter(|left| *left != id);
        self.spaces_ui.ghost = 0;
        if self.spaces_ui.swiping() {
            self.spaces_ui.cancel_swipe();
        }
        self.close_space_editor();
        tx.animated();
        tx.motion(theme::SPACE_SETTLE);
        tx.focus(crate::ui::viewport::focus_key(&self.browser), false);
    }

    /// Puts the space `offset` places from the one on screen on screen, if there is one.
    pub(crate) fn switch_space_beside(&mut self, offset: isize, tx: &mut Tx) {
        if let Some(id) = self.neighbour_space(offset) {
            self.switch_space(id, tx);
        }
    }

    /// The space `offset` places from the one on screen, if there is one.
    pub(crate) fn neighbour_space(&self, offset: isize) -> Option<SpaceId> {
        (offset != 0)
            .then(|| {
                self.browser
                    .spaces()
                    .neighbour(self.browser.active_space(), offset)
            })
            .flatten()
    }

    /// Handles a wheel over the sidebar: a sideways trackpad swipe pages between spaces. Whether
    /// the sidebar took the event.
    pub(crate) fn space_swipe(&mut self, wheel: &WheelEvent, width: f32, tx: &mut Tx) -> bool {
        if !self.has_spaces() {
            return false;
        }
        let spaces = self.browser.spaces();
        let at = spaces.index_of(self.browser.active_space()).unwrap_or(0);
        let (before, after) = (at > 0, at + 1 < spaces.len());
        let was_swiping = self.spaces_ui.swiping();
        // Input can queue for a frame. Measure the fingers, not the callbacks draining it.
        let at_event = tx.input_time().unwrap_or_else(std::time::Instant::now);
        let step = self
            .spaces_ui
            .swipe
            .wheel_at(wheel, at_event, width, before, after);
        // A new gesture can replace a swipe without the previous lift reaching us.
        let replaced = was_swiping && !self.spaces_ui.swiping();
        if replaced {
            self.spaces_ui.reset_tracking();
            if step == Step::Pass {
                // A declined wheel does not rebuild the view. Let the list scroll and
                // have the same frame's poll settle the displaced strip.
                self.spaces_ui.settle_pending = true;
                tx.request_poll();
            }
        }
        // ELARIS_LOG=ui=trace shows every delta the sidebar is offered and what it made of it.
        elaris_core::log::trace!(
            "ui",
            "space swipe {:?} {:?} dx {:.1} dy {:.1} precise {} notch {} touch {} momentum {} -> {step:?}",
            wheel.phase,
            wheel.mods,
            wheel.dx,
            wheel.dy,
            wheel.precise,
            wheel.notch,
            wheel.touch,
            wheel.momentum,
        );
        match step {
            Step::Pass => false,
            Step::Swallow => {
                // Nothing drawn changes, unless this gesture just reset the swipe it replaced.
                if !replaced {
                    tx.live_only();
                }
                true
            }
            Step::Track { position } => {
                let armed = position.abs() > 0.5;
                if armed != self.spaces_ui.armed {
                    self.spaces_ui.armed = armed;
                    haptics::play(Haptic::Snap);
                }
                self.spaces_ui.position = position;
                // The ring filling is a threshold of its own, which the fingers feel.
                let at_last = at + 1 == spaces.len();
                let filled = self.spaces_ui.pulled_past_last(at_last, width)
                    >= crate::app::space_swipe::NEW_FILL;
                if filled && !self.spaces_ui.filled {
                    haptics::play(Haptic::Tap);
                }
                self.spaces_ui.filled = filled;
                let side = position.signum() as isize;
                // Ask once per gesture too: another space may be on this side since the last one.
                if position != 0.0 && (!was_swiping || side != self.spaces_ui.ghost) {
                    self.spaces_ui.ghost = side;
                    // The space's own list opens at the same tab, so nothing jumps as it lands.
                    if let Some(tab) = self
                        .neighbour_space(side)
                        .and_then(|id| self.browser.remembered_tab(id))
                    {
                        tx.scroll_into_view_in("space-ghost", format!("ghost-{}", tab.raw()));
                    }
                }
                // No `tx.instant()`: it would win a frame that also holds the lift, and snap it.
                // The strip follows the fingers on its own instant `offset_motion`.
                true
            }
            Step::End(outcome) => {
                match outcome {
                    Outcome::Stay => {
                        tx.animated();
                        tx.motion(theme::SPACE_SETTLE);
                    }
                    Outcome::NewSpace => {
                        tx.animated();
                        tx.motion(theme::SPACE_SETTLE);
                        self.open_space_editor(None, tx);
                    }
                    Outcome::Switch(offset) => {
                        if let Some(id) = self.neighbour_space(offset) {
                            self.switch_space_from(id, tx);
                        }
                    }
                }
                true
            }
        }
    }

    pub(crate) const SPACE_SEARCH_ENGINE_PICKER: &str = "space-search-engine";

    /// Opens the editor to create a space, or to edit `target`.
    pub(crate) fn open_space_editor(&mut self, target: Option<SpaceId>, tx: &mut Tx) {
        if !self.has_spaces() {
            return;
        }
        let existing = target.and_then(|id| self.browser.spaces().get(id).cloned());
        let creating = existing.is_none();
        let separate_profile = creating && crate::profiles::opened().is_some();
        if creating && !self.can_add_space() {
            self.toasts
                .show(tx, format!("A window holds up to {MAX_SPACES} spaces"));
            return;
        }
        let color = existing.as_ref().and_then(|space| space.color.clone());
        self.close_space_editor();
        self.spaces_ui.editor = Some(SpaceEditor {
            target: existing.as_ref().map(|space| space.id),
            separate_profile,
            name: TextEdit::new(existing.as_ref().map_or("", |space| space.name.as_str())),
            color,
            engine: existing
                .as_ref()
                .and_then(|space| space.search_engine.clone()),
            confirm_delete: false,
            error: None,
        });
    }

    /// Picks the provider the space being made or edited searches with.
    pub(crate) fn pick_space_engine(&mut self, engine: Option<String>) {
        if let Some(editor) = self.spaces_ui.editor.as_mut() {
            editor.engine = engine;
        }
    }

    pub(crate) fn close_space_editor(&mut self) {
        self.open_dropdown
            .take_if(|key| *key == Self::SPACE_SEARCH_ENGINE_PICKER);
        self.spaces_ui.editor = None;
    }

    pub(crate) fn dismiss_space_editor(&mut self) {
        // Escape on the trigger still reaches the editor, not the sibling menu panel.
        if self
            .open_dropdown
            .take_if(|key| *key == Self::SPACE_SEARCH_ENGINE_PICKER)
            .is_none()
        {
            self.close_space_editor();
        }
    }

    /// Creates the space, or saves the edit, and closes the editor. A new space comes on
    /// screen.
    pub(crate) fn save_space_editor(&mut self, tx: &mut Tx) {
        let Some(editor) = self.spaces_ui.editor.as_mut() else {
            return;
        };
        let name = editor.name.text.trim().to_owned();
        if name.is_empty() {
            editor.error = Some("Enter a space name.".into());
            return;
        }
        let (target, color, engine) = (editor.target, editor.color.clone(), editor.engine.clone());
        if target.is_none() && editor.separate_profile {
            let result = crate::profiles::opened()
                .ok_or_else(|| "Profiles are unavailable.".to_owned())
                .and_then(|host| Self::new_space_profile(host, &name, engine));
            match result {
                Ok(next) => {
                    crate::queue_browser_window(next, None);
                    self.close_space_editor();
                    self.spaces_ui.menu_open = false;
                    self.sync_profile_directory();
                }
                Err(error) => editor.error = Some(error),
            }
            return;
        }
        match target {
            Some(id) => {
                self.browser.rename_space(id, &name);
                self.browser.set_space_search_engine(id, engine);
                self.close_space_editor();
            }
            None => match self.browser.create_space(&name, color, engine) {
                Some(id) => {
                    self.switch_space(id, tx);
                }
                None => {
                    if let Some(editor) = self.spaces_ui.editor.as_mut() {
                        editor.error = Some(format!("A window holds up to {MAX_SPACES} spaces."));
                    }
                }
            },
        }
    }

    pub(super) fn new_space_profile(
        host: &crate::profiles::Profiles,
        name: &str,
        engine: Option<String>,
    ) -> Result<Self, String> {
        let profile = host.create(name).map_err(|error| error.to_string())?;
        let services = host.services(profile).map_err(|error| {
            if let Err(cleanup) = host.delete(profile) {
                return format!("{error}. Could not remove the new profile: {cleanup}");
            }
            error.to_string()
        })?;
        let mut next = Self::profile_window(services, None);
        let space = next.browser.active_space();
        next.browser.rename_space(space, name);
        next.browser.set_space_search_engine(space, engine);
        Ok(next)
    }

    /// Asks to delete the space being edited. Its tabs move to the space beside it.
    pub(crate) fn ask_delete_space(&mut self) {
        if let Some(editor) = self.spaces_ui.editor.as_mut() {
            editor.confirm_delete = true;
        }
    }

    pub(crate) fn cancel_delete_space(&mut self) {
        if let Some(editor) = self.spaces_ui.editor.as_mut() {
            editor.confirm_delete = false;
        }
    }

    pub(crate) fn delete_space_confirmed(&mut self, tx: &mut Tx) {
        let Some(target) = self
            .spaces_ui
            .editor
            .as_ref()
            .and_then(|editor| editor.target)
        else {
            return;
        };
        self.close_space_editor();
        if self.browser.delete_space(target).is_some() {
            self.spaces_ui.trail = None;
            tx.animated();
            tx.motion(theme::SPACE_SETTLE);
            tx.focus(crate::ui::viewport::focus_key(&self.browser), false);
        }
    }

    /// Moves a space `step` places in the dock, which does nothing at either end.
    pub(crate) fn move_space(&mut self, id: SpaceId, step: isize, tx: &mut Tx) {
        let Some(to) = self
            .browser
            .spaces()
            .index_of(id)
            .and_then(|at| at.checked_add_signed(step))
            .filter(|to| *to < self.browser.spaces().len())
        else {
            return;
        };
        self.browser.move_space(id, to);
        tx.animated();
        tx.motion(theme::SPACE_SETTLE);
    }

    /// Moves a tab to `space`, as the tab's menu asks.
    pub(crate) fn move_tab_to_space(
        &mut self,
        tab: crate::tab::TabId,
        space: SpaceId,
        tx: &mut Tx,
    ) {
        if self.browser.move_tab_to_space(tab, space) {
            tx.animated();
            tx.motion(theme::TAB_REORDER_MOTION);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elaris_ui::{Env, GesturePhase, Runtime};

    fn begin(dx: f32, dy: f32) -> WheelEvent {
        WheelEvent::new(dx, dy)
            .at(100.0, 300.0)
            .precise(true)
            .phase(GesturePhase::Began)
    }

    fn interrupted_swipe(interrupt: fn(&mut Runtime<AppState>)) {
        for reduced in [false, true] {
            let mut state = AppState::new(Some("elaris://history"));
            state.settings.glass_enabled = false;
            let first = state.browser.active_space();
            state.browser.create_space("Work", None, None).unwrap();
            state.browser.focus_space(first);
            let mut window = Runtime::new(state, crate::ui::view, (1080.0, 720.0), Env::default());
            window.poll = Some(crate::app::poll);
            window.set_system_reduced_motion(reduced);
            let key = format!("space-page-{}", first.raw());
            for _ in 0..10 {
                window.frame(0.016);
            }
            let ([home, ..], _) = window.presented(&key).unwrap();
            window.wheel_event(begin(-80.0, 0.0));
            window.frame(0.016);
            let ([shifted, ..], _) = window.presented(&key).unwrap();
            assert!(
                shifted < home - 30.0,
                "shifted {shifted}, home {home}, position {}",
                window.state.spaces_ui.position
            );
            interrupt(&mut window);
            window.frame(0.016);
            if !reduced {
                window.frame(1.0);
            }
            assert!(!window.state.spaces_ui.swiping());
            assert_eq!(window.state.spaces_ui.position, 0.0);
            assert!(!window.state.spaces_ui.settle_pending);
            let ([resting, ..], _) = window.presented(&key).unwrap();
            assert!(
                (resting - home).abs() < 0.5,
                "resting {resting}, home {home}"
            );
            assert_eq!(window.state.browser.active_space(), first);
        }
    }

    #[test]
    fn interrupted_swipe_on_focus_loss_settles_without_switching() {
        interrupted_swipe(|window| {
            window.update(|state, tx| crate::app::on_window_focus(state, false, tx));
        });
    }

    #[test]
    fn interrupted_swipe_on_new_vertical_gesture_returns_to_rest() {
        interrupted_swipe(|window| window.wheel_event(begin(0.0, 12.0)));
    }

    #[test]
    fn interrupted_swipe_on_new_undecided_gesture_returns_to_rest() {
        interrupted_swipe(|window| window.wheel_event(begin(-1.0, 0.0)));
    }
}
