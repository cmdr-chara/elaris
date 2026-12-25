// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use elaris::engine_api::{FileDragStage, Key, MouseKind};
use elaris_ui::{
    GesturePhase, KeyEvent, MagnifyEvent, Mods, PointerButton, PointerMode, Tx, WheelEvent,
};

use super::swipe::{Direction, Step, SwipeView, Swipes};
use super::{Browser, TabId, ViewCommand};
use crate::input;

/// Wheel points per unit of Rune's Ctrl + wheel magnification (`MagnifyEvent::wheel`).
const PINCH_WHEEL: f32 = 200.0;
/// The page zoom change of one Ctrl + wheel notch, as Ctrl + and Ctrl - change it.
const ZOOM_STEP: i16 = 10;
/// Precise Ctrl + wheel points that count as one wheel notch.
const PRECISE_NOTCH: f32 = 40.0;

/// How long a page's pointer lock request waits for the host to hold the pointer before it is refused.
const POINTER_LOCK_WAIT: f64 = 2.0;

/// A page's pointer lock, from its request until the lock ends.
#[derive(Clone, Copy)]
pub(super) struct PageLock {
    tab: TabId,
    /// Whether the host holds the pointer and the page has been granted the lock.
    granted: bool,
    /// The clock time the request was first seen, for refusing one the host never applies.
    requested: Option<f64>,
}

#[derive(Default)]
pub(super) struct Held {
    pub(super) pane_origins: Vec<Option<[f32; 2]>>,
    pub(super) peek_origin: Option<[f32; 2]>,
    drag: Option<(TabId, i32)>,
    keys: Vec<(TabId, Option<elaris_ui::PhysicalKeyCode>, Key)>,
    swipes: Swipes,
    /// The tab a trackpad pinch has zoomed since its fingers touched down.
    pinch: Option<TabId>,
    /// Wheel notches Ctrl + wheel has turned toward the next page zoom step.
    zoom_wheel: f32,
    /// Whether Cmd was held when the last press began, which sends a popup to a mini window.
    pub(super) cmd_press: bool,
    /// The page's pointer lock, if it has asked for one.
    pub(super) pointer_lock: Option<PageLock>,
    /// The last point the pointer was over a page, where a locked pointer's clicks land.
    pub(super) pointer_point: [f32; 2],
}

impl Browser {
    pub(crate) fn layout_page_origin(&mut self, side: Option<usize>, [x, y, ..]: [f32; 4]) {
        let slot = match side {
            Some(index) => {
                if self.input.pane_origins.len() <= index {
                    self.input.pane_origins.resize(index + 1, None);
                }
                &mut self.input.pane_origins[index]
            }
            None => &mut self.input.peek_origin,
        };
        if *slot != Some([x, y]) {
            *slot = Some([x, y]);
            self.sync_engine();
        }
    }

    pub(crate) fn drag_pointer(
        &mut self,
        kind: MouseKind,
        point: [f32; 2],
        button: PointerButton,
        mods: Mods,
        clicks: u32,
    ) {
        if let Some(id) = self.selection.active() {
            self.drag_page(id, kind, point, button, mods, clicks);
        }
    }

    /// Sends the pointer event and returns whether the release can open Peek.
    pub(crate) fn drag_page(
        &mut self,
        id: TabId,
        kind: MouseKind,
        point: [f32; 2],
        button: PointerButton,
        mods: Mods,
        clicks: u32,
    ) -> bool {
        self.input.pointer_point = point;
        let bit = input::button_bit(button);
        if bit == 0 {
            return false;
        }
        if kind == MouseKind::Down {
            self.focus_extension_sidebar(
                self.extension_sidebar
                    .as_ref()
                    .is_some_and(|p| p.page.id() == id),
            );
            self.input.cmd_press = mods.cmd;
            // Pane clicks can be delivered before the next frame's focus poll.
            if self.split.is_some() {
                self.set_viewport_focus(true);
                self.sync_engine();
            }
            self.input.drag = Some((id, bit));
        }
        let Some((owner, held)) = self.input.drag else {
            return false;
        };
        if kind == MouseKind::Up || kind == MouseKind::Cancel {
            self.input.drag = None;
        }
        let through_peek = self.peek.is_some() && self.visible_tabs().contains(&Some(id));
        if owner != id || (self.input_page() != Some(id) && !through_peek) {
            self.cancel_pointer(owner);
            return false;
        }
        let peek_click = kind == MouseKind::Up
            && button == PointerButton::Primary
            && super::peek::shift_only(mods);
        if peek_click {
            self.note_peek_origin(id, point);
        }
        let changed = if matches!(kind, MouseKind::Down | MouseKind::Up) {
            bit
        } else {
            0
        };
        let buttons = if self.input.drag.is_some() { held } else { 0 };
        let event = input::pointer(
            kind,
            point,
            self.window.scale.get(),
            changed,
            buttons,
            mods,
            clicks,
        );
        self.send(id, ViewCommand::Mouse(event));
        peek_click
    }

    fn cancel_pointer(&mut self, id: TabId) {
        self.input.drag = None;
        self.send(
            id,
            ViewCommand::Mouse(input::pointer(
                MouseKind::Cancel,
                [0.0; 2],
                self.window.scale.get(),
                0,
                0,
                Mods::default(),
                0,
            )),
        );
    }

    pub(crate) fn hover_page(&mut self, id: TabId, kind: MouseKind, point: [f32; 2], mods: Mods) {
        self.input.pointer_point = point;
        if kind == MouseKind::Leave {
            if let Some(peek) = self.peek.as_mut().filter(|peek| peek.page.id() == id) {
                peek.page.clear_page_hover();
            } else if let Some(tab) = self.tab_mut(id) {
                tab.clear_page_hover();
            }
        }
        if self.input.drag.is_none() && self.accepts_pointer(id) {
            self.send(
                id,
                ViewCommand::Mouse(input::pointer(
                    kind,
                    point,
                    self.window.scale.get(),
                    0,
                    0,
                    mods,
                    0,
                )),
            );
        }
    }

    /// Sends the scroll to the page unless it is a history swipe. Returns whether the swipe just
    /// armed, for the view's haptic.
    /// Sends one stage of a file drag from another app to the page. `point` is in points.
    /// The page asked for the pointer (`locked`), or its lock ended. The host holds the pointer in
    /// `sync_pointer_lock`, which grants the lock once it does.
    pub(crate) fn page_pointer_lock(&mut self, id: TabId, locked: bool) {
        if !locked {
            if self.input.pointer_lock.is_some_and(|lock| lock.tab == id) {
                self.input.pointer_lock = None;
            }
            return;
        }
        if self.input_page() != Some(id) {
            // Only the page on screen can hold the pointer.
            self.send(id, ViewCommand::AnswerPointerLock(false));
            return;
        }
        if let Some(old) = self.input.pointer_lock.replace(PageLock {
            tab: id,
            granted: false,
            requested: None,
        }) && old.tab != id
        {
            self.send(old.tab, ViewCommand::ReleasePointerLock);
        }
    }

    /// Ends the page's pointer lock, as Escape does. Returns whether there was one.
    pub(crate) fn release_pointer_lock(&mut self) -> bool {
        let Some(lock) = self.input.pointer_lock.take() else {
            return false;
        };
        self.send(lock.tab, ViewCommand::ReleasePointerLock);
        true
    }

    /// Holds the pointer for a page's lock each frame: asks Rune for the pointer, grants the lock once Rune
    /// holds it, forwards the locked pointer's movement and clicks, and ends the lock when the page leaves,
    /// the window loses the pointer, Rune gives the pointer back, or the host never applies it.
    pub(crate) fn sync_pointer_lock(&mut self, clock: f64, tx: &mut Tx) {
        let [dx, dy] = tx.take_raw_pointer_motion();
        let clicks = tx.take_raw_pointer_buttons();
        if let Some(lock) = self.input.pointer_lock.as_mut() {
            lock.requested.get_or_insert(clock);
        }
        if let Some(lock) = self.input.pointer_lock {
            let refused =
                !lock.granted && clock - lock.requested.unwrap_or(clock) > POINTER_LOCK_WAIT;
            let given_back = lock.granted && !tx.pointer_mode().is_taken();
            if self.input_page() != Some(lock.tab) || !tx.window_visible() || refused || given_back
            {
                self.release_pointer_lock();
            } else {
                tx.set_pointer_mode(PointerMode::locked());
                if !lock.granted && tx.pointer_mode().is_taken() {
                    self.input.pointer_lock = Some(PageLock {
                        granted: true,
                        ..lock
                    });
                    self.send(lock.tab, ViewCommand::AnswerPointerLock(true));
                }
            }
        }
        let Some(lock) = self.input.pointer_lock else {
            // Nothing wants the pointer, so Rune lets go of it.
            tx.set_pointer_mode(PointerMode::FREE);
            return;
        };
        if !lock.granted {
            return;
        }
        let buttons = self.input.drag.map_or(0, |(_, held)| held);
        if dx != 0.0 || dy != 0.0 {
            let event = input::locked_motion(
                self.input.pointer_point,
                [dx, dy],
                self.window.scale.get(),
                buttons,
            );
            self.send(lock.tab, ViewCommand::Mouse(event));
        }
        let mods = tx.mods();
        for click in clicks {
            let kind = if click.pressed {
                MouseKind::Down
            } else {
                MouseKind::Up
            };
            let point = self.input.pointer_point;
            self.drag_page(lock.tab, kind, point, click.button, mods, 1);
        }
    }

    pub(crate) fn file_drag_page(
        &mut self,
        id: TabId,
        stage: FileDragStage,
        point: [f32; 2],
        mods: Mods,
        paths: Vec<PathBuf>,
    ) {
        if !self.accepts_pointer(id) {
            return;
        }
        let scale = self.window.scale.get();
        self.send(
            id,
            ViewCommand::FileDrag {
                stage,
                point: point.map(|v| input::device(v, scale)),
                modifiers: input::modifiers(mods),
                paths,
            },
        );
    }

    pub(crate) fn wheel_page(&mut self, id: TabId, mut wheel: WheelEvent) -> bool {
        if !self.accepts_pointer(id) {
            return false;
        }
        let step =
            self.input
                .swipes
                .wheel(id, &wheel, crate::platform::trackpad::natural_scrolling);
        match step {
            Step::Page => {}
            Step::Swallowed { armed_now } => return armed_now,
            Step::Release | Step::Navigate(..) => {
                wheel.dx = 0.0;
                wheel.dy = 0.0;
            }
        }
        let phase = input::wheel_phase(wheel.precise, wheel.phase, wheel.momentum);
        let mut event = input::wheel(
            [wheel.x, wheel.y],
            [wheel.dx, wheel.dy],
            wheel.precise,
            phase,
            self.window.scale.get(),
        );
        event.modifiers = input::modifiers(wheel.mods);
        event.buttons = self
            .input
            .drag
            .filter(|(owner, _)| *owner == id)
            .map_or(0, |(_, bits)| bits);
        self.send(id, ViewCommand::Mouse(event));
        if let Step::Navigate(id, direction) = step {
            match direction {
                Direction::Back => self.go_back(id),
                Direction::Forward => self.go_forward(id),
            };
        }
        false
    }

    /// Turns Ctrl + wheel into page zoom steps, as Ctrl + and Ctrl - take them: one per wheel
    /// notch, and one per notch's worth of a precise scroll. Returns the zoom change, if any.
    pub(crate) fn wheel_zoom_step(&mut self, magnify: MagnifyEvent) -> Option<i16> {
        // A precise scroll is `dy / 200` and counts linearly, so how it is split into events
        // doesn't change the total.
        let notches = magnify
            .ticks
            .unwrap_or(magnify.delta * PINCH_WHEEL / PRECISE_NOTCH);
        let held = &mut self.input.zoom_wheel;
        if *held != 0.0 && held.signum() != notches.signum() {
            *held = 0.0;
        }
        *held += notches;
        // Rounding error must not cost a notch: 0.999 still turns one step.
        let steps = (*held + 0.001 * held.signum()).trunc();
        if steps == 0.0 {
            return None;
        }
        *held -= steps;
        Some(steps as i16 * ZOOM_STEP)
    }

    /// Zooms the page's visual viewport for a trackpad pinch, as Ladybird's own UI does. Ctrl +
    /// wheel, which Rune also reports as a pinch, stays a wheel for the page.
    pub(crate) fn pinch_page(&mut self, id: TabId, magnify: MagnifyEvent, mods: Mods) {
        if magnify.wheel {
            let mut wheel =
                WheelEvent::new(0.0, magnify.delta * PINCH_WHEEL).at(magnify.x, magnify.y);
            wheel.mods = mods;
            self.wheel_page(id, wheel);
            return;
        }
        if magnify.phase == GesturePhase::Began {
            self.input.pinch = None;
        }
        if magnify.delta != 0.0 && self.accepts_pointer(id) {
            let continues = self.input.pinch == Some(id);
            let event = input::pinch(
                [magnify.x, magnify.y],
                magnify.delta,
                continues,
                mods,
                self.window.scale.get(),
            );
            self.input.pinch = Some(id);
            self.send(id, ViewCommand::Pinch(event));
        }
        if magnify.phase == GesturePhase::Ended {
            self.input.pinch = None;
        }
    }

    /// Ladybird finished a wheel event; returns whether that began a history swipe.
    pub(super) fn wheel_result(&mut self, id: TabId, used: bool) -> bool {
        let (back, forward) = self.tab(id).map_or((false, false), |tab| {
            (self.can_go_back(tab), tab.can_go_forward)
        });
        self.input
            .swipes
            .page_result(id, used, |direction| match direction {
                Direction::Back => back,
                Direction::Forward => forward,
            })
    }

    /// The history swipe in progress, if any.
    pub(crate) fn swipe(&self) -> Option<SwipeView> {
        self.input.swipes.view()
    }

    pub(crate) fn key(
        &mut self,
        event: &KeyEvent,
        pressed: bool,
        repeat: bool,
        physical: Option<elaris_ui::PhysicalKeyCode>,
    ) -> bool {
        let Some(id) = self.input_page().filter(|_| self.engine.is_some()) else {
            return false;
        };
        let pressed = if let elaris_ui::Key::Modifier { pressed, .. } = event.key {
            pressed
        } else {
            pressed
        };
        let Some(mut key) = input::key(event, pressed, repeat) else {
            return false;
        };
        let held = self.input.keys.iter().position(|(owner, code, logical)| {
            *owner == id
                && match physical {
                    Some(code_now) => *code == Some(code_now),
                    None => *logical == key.key,
                }
        });
        if pressed {
            if held.is_none() {
                if repeat {
                    return false;
                }
                self.input.keys.push((id, physical, key.key));
            }
        } else if let Some(index) = held {
            key.key = self.input.keys.swap_remove(index).2;
        } else {
            return false;
        }
        self.send(id, ViewCommand::Key(key));
        true
    }

    fn accepts_pointer(&self, id: TabId) -> bool {
        self.peek.as_ref().map_or_else(
            || {
                self.visible_tabs().contains(&Some(id))
                    || self
                        .extension_sidebar
                        .as_ref()
                        .is_some_and(|p| p.visible && p.page.id() == id)
            },
            |peek| peek.page.id() == id,
        )
    }

    // A tab can outlive its view. Neither a physical release nor a blur belongs to its successor.
    pub(super) fn forget_view_keys(&mut self, id: TabId) {
        self.input.keys.retain(|(owner, ..)| *owner != id);
    }

    pub(super) fn forget_all_keys(&mut self) {
        self.input.keys.clear();
    }

    // Wayland can take keyboard focus between a fullscreen shortcut and its release.
    #[cfg(target_os = "linux")]
    pub(super) fn release_window_keys(&mut self) {
        while let Some((id, _, key)) = self.input.keys.pop() {
            self.send(
                id,
                ViewCommand::Key(elaris::engine_api::KeyEvent {
                    key,
                    pressed: false,
                    modifiers: 0,
                    repeat: false,
                }),
            );
        }
    }

    pub(super) fn reset_input(&mut self) {
        if let Some((id, _)) = self.input.drag {
            self.cancel_pointer(id);
        }
        self.forget_all_keys();
        self.input.swipes.cancel();
        self.input.pinch = None;
        self.input.zoom_wheel = 0.0;
    }
}
