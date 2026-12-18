// SPDX-License-Identifier: GPL-3.0-only

//! Keep COM callbacks short. Browser state changes are consumed at the next UI poll.
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, ICoreWebView2, ICoreWebView2Controller,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, DocumentTitleChangedEventHandler, FocusChangedEventHandler,
    HistoryChangedEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    SourceChangedEventHandler, take_pwstr,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::core::{BOOL, PWSTR, Result};

use super::{popup, view::KeyPress};
use crate::engine::{self, TabUpdate, Update};
use crate::tab::TabId;

pub(super) fn listen(
    controller: &ICoreWebView2Controller,
    web: &ICoreWebView2,
    id: TabId,
    updates: Sender<Update>,
    actions: Sender<KeyPress>,
) -> Result<popup::Requests> {
    let send = move |event| {
        let _ = updates.send(event);
        engine::wake_all_windows();
    };
    let tab = {
        let send = send.clone();
        move |update| send(Update::Tab(id, update))
    };
    let mut token = 0;
    let popups = popup::listen(web, id, send.clone())?;
    let navigation = Rc::new(Cell::new(0));
    super::favicon::listen(web, tab.clone());
    // SAFETY: registrations and callbacks run on the controller's STA. Each getter writes a
    // fresh COM string, transferred once to take_pwstr. Close releases all registrations.
    unsafe {
        let started = tab.clone();
        let current = navigation.clone();
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    if elaris_session::internal::InternalRoute::is_internal_address(&url) {
                        args.SetCancel(true)?;
                        return Ok(());
                    }
                    // An attachment can start a navigation without changing Source.
                    // Only SourceChanged commits an address to session history.
                    let mut navigation_id = 0;
                    args.NavigationId(&mut navigation_id)?;
                    current.set(navigation_id);
                    started(TabUpdate::Loading(true));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let source = tab.clone();
        web.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(web) = sender {
                    let mut uri = PWSTR::null();
                    web.Source(&mut uri)?;
                    source(TabUpdate::NavigationCommitted(take_pwstr(uri)));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let title = tab.clone();
        web.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(web) = sender {
                    let mut text = PWSTR::null();
                    web.DocumentTitle(&mut text)?;
                    title(TabUpdate::Title(take_pwstr(text)));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let history = tab.clone();
        web.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(web) = sender {
                    let mut back = BOOL::default();
                    let mut forward = BOOL::default();
                    web.CanGoBack(&mut back)?;
                    web.CanGoForward(&mut forward)?;
                    history(TabUpdate::History {
                        back: back.as_bool(),
                        forward: forward.as_bool(),
                    });
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                let mut success = BOOL::default();
                if let Some(args) = args {
                    let mut navigation_id = 0;
                    args.NavigationId(&mut navigation_id)?;
                    if navigation_id != navigation.get() {
                        return Ok(());
                    }
                    args.IsSuccess(&mut success)?;
                }
                // The address bar can also initiate a download. Restore the
                // displayed URL without recording another history visit.
                if !success.as_bool()
                    && let Some(web) = sender
                {
                    let mut uri = PWSTR::null();
                    web.Source(&mut uri)?;
                    let source = take_pwstr(uri);
                    if !source.is_empty() && source != "about:blank" {
                        tab(TabUpdate::Navigation(source));
                    }
                }
                tab(TabUpdate::Loading(false));
                Ok(())
            })),
            &mut token,
        )?;
        controller.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                send(Update::Activate(id));
                Ok(())
            })),
            &mut token,
        )?;
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = Default::default();
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    || GetKeyState(VK_CONTROL.0.into()) >= 0
                    || GetKeyState(VK_MENU.0.into()) < 0
                {
                    return Ok(());
                }
                let mut key = 0;
                args.VirtualKey(&mut key)?;
                let Some(letter) = char::from_u32(key).filter(char::is_ascii_alphanumeric) else {
                    return Ok(());
                };
                let chord =
                    elaris_commands::typed_chord(letter, GetKeyState(VK_SHIFT.0.into()) < 0, false);
                if let Some(shortcut) = elaris_commands::shortcut(chord)
                    && !matches!(
                        shortcut,
                        crate::shortcuts::Shortcut::Find
                            | crate::shortcuts::Shortcut::FindNext
                            | crate::shortcuts::Shortcut::FindPrevious
                    )
                {
                    let mut status = Default::default();
                    args.PhysicalKeyStatus(&mut status)?;
                    args.SetHandled(true)?;
                    let _ = actions.send(KeyPress {
                        shortcut,
                        repeat: status.WasKeyDown.as_bool(),
                    });
                    engine::wake_all_windows();
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(popups)
}
