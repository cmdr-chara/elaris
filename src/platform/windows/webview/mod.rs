// SPDX-License-Identifier: GPL-3.0-only

//! WebView2 controllers and callbacks belong to the window thread. Drain the usual engine
//! channels there, sharing one environment between the windows of a profile.
mod blocking;
mod events;
mod favicon;
mod view;

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use elaris_core::context::ProfileId;
use elaris_ui::{Tx, raw_window_handle::RawWindowHandle};
use webview2_com::CreateCoreWebView2EnvironmentCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Environment10,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{Error, HSTRING, Interface, PCWSTR, Result};

use crate::app::AppState;
use crate::engine::{self, Command, Engine, EngineChannels, Owner, TabUpdate, Update, ViewCommand};
use crate::profiles::ProfileServices;
use crate::tab::TabId;
use view::View;

thread_local! {
    static PROFILES: RefCell<HashMap<ProfileId, Runtime>> = RefCell::default();
}

type Pending<T> = Rc<OnceCell<Result<T>>>;

struct Runtime {
    engine: Engine,
    channels: EngineChannels,
    blocker: blocking::Blocker,
    environment: Pending<ICoreWebView2Environment10>,
    windows: HashSet<u64>,
    pages: HashMap<TabId, Page>,
    // Drop after WebView2 releases the environment and all controllers on this thread.
    _apartment: Option<Apartment>,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: each thread-local runtime balances one successful CoInitializeEx call.
        unsafe { CoUninitialize() };
    }
}

struct Page {
    private: bool,
    view: Option<Pending<View>>,
    queued: Vec<ViewCommand>,
    failed: bool,
}

pub(crate) fn connect(window: u64, owner: Owner, profile: &ProfileServices) -> Engine {
    PROFILES.with_borrow_mut(|profiles| {
        let runtime = profiles.entry(owner.profile).or_insert_with(|| {
            let (engine, channels) = Engine::channels();
            engine.wake_ui_for_commands();
            // SAFETY: this window thread owns the runtime. S_FALSE also needs a matching
            // CoUninitialize when another component already initialized the STA.
            let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok();
            let (environment, apartment) = match initialized {
                Ok(()) => (
                    environment(&profile.paths().profile_dir.join("WebView2")),
                    Some(Apartment),
                ),
                Err(error) => (Rc::new(OnceCell::from(Err(error))), None),
            };
            Runtime {
                engine,
                blocker: blocking::Blocker::new(profile, channels.updates.clone()),
                channels,
                environment,
                windows: HashSet::new(),
                pages: HashMap::new(),
                _apartment: apartment,
            }
        });
        runtime.windows.insert(window);
        runtime
            .engine
            .owned_by(owner)
            .leased_by(Some(profile.lease()))
    })
}

fn environment(directory: &Path) -> Pending<ICoreWebView2Environment10> {
    let pending = Pending::default();
    let ready = pending.clone();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
            let result = status.and_then(|()| env.ok_or_else(|| Error::from(E_POINTER))?.cast());
            let _ = ready.set(result);
            engine::wake_all_windows();
            Ok(())
        }));
    // SAFETY: the runtime initialized this STA. The loader copies the folder and retains
    // the completion handler until it posts the result to this thread.
    if let Err(error) = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(directory.as_os_str()),
            None,
            &handler,
        )
    } {
        let _ = pending.set(Err(error));
    }
    pending
}

pub(crate) fn close_window(window: u64) {
    PROFILES.with_borrow_mut(|profiles| {
        profiles.retain(|_, runtime| {
            runtime.windows.remove(&window);
            runtime.drain();
            !runtime.windows.is_empty()
        });
    });
}

pub(crate) fn focus_chrome(window_id: u64) {
    if let Some(window) = crate::app::native_window(window_id) {
        let _ = window.with_raw_handle(|handle| {
            if let RawWindowHandle::Win32(raw) = handle.as_raw() {
                view::focus_parent(HWND(raw.hwnd.get() as _));
            }
        });
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(window) = crate::app::native_window(state.window_id) else {
        return false;
    };
    window.with_raw_handle(|handle| {
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return false };
        let hwnd = HWND(raw.hwnd.get() as _);
        PROFILES.with_borrow_mut(|profiles| {
            let Some(runtime) = profiles.get_mut(&state.window_profile()) else { return false };
            runtime.drain();
            runtime.blocker.poll(&state.shared);
            let Some(env) = runtime.environment.get() else { return false };
            let panes = state.browser.visible_tabs();
            let mut changed = false;
            for (&id, page) in &mut runtime.pages {
                if state.browser.page(id).is_none() || page.failed {
                    continue;
                }
                let bounds = page_bounds(state, &panes, id);
                let result = match env {
                    Ok(env) => page.sync(env, hwnd, id, bounds, &runtime.channels, &runtime.blocker),
                    Err(error) => Err(error.clone()),
                };
                match result {
                    Ok(Some(view)) => changed |= view.poll_actions(state, tx),
                    Ok(None) => {}
                    Err(error) => {
                        page.failed = true;
                        page.view = None;
                        let message = format!("Cannot open this page. Check Microsoft Edge WebView2 Runtime. {error}");
                        elaris_core::log::error!("engine", "{message}");
                        let _ = runtime.channels.updates.send(Update::Tab(id, TabUpdate::Error(message)));
                        let _ = runtime.channels.updates.send(Update::Tab(id, TabUpdate::Loading(false)));
                    }
                }
            }
            changed
        })
    }).unwrap_or(false)
}

impl Runtime {
    fn drain(&mut self) {
        while let Ok(command) = self.channels.commands.try_recv() {
            match command {
                Command::Open(id, _, private, ..) => {
                    self.pages.insert(
                        id,
                        Page {
                            private,
                            view: None,
                            queued: Vec::new(),
                            failed: false,
                        },
                    );
                }
                Command::Close(id) => {
                    self.pages.remove(&id);
                }
                Command::CloseForReset(id, epoch) => {
                    self.pages.remove(&id);
                    let _ = self.channels.updates.send(Update::ViewReset(id, epoch));
                }
                Command::PreflightClose(id) => {
                    let _ = self.channels.updates.send(Update::CloseDecision(id, true));
                }
                Command::View(id, command) => {
                    if let Some(page) = self.pages.get_mut(&id) {
                        page.queue(command);
                    }
                }
                Command::Shutdown => self.pages.clear(),
                Command::GetContentBlockerLists(tab) => {
                    self.blocker.lists(tab, blocking::Edit::Read)
                }
                Command::AddContentBlockerSubscription { tab, url } => {
                    self.blocker.lists(tab, blocking::Edit::Subscribe(url));
                }
                Command::ImportContentBlockerList {
                    tab,
                    name,
                    contents,
                } => {
                    self.blocker
                        .lists(tab, blocking::Edit::Import(name, contents));
                }
                Command::RemoveContentBlockerList { tab, identifier } => {
                    self.blocker.lists(tab, blocking::Edit::Remove(identifier));
                }
                _ => {}
            }
        }
    }
}

impl Page {
    fn queue(&mut self, command: ViewCommand) {
        // WebView2's child HWND handles pointer, keyboard, scrolling and IME input directly.
        match command {
            ViewCommand::Load(_) | ViewCommand::Restore(_) => {
                self.failed = false;
                self.queued
                    .retain(|item| !matches!(item, ViewCommand::Load(_) | ViewCommand::Restore(_)));
            }
            ViewCommand::Reload
            | ViewCommand::ReloadBypassingCache
            | ViewCommand::SetZoom(_)
            | ViewCommand::Traverse(_)
            | ViewCommand::StopLoading
            | ViewCommand::SetMuted(_) => {}
            _ => return,
        }
        if !self.failed {
            self.queued.push(command);
        }
    }

    fn sync(
        &mut self,
        env: &ICoreWebView2Environment10,
        hwnd: HWND,
        id: TabId,
        bounds: Option<RECT>,
        channels: &EngineChannels,
        blocker: &blocking::Blocker,
    ) -> Result<Option<&View>> {
        if self.view.is_none() {
            self.view = Some(View::create(
                env,
                hwnd,
                id,
                self.private,
                channels.updates.clone(),
                blocker.rules.clone(),
            )?);
        }
        let Some(ready) = self.view.as_ref().and_then(|view| view.get()) else {
            return Ok(None);
        };
        let view = ready.as_ref().map_err(Clone::clone)?;
        view.place(hwnd, bounds)?;
        // A first load or immediate reload after editing filters needs the new rules.
        if !blocker.ready() {
            return Ok(Some(view));
        }
        for command in self.queued.drain(..) {
            view.apply(command)?;
        }
        Ok(Some(view))
    }
}

fn page_bounds(state: &AppState, panes: &[Option<TabId>], id: TabId) -> Option<RECT> {
    // Child HWNDs sit above the compositor. Yield to browser panels while they take input.
    if state.omnibox.open
        || (state.spaces_ui.menu_open && state.sidebar.collapsed)
        || state.spaces_ui.editor.is_some()
        || state.feedback.open
        || state.tab_switcher.is_some()
        || state.toolbar_customize.is_some()
        || state.context_menu().is_some()
        || state.downloads_open
        || state.shortcut_cheatsheet_open
        || state.site_permissions_open
        || state.bookmarks.editor.is_some()
        || state.zoom_menu.is_some()
        || state.translate_menu.is_some()
        || state.pane_menu.is_some()
        || state.content_blocking_dialog.is_some()
        || state.quit_confirmation
        || state.profile_editor
        || state.profile_picker_open
        || state.navigation_menu.is_some()
        || state.reload_menu.is_some()
        || state.pane_drag.is_some()
        || state.tab_drag.is_dragging()
    {
        return None;
    }
    let side = panes.iter().position(|tab| *tab == Some(id))?;
    let viewport = crate::ui::viewport::native_page_rect(state)?;
    let rect = state
        .browser
        .displayed_split()
        .map_or(viewport, |split| split.pane_rect(viewport, side));
    device_rect(rect, state.browser.scale())
}

fn device_rect([x, y, width, height]: [f32; 4], scale: f32) -> Option<RECT> {
    let pixel = |point: f32| (point * scale).round() as i32;
    let rect = RECT {
        left: pixel(x),
        top: pixel(y),
        right: pixel(x + width),
        bottom: pixel(y + height),
    };
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_stays_visible_beside_the_space_menu_but_yields_to_overlays() {
        let mut state = AppState::new(Some("https://example.com"));
        state.split_rect = [260.0, 6.0, 690.0, 620.0];
        let tab = state.browser.active_tab().unwrap().id();
        let bounds = |state: &AppState| page_bounds(state, &[Some(tab)], tab);
        assert!(bounds(&state).is_some());
        state.spaces_ui.menu_open = true;
        assert!(bounds(&state).is_some());
        state.sidebar.collapsed = true;
        assert!(bounds(&state).is_none());
        state.sidebar.collapsed = false;
        state.spaces_ui.menu_open = false;
        state.open_space_editor(Some(state.browser.active_space()), &mut Tx::default());
        assert!(bounds(&state).is_none());
        state.close_space_editor();
        assert!(bounds(&state).is_some());
    }
}
