// SPDX-License-Identifier: GPL-3.0-only

//! The Customize popover on macOS: a native `NSPopover` beside the sidebar holding Rune's
//! [`customize::panel`]. AppKit draws its arrow and material, animates it in, out and through
//! size changes, and closes it on a click outside.
//!
//! It is one overlay for the app with its own copy of the settings. An edit applies to that copy
//! at once, so the controls never wait on a window, and queues for the window that opened the
//! popover, which saves it and sends its settings back.

use std::cell::{Cell, RefCell};

use elaris_ui::{
    App, ColorScheme, Cx, El, NativePopover, OverlayHandle, OverlayInput, OverlayOptions,
    OverlaySpec, PopoverEdge, Side, Tx,
};

use crate::app::AppState;
use crate::ui::customize::{self, Change, Page};
use crate::ui::theme;
use elaris_core::settings::Settings;
use elaris_ui::TextEdit;

struct Popover {
    settings: Settings,
    page: Page,
    color_input: TextEdit,
}

/// What the overlay was last given, so a poll only sends what changed.
#[derive(Clone, PartialEq)]
struct Shown {
    popover: NativePopover,
    page: Page,
    settings: Settings,
}

struct Host {
    handle: OverlayHandle<Popover>,
    /// The window that opened the popover.
    owner: Option<u64>,
    shown: Option<Shown>,
    /// Counts shows, so a hide reported for an earlier one is ignored.
    showing: u64,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    /// Edits waiting for the owner to save them.
    static EDITS: RefCell<Vec<Change>> = const { RefCell::new(Vec::new()) };
    /// The show AppKit closed by itself.
    static DISMISSED: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(crate) fn install(app: &mut App<AppState>) {
    let settings = Settings::default();
    let spec = OverlaySpec {
        name: "Elaris customize",
        size: customize::size(Page::default()),
        edge: elaris_ui::ScreenEdge::Top,
        margin: 0.0,
        align: elaris_ui::Align::Start,
        inset: 0.0,
        interactive: true,
        view,
    }
    .options(OverlayOptions {
        input: OverlayInput::All,
        popover: Some(native(Side::Right, [0.0; 4], ColorScheme::System)),
        ..OverlayOptions::default()
    });
    let handle = app.overlay(
        spec,
        Popover {
            settings,
            page: Page::default(),
            color_input: TextEdit::default(),
        },
    );
    HOST.replace(Some(Host {
        handle,
        owner: None,
        shown: None,
        showing: 0,
    }));
}

fn view(popover: &Popover, cx: &mut Cx<Popover>) -> El {
    let settings = &popover.settings;
    let theme = theme::for_settings(settings, cx.system_dark());
    let reduced = settings.reduce_motion || cx.is_reduced_motion();
    elaris_ui::el().w_full().h_full().child(customize::panel(
        settings,
        customize::ColorInput {
            text: &popover.color_input,
            edit: edit_color_input,
            changed: color_input_changed,
        },
        popover.page,
        &theme,
        theme::CUSTOMIZE_PADDING,
        reduced,
        edit,
    ))
}

fn edit_color_input(popover: &mut Popover) -> &mut TextEdit {
    &mut popover.color_input
}

fn color_input_changed(popover: &mut Popover, tx: &mut Tx) {
    if let Some(color) = customize::parse_color_code_live(&popover.color_input.text) {
        let change = Change::Color(Some(color));
        change.apply(&mut popover.settings);
        EDITS.with_borrow_mut(|edits| edits.push(change));
        tx.animated();
        crate::engine::wake_all_windows();
    }
}

fn edit(popover: &mut Popover, change: Change, _: &mut Tx) {
    if let Change::Page(page) = change {
        popover.page = page;
    }
    change.apply(&mut popover.settings);
    EDITS.with_borrow_mut(|edits| edits.push(change));
    crate::engine::wake_all_windows();
}

/// Makes `window` the popover's owner; a window that had it closes its own on its next poll.
pub(crate) fn claim(window: u64, color_input: String) {
    HOST.with_borrow_mut(|host| {
        if let Some(host) = host
            && host.owner != Some(window)
        {
            host.hide();
            host.owner = Some(window);
            host.handle.update(move |popover, _| {
                popover.color_input = TextEdit::new(color_input);
            });
        }
    });
}

/// Shows, moves, refreshes or hides the popover for `state`, saving its edits. Returns whether
/// the window's state changed.
pub(crate) fn poll(state: &mut AppState) -> bool {
    HOST.with_borrow_mut(|host| {
        let Some(host) = host else { return false };
        let window = state.window_id;
        if host.owner != Some(window) {
            // Another window took the popover.
            return state.customize.take().is_some();
        }
        if DISMISSED.get().is_some_and(|show| show == host.showing) {
            DISMISSED.set(None);
            host.owner = None;
            host.shown = None;
            state.customize = None;
            return true;
        }
        let edits = EDITS.take();
        let edited = !edits.is_empty();
        for change in edits {
            state.apply_customize(change);
        }
        match state.customize {
            Some(open) => {
                if let Some(anchor) = open.screen_anchor {
                    let scheme = match state.browser.interface_dark() {
                        Some(true) => ColorScheme::Dark,
                        Some(false) => ColorScheme::Light,
                        None => ColorScheme::System,
                    };
                    let next = Shown {
                        popover: native(customize::side(state), anchor, scheme),
                        page: open.page,
                        settings: state.settings.clone(),
                    };
                    host.show(next);
                }
            }
            None => host.hide(),
        }
        edited
    })
}

impl Host {
    fn show(&mut self, next: Shown) {
        let previous = self.shown.replace(next.clone());
        if previous.as_ref() == Some(&next) {
            return;
        }
        let first = previous.is_none();
        if first || previous.as_ref().is_some_and(|p| p.popover != next.popover) {
            self.handle.set_popover(Some(next.popover));
        }
        if first || previous.as_ref().is_some_and(|p| p.page != next.page) {
            self.handle.resize(customize::size(next.page));
        }
        if first
            || previous
                .as_ref()
                .is_some_and(|p| p.settings != next.settings || p.page != next.page)
        {
            let (settings, page) = (next.settings, next.page);
            self.handle.update(move |popover, tx| {
                AppState::apply_interface_font(tx, &settings.font);
                popover.settings = settings;
                popover.page = page;
                // Edits the owner hasn't saved yet stay, so a control never steps back.
                for change in EDITS.with_borrow(Clone::clone) {
                    change.apply(&mut popover.settings);
                }
                tx.animated();
            });
        }
        if first {
            self.showing += 1;
            let show = self.showing;
            self.handle.show();
            // Queued with the show, so it waits for that show's hide.
            self.handle.after_hidden(move |_, _| {
                DISMISSED.set(Some(show));
                crate::engine::wake_all_windows();
            });
        }
    }

    fn hide(&mut self) {
        if self.shown.take().is_some() {
            self.showing += 1;
            self.owner = None;
            self.handle.hide();
        }
    }
}

fn native(side: Side, anchor: [f32; 4], scheme: ColorScheme) -> NativePopover {
    NativePopover::new(anchor)
        .edge(match side {
            Side::Top => PopoverEdge::Top,
            Side::Bottom => PopoverEdge::Bottom,
            Side::Left => PopoverEdge::Left,
            Side::Right => PopoverEdge::Right,
        })
        .scheme(scheme)
}
