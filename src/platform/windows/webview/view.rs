// SPDX-License-Identifier: GPL-3.0-only

use std::cell::Cell;
use std::sync::mpsc::{self, Receiver, Sender};

use webview2_com::CreateCoreWebView2ControllerCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_8, ICoreWebView2Controller, ICoreWebView2Environment10,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::IsChild;
use windows::core::{BOOL, Error, HSTRING, Interface, Result};

use super::{Pending, blocking, events};
use crate::app::AppState;
use crate::engine::{self, Update, ViewCommand};
use crate::shortcuts::Shortcut;
use crate::tab::TabId;

pub(super) enum Action {
    Shortcut(Shortcut),
    Open(String),
}

pub(super) struct View {
    controller: ICoreWebView2Controller,
    web: ICoreWebView2,
    parent: Cell<HWND>,
    bounds: Cell<Option<RECT>>,
    actions: Receiver<Action>,
}

/// Return keyboard input to the browser only if one of its own child windows has it.
pub(super) fn focus_parent(hwnd: HWND) {
    // SAFETY: the caller holds the live window on its owning UI thread.
    unsafe {
        if IsChild(hwnd, GetFocus()).as_bool() {
            let _ = SetFocus(Some(hwnd));
        }
    }
}

impl View {
    pub(super) fn create(
        env: &ICoreWebView2Environment10,
        hwnd: HWND,
        id: TabId,
        private: bool,
        updates: Sender<Update>,
        rules: blocking::Rules,
    ) -> Result<Pending<View>> {
        let pending = Pending::default();
        let ready = pending.clone();
        let environment = env.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |status, controller| {
                let result = status.and_then(|()| {
                    let controller = controller.ok_or_else(|| Error::from(E_POINTER))?;
                    // SAFETY: this callback runs on the creating STA, and the controller owns its web view.
                    let web = unsafe {
                        controller.SetIsVisible(false)?;
                        controller.CoreWebView2()?
                    };
                    let (sender, actions) = mpsc::channel();
                    let view = View {
                        controller,
                        web,
                        parent: Cell::new(hwnd),
                        bounds: Cell::new(None),
                        actions,
                    };
                    events::listen(&view.controller, &view.web, id, updates, sender)?;
                    blocking::listen(&view.web, &environment, rules)?;
                    Ok(view)
                });
                let _ = ready.set(result);
                engine::wake_all_windows();
                Ok(())
            },
        ));
        // SAFETY: the parent is borrowed from the live window on its STA. Never fall back to
        // an ordinary controller when the runtime cannot provide InPrivate mode.
        unsafe {
            let options = env.CreateCoreWebView2ControllerOptions()?;
            options.SetIsInPrivateModeEnabled(private)?;
            env.CreateCoreWebView2ControllerWithOptions(hwnd, &options, &handler)?;
        }
        Ok(pending)
    }

    pub(super) fn place(&self, hwnd: HWND, bounds: Option<RECT>) -> Result<()> {
        // SAFETY: called only on the owning STA with the current parent window.
        unsafe {
            if self.parent.get() != hwnd {
                self.controller.SetParentWindow(hwnd)?;
                self.parent.set(hwnd);
            }
            if self.bounds.get() == bounds {
                return Ok(());
            }
            if let Some(rect) = bounds {
                self.controller.SetBounds(rect)?;
            } else {
                focus_parent(hwnd);
            }
            self.controller.SetIsVisible(bounds.is_some())?;
            self.bounds.set(bounds);
        }
        Ok(())
    }

    pub(super) fn apply(&self, command: ViewCommand) -> Result<()> {
        // SAFETY: all interfaces remain on their creating STA. Navigate copies the URI.
        unsafe {
            match command {
                ViewCommand::Load(url) | ViewCommand::Restore(url) => {
                    self.web.Navigate(&HSTRING::from(url))
                }
                ViewCommand::Reload | ViewCommand::ReloadBypassingCache => self.web.Reload(),
                ViewCommand::StopLoading => self.web.Stop(),
                ViewCommand::Traverse(step @ (-1 | 1)) => {
                    // History may have changed since the browser enabled the command.
                    let mut available = BOOL::default();
                    if step < 0 {
                        self.web.CanGoBack(&mut available)?;
                        if available.as_bool() {
                            self.web.GoBack()?;
                        }
                    } else {
                        self.web.CanGoForward(&mut available)?;
                        if available.as_bool() {
                            self.web.GoForward()?;
                        }
                    }
                    Ok(())
                }
                ViewCommand::SetZoom(percent) => {
                    self.controller.SetZoomFactor(f64::from(percent) / 100.0)
                }
                ViewCommand::SetMuted(muted) => {
                    self.web.cast::<ICoreWebView2_8>()?.SetIsMuted(muted)
                }
                _ => Ok(()),
            }
        }
    }

    pub(super) fn poll_actions(&self, state: &mut AppState, tx: &mut elaris_ui::Tx) -> bool {
        let mut changed = false;
        for action in self.actions.try_iter() {
            match action {
                Action::Shortcut(shortcut) => crate::shortcuts::dispatch(state, shortcut, tx),
                Action::Open(url) => {
                    if let Ok(tab) = state.browser.open_tab(&url) {
                        state.activate(tab);
                    }
                }
            }
            changed = true;
        }
        changed
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: the thread-local owner releases all callbacks before dropping the controller.
        let _ = unsafe { self.controller.Close() };
    }
}
