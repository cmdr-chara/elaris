// SPDX-License-Identifier: GPL-3.0-only

//! The Site Control Centre on macOS: a native `NSPopover` below the site controls button holding
//! Rune's [`site_permissions::content`]. AppKit draws its arrow and material, animates it in, out
//! and through size changes, and closes it on a click outside.
//!
//! It is one overlay for the app with its own copy of the site's presentation. A page change
//! applies to that copy at once, so the controls never wait on a window, and every edit queues
//! for the window that opened the popover, which applies it and sends the site back.

use std::cell::{Cell, RefCell};

use elaris_ui::{
    App, ColorScheme, Cx, El, NativePopover, OverlayHandle, OverlayInput, OverlayOptions,
    OverlaySpec, Tx,
};

use crate::app::AppState;
use crate::site_controls::{
    SiteControlAction, SiteControlEvent, SiteControlPresentation, SiteControlsPage,
};
use crate::ui::site_control_style as design;
use crate::ui::site_permissions::{self, Panel};
use crate::ui::theme;
use elaris_core::settings::Settings;

struct Popover {
    settings: Settings,
    /// The site shown, once there is one.
    site: Option<SiteControlPresentation>,
    page: SiteControlsPage,
    done: Option<SiteControlAction>,
}

/// What the overlay was last given, so a poll only sends what changed.
#[derive(Clone, PartialEq)]
struct Shown {
    popover: NativePopover,
    size: (f32, f32),
    settings: Settings,
    site: SiteControlPresentation,
    page: SiteControlsPage,
    done: Option<SiteControlAction>,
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
    /// Edits waiting for the owner, with the site each was made on.
    static EDITS: RefCell<Vec<(SiteControlEvent, SiteControlPresentation)>> =
        const { RefCell::new(Vec::new()) };
    /// The show AppKit closed by itself.
    static DISMISSED: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(crate) fn install(app: &mut App<AppState>) {
    // Each show gives it the size of the page it opens on.
    let spec = OverlaySpec::new(
        "Elaris site controls",
        (design::WIDTH, design::ROW_HEIGHT),
        view,
    )
    .options(OverlayOptions {
        input: OverlayInput::All,
        popover: Some(native([0.0; 4], ColorScheme::System)),
        ..OverlayOptions::default()
    });
    let handle = app.overlay(
        spec,
        Popover {
            settings: Settings::default(),
            site: None,
            page: SiteControlsPage::default(),
            done: None,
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
    let Some(site) = &popover.site else {
        return elaris_ui::el();
    };
    let theme = theme::for_settings(&popover.settings, cx.system_dark());
    let reduced = popover.settings.reduce_motion || cx.is_reduced_motion();
    let panel = Panel {
        site,
        page: popover.page,
        done: popover.done,
        theme: &theme,
        reduced,
    };
    elaris_ui::col()
        .w(design::WIDTH)
        .padding(design::PADDING)
        .child(site_permissions::content(&panel, edit))
}

fn edit(popover: &mut Popover, event: SiteControlEvent, tx: &mut Tx) {
    popover.page = event.page(popover.page);
    if let Some(site) = &popover.site {
        EDITS.with_borrow_mut(|edits| edits.push((event, site.clone())));
    }
    tx.animated();
    crate::engine::wake_all_windows();
}

/// Makes `window` the popover's owner; a window that had it closes its own on its next poll.
pub(crate) fn claim(window: u64) {
    HOST.with_borrow_mut(|host| {
        if let Some(host) = host
            && host.owner != Some(window)
        {
            host.hide();
            host.owner = Some(window);
        }
    });
}

/// Shows, moves, refreshes or hides the popover for `state`, applying its edits. Returns whether
/// the window's state changed.
pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    HOST.with_borrow_mut(|host| {
        let Some(host) = host else { return false };
        let window = state.window_id;
        if host.owner != Some(window) {
            // Another window took the popover.
            return std::mem::take(&mut state.site_permissions_open);
        }
        if DISMISSED.get().is_some_and(|show| show == host.showing) {
            DISMISSED.set(None);
            host.owner = None;
            host.shown = None;
            state.site_permissions_open = false;
            return true;
        }
        let edits = EDITS.take();
        let edited = !edits.is_empty();
        for (event, site) in edits {
            state.apply_site_control(event, &site, tx);
        }
        match state.site_controls_anchor {
            Some(anchor) if state.site_permissions_open => {
                let scheme = match state.browser.interface_dark() {
                    Some(true) => ColorScheme::Dark,
                    Some(false) => ColorScheme::Light,
                    None => ColorScheme::System,
                };
                let site = SiteControlPresentation::from_state(state);
                host.show(Shown {
                    popover: native(anchor, scheme),
                    size: site_permissions::size(&site, state.site_controls_page),
                    settings: state.settings_in_view(),
                    site,
                    page: state.site_controls_page,
                    done: state.site_action_done.map(|(action, _)| action),
                });
            }
            _ => host.hide(),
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
        if first || previous.as_ref().is_some_and(|p| p.size != next.size) {
            self.handle.resize(next.size);
        }
        self.handle.update(move |popover, tx| {
            AppState::apply_interface_font(tx, &next.settings.font);
            popover.settings = next.settings;
            popover.site = Some(next.site);
            popover.page = next.page;
            popover.done = next.done;
            tx.animated();
        });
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

/// A popover below `anchor`, the site controls button.
fn native(anchor: [f32; 4], scheme: ColorScheme) -> NativePopover {
    NativePopover::new(anchor).scheme(scheme)
}
