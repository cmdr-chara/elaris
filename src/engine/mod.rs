// SPDX-License-Identifier: GPL-3.0-only

//! The Ladybird engine behind every tab, on a thread of its own so that nothing it does
//! (starting, running page work, copying frames, shutting down) blocks the UI thread. One engine
//! runs one Ladybird application with a view per tab. The browser sends it [`Command`]s and reads
//! back [`Update`]s, each naming its tab; frames go straight into the tab's [`Surface`], which Rune
//! draws from any thread. Without the `ladybird-bridge` feature, starting it reports why, so
//! `cargo run` works without Ladybird.
//!
//! - `commands` and `updates`: the two directions of the message protocol.
//! - `thread`: starting the thread, its loop, and finishing it as the process exits.
//! - `runtime`: Ladybird and its views, which only the engine thread touches.
//! - `frames`: which of Ladybird's frames are worth showing.

#[cfg(feature = "ladybird-bridge")]
mod backend;
#[cfg(any(test, feature = "ladybird-bridge"))]
mod bitmap;
mod commands;
mod frames;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod gpu;
mod owner;
#[cfg(feature = "ladybird-bridge")]
mod runtime;
#[cfg(feature = "ladybird-bridge")]
mod thread;
#[cfg(any(test, feature = "ladybird-bridge"))]
mod thumbnails;
mod updates;
#[cfg(target_os = "linux")]
pub(crate) mod wayland;

pub(crate) use commands::{
    Command, DownloadAction, ExtensionTarget, PRIVATE_PERMISSION_KINDS, PrivateForceDarkChange,
    PrivatePermissionChange, SessionCommand, SessionScope, ViewCommand,
};
use updates::hold;
pub(crate) use updates::{TabUpdate, Update, update_tab};

pub(crate) use owner::Owner;

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};

use elaris_ui::Pixels;

use crate::tab::TabId;

pub(crate) const THUMBNAIL_ASPECT: (u32, u32) = (16, 9);

/// Wakes the UI so it reads new updates.
pub(crate) type Notify = Arc<dyn Fn() + Send + Sync>;

static WINDOW_WAKERS: Mutex<Option<HashMap<u64, Notify>>> = Mutex::new(None);

pub(crate) fn register_window_waker(window: u64, notify: Notify) {
    let mut slot = WINDOW_WAKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    slot.get_or_insert_with(HashMap::new).insert(window, notify);
}

pub(crate) fn unregister_window_waker(window: u64) {
    if let Some(wakers) = WINDOW_WAKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        wakers.remove(&window);
    }
}

/// Whether pages are painted on the CPU because the GPU path failed (Linux).
pub(crate) fn cpu_fallback() -> bool {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return gpu::cpu_fallback();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    false
}

pub(crate) fn wake_all_windows() {
    let wakers = WINDOW_WAKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(wakers) = wakers.as_ref() {
        for notify in wakers.values() {
            notify();
        }
    }
}

/// Wakes the engine thread for new commands. Set once Ladybird has started; until then commands
/// wait in the queue, and the engine reads them as soon as it starts.
type Wake = Arc<OnceLock<Box<dyn Fn() + Send + Sync>>>;

/// Where the engine shows a tab's frames, shared between the two threads.
#[derive(Clone)]
pub(crate) struct Surface {
    /// The latest frame. The engine thread replaces it; Rune draws it.
    pub(crate) pixels: Pixels,
    /// Where GPU frames go instead of `pixels`, on platforms that share them with Rune's GPU.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) gpu: Option<gpu::GpuSurface>,
    /// Frames shown so far, which rises while the page animates.
    frames: Arc<AtomicU64>,
    /// The sRGB colour the page painted at its edges, packed with a marker bit (0: not yet known).
    background: Arc<AtomicU32>,
    /// The top edge can differ from the right and bottom edges used for resize fills.
    top_edge: Arc<AtomicU32>,
    pub(crate) preview_source: PreviewSource,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            pixels: Pixels::default(),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            gpu: gpu::enabled().then(gpu::GpuSurface::new),
            frames: Arc::default(),
            background: Arc::default(),
            top_edge: Arc::default(),
            preview_source: PreviewSource::default(),
        }
    }
}

impl Surface {
    #[cfg(all(target_os = "linux", any(test, feature = "ladybird-bridge")))]
    fn trim_hidden_buffers(&self) {
        if let Some(gpu) = &self.gpu {
            gpu.trim_buffers();
            if self.pixels.size() != (0, 0)
                && !gpu.shows_bitmap()
                && (gpu.native().latest().is_some() || gpu.subsurface_shown())
            {
                self.pixels.set(0, 0, Vec::new());
            }
        }
    }

    /// Whether the surface can show its frames in a layer the window server composites (macOS,
    /// unless `ELARIS_REMOTE_LAYERS=0`; a Wayland subsurface on Linux): each frame reaches the screen on the next refresh, with no
    /// copy and no redraw of the window's.
    pub(crate) fn hosts_layer(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.gpu.is_some() && gpu::remote_layers();
        #[cfg(target_os = "linux")]
        return self.gpu.as_ref().is_some_and(gpu::GpuSurface::can_host);
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        false
    }

    pub(crate) fn request_preview_invalidation(&self) {
        self.top_edge.store(0, Ordering::Relaxed);
        self.preview_source.0.fetch_add(1, Ordering::Relaxed);
    }

    /// What the page painted at its edges as of its last sampled frame, for the pane to show
    /// wherever the page has yet to fill it, falling back to `fallback`.
    pub(crate) fn background_or(&self, fallback: elaris_ui::Color) -> elaris_ui::Color {
        Self::decode_color(self.background.load(Ordering::Relaxed), fallback)
    }

    pub(crate) fn toolbar_background(&self, fallback: elaris_ui::Color) -> elaris_ui::Color {
        Self::decode_color(self.top_edge.load(Ordering::Relaxed), fallback)
    }

    fn decode_color(packed: u32, fallback: elaris_ui::Color) -> elaris_ui::Color {
        if packed == 0 {
            return fallback;
        }
        let [_, r, g, b] = packed.to_be_bytes();
        let channel = |value: u8| elaris_ui::color::srgb_decode(f32::from(value) / 255.0);
        elaris_ui::Color {
            r: channel(r),
            g: channel(g),
            b: channel(b),
            a: 1.0,
        }
    }

    /// Records the colour a frame's edges have. Engine thread.
    #[cfg(any(test, feature = "ladybird-bridge"))]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    fn note_edges(&self, width: u32, height: u32, rgba: &[u8]) {
        if let Some(color) = thumbnails::edge_color(width, height, rgba) {
            self.note_edge_color(color);
        }
    }

    #[cfg(any(test, feature = "ladybird-bridge"))]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    fn note_edge_color(&self, [r, g, b]: [u8; 3]) {
        self.background
            .store(u32::from_be_bytes([1, r, g, b]), Ordering::Relaxed);
    }

    pub(crate) fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    #[cfg_attr(not(any(test, feature = "ladybird-bridge")), allow(dead_code))]
    fn count_frame(&self) {
        self.frames.fetch_add(1, Ordering::Relaxed);
    }
}

/// Two surfaces are equal when they are the same surface.
impl PartialEq for Surface {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.frames, &other.frames)
    }
}

impl fmt::Debug for Surface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Surface")
    }
}

/// A one-shot quit acknowledgement. Compare channel identity for command equality in tests.
#[cfg(feature = "ladybird-bridge")]
#[derive(Debug)]
pub(crate) struct QuitCleanupReply(Arc<Sender<Result<(), String>>>);

#[cfg(feature = "ladybird-bridge")]
impl PartialEq for QuitCleanupReply {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

static PROCESS_ENGINE: OnceLock<Result<(std::path::PathBuf, Engine), String>> = OnceLock::new();

/// Identifies both an engine surface and the UI navigation requests sent to it.
#[derive(Clone, Debug, Default)]
pub(crate) struct PreviewSource(Arc<AtomicU64>);

impl PreviewSource {
    pub(super) fn revision(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    fn matches(&self, other: &Self, revision: u64) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.revision() == revision
    }
}

#[derive(Debug)]
pub(crate) struct Thumbnail {
    pub(crate) source: PreviewSource,
    pub(crate) revision: u64,
    pub(crate) pixels: std::sync::Weak<Pixels>,
}

impl Thumbnail {
    pub(crate) fn get(&self, surface: &Surface) -> Option<Arc<Pixels>> {
        if self.source.matches(&surface.preview_source, self.revision) {
            self.pixels.upgrade()
        } else {
            None
        }
    }
}

pub(crate) use elaris_session::find::FindResult;

/// The browser's handle on the engine thread. Nothing it does blocks.
// A build without the bridge never starts an engine.
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
#[derive(Clone)]
pub(crate) struct Engine {
    commands: Sender<Command>,
    owner: Owner,
    /// The profile this owner's native session lives in, when it is not the engine's own.
    lease: Option<Arc<elaris_core::profiles::ProfileLease>>,
    ownership: Arc<owner::Ownership>,
    /// Whether this handle speaks for the application's own interface, which may send commands
    /// that no window of a profile or private session may.
    application: bool,
    updates: Arc<SharedUpdates>,
    wake: Wake,
}

/// Queues commands in order and wakes the engine on drop, including on early returns.
pub(crate) struct CommandBatch<'a> {
    engine: &'a Engine,
    queued: Cell<bool>,
}

impl CommandBatch<'_> {
    pub(crate) fn send(&self, command: Command) {
        let command = self.engine.scoped(command);
        if self.engine.admit(&command) && self.engine.commands.send(command).is_ok() {
            self.queued.set(true);
        }
    }

    pub(crate) fn open(
        &self,
        tab: TabId,
        surface: Surface,
        private: bool,
        display: elaris::engine_api::DisplayMetadata,
    ) {
        let revision = surface.preview_source.revision();
        self.engine.bind(|command| self.send(command), tab);
        self.send(Command::Open(tab, surface, private, display, revision));
    }
}

impl Drop for CommandBatch<'_> {
    fn drop(&mut self) {
        if self.queued.get()
            && let Some(wake) = self.engine.wake.get()
        {
            wake();
        }
    }
}

pub(crate) type ExtensionIcons = Arc<HashMap<String, Pixels>>;

struct SharedUpdates {
    extension_icons: Mutex<ExtensionIcons>,
    extension_bindings: Mutex<Option<elaris::ladybird::ExtensionBindings>>,
    receiver: Mutex<Receiver<Update>>,
    pending: Mutex<VecDeque<Update>>,
    /// How many times the engine has been restarted after failing. Every window compares it with
    /// the count it last saw, since an update would reach only one of them.
    restarts: AtomicU64,
    failure: Mutex<(u64, String)>,
}

#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
impl Engine {
    /// Starts the engine thread, which calls `notify` when there are updates to read. Returns at
    /// once; starting Ladybird happens on the thread.
    #[cfg(test)]
    pub(crate) fn start(
        notify: Notify,
        profile: std::path::PathBuf,
        download_directory: Option<std::path::PathBuf>,
    ) -> Result<Self, String> {
        Self::launch(notify, profile, download_directory, false)
    }

    fn launch(
        notify: Notify,
        profile: std::path::PathBuf,
        download_directory: Option<std::path::PathBuf>,
        restore_session_cookies: bool,
    ) -> Result<Self, String> {
        #[cfg(feature = "ladybird-bridge")]
        return thread::start::<runtime::Runtime>(
            notify,
            backend::Startup {
                profile,
                download_directory,
                restore_session_cookies,
            },
        );
        #[cfg(not(feature = "ladybird-bridge"))]
        {
            let _ = notify;
            let _ = profile;
            let _ = download_directory;
            let _ = restore_session_cookies;
            Err("This build has no web engine. Rebuild with --features ladybird-bridge.".to_owned())
        }
    }

    /// Starts Ladybird once for the process. Every browser window gets a command handle to the
    /// same runtime; updates are demultiplexed by globally unique tab IDs when each window polls.
    pub(crate) fn start_shared(
        notify: Notify,
        profile: std::path::PathBuf,
        download_directory: Option<std::path::PathBuf>,
        restore_session_cookies: bool,
    ) -> Result<Self, String> {
        match PROCESS_ENGINE.get_or_init(|| {
            Self::launch(
                notify,
                profile.clone(),
                download_directory,
                restore_session_cookies,
            )
            .map(|engine| (profile.clone(), engine))
        }) {
            Ok((owner, engine)) if owner == &profile => Ok(engine.clone()),
            Ok(_) => Err("engine already bound to another profile directory".into()),
            Err(error) => Err(error.clone()),
        }
    }

    pub(crate) fn clear_on_quit(
        lease: Arc<elaris_core::profiles::ProfileLease>,
        data: elaris::engine_api::BrowsingData,
    ) -> Result<(), String> {
        #[cfg(feature = "ladybird-bridge")]
        {
            let (_, engine) = PROCESS_ENGINE
                .get()
                .and_then(|engine| engine.as_ref().ok())
                .ok_or_else(|| "web engine is unavailable".to_owned())?;
            let (finished, pending) = std::sync::mpsc::channel();
            engine.application().send(Command::ClearOnQuit(
                lease,
                data,
                QuitCleanupReply(Arc::new(finished)),
            ));
            pending
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(|error| format!("waiting for the web engine: {error}"))?
        }
        #[cfg(not(feature = "ladybird-bridge"))]
        {
            let _ = (lease, data);
            Err("web engine is unavailable".to_owned())
        }
    }

    pub(crate) fn same_runtime(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.updates, &other.updates)
    }

    /// Queues a view with the surface's current preview revision.
    pub(crate) fn open(
        &self,
        tab: TabId,
        surface: Surface,
        private: bool,
        display: elaris::engine_api::DisplayMetadata,
    ) {
        let revision = surface.preview_source.revision();
        self.bind(|command| self.send(command), tab);
        self.send(Command::Open(tab, surface, private, display, revision));
    }

    /// Names this owner's context before its view opens, unless the engine serves it by default.
    fn bind(&self, send: impl FnOnce(Command), tab: TabId) {
        if !self.owner.is_engine_default() {
            send(Command::BindTab(tab, self.owner.key(), self.lease.clone()));
        }
    }

    /// The command as this owner may send it: a setting of the engine's own session becomes one of
    /// the owner's session, which the engine keeps and applies when that session opens.
    fn scoped(&self, command: Command) -> Command {
        let Some(scope) = self.session_scope() else {
            return command;
        };
        let setting = match command {
            Command::SetForceDark(on, sites) => SessionCommand::ForceDark(on, sites),
            Command::SetAutoplay(default, sites) => SessionCommand::Autoplay(default, sites),
            Command::Shields(key, policy) if key == scope.key => SessionCommand::Shields(policy),
            Command::ClearBrowsingData(since, data) => {
                SessionCommand::ClearBrowsingData(since, data)
            }
            Command::SetPermissionDefault(kind, blocked) => {
                SessionCommand::PermissionDefault(kind, blocked)
            }
            Command::SetPermission(origin, kind, state) => {
                SessionCommand::Permission(origin, kind, state)
            }
            #[cfg(feature = "ladybird-bridge")]
            Command::SetPermissions(store) => SessionCommand::Permissions(store),
            other => return other,
        };
        Command::InSession(scope, setting)
    }

    /// Queues `command` and wakes the engine for it.
    pub(crate) fn send(&self, command: Command) {
        let command = self.scoped(command);
        if self.admit(&command)
            && self.commands.send(command).is_ok()
            && let Some(wake) = self.wake.get()
        {
            wake();
        }
    }

    /// The session this owner's downloads run in, when it is not the engine's own.
    pub(crate) fn session_scope(&self) -> Option<SessionScope> {
        if self.owner.is_engine_default() || self.owner.private {
            return None;
        }
        Some(SessionScope {
            key: self.owner.key(),
            lease: Arc::clone(self.lease.as_ref()?),
        })
    }

    /// This handle as the application's own interface uses it, for what is not any profile's:
    /// the Task Manager and shutting the engine down. Windows hand it only
    /// to those paths. It carries the same owner, so a private window gains nothing persistent.
    pub(crate) fn application(&self) -> Self {
        Self {
            application: true,
            ..self.clone()
        }
    }

    pub(crate) fn extension_icons(&self) -> ExtensionIcons {
        self.updates
            .extension_icons
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn extension_bindings_ready(&self) -> bool {
        self.updates
            .extension_bindings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    pub(crate) fn extension_new_tab(&self) -> Option<String> {
        if !self.owner.default_session() {
            return None;
        }
        self.updates
            .extension_bindings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()?
            .new_tab
            .clone()
    }

    pub(crate) fn has_extension_shortcut(&self, key: &str) -> bool {
        if !self.owner.is_engine_default() {
            return false;
        }
        let bindings = self
            .updates
            .extension_bindings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(bindings) = bindings.as_ref() else {
            return false;
        };
        let keys = if self.owner.private {
            &bindings.private
        } else {
            &bindings.normal
        };
        keys.iter().any(|shortcut| shortcut == key)
    }

    /// Whether this handle's window may manage the installed extensions.
    pub(crate) fn manages_extensions(&self) -> bool {
        self.owner.default_session()
    }

    /// A handle for the window that `owner` describes. Commands from it reach only that owner's views.
    pub(crate) fn owned_by(&self, owner: Owner) -> Self {
        Self {
            owner,
            ..self.clone()
        }
    }

    /// This handle for an owner whose native session lives in the profile `lease` holds.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(crate) fn leased_by(
        &self,
        lease: Option<Arc<elaris_core::profiles::ProfileLease>>,
    ) -> Self {
        Self {
            lease,
            ..self.clone()
        }
    }

    /// This handle for a browser that is, or is not, private. The profile stays as it was.
    pub(crate) fn in_mode(&self, private: bool) -> Self {
        self.owned_by(Owner {
            private,
            ..self.owner
        })
    }

    /// Whether this handle's owner may send `command`. A refused command is never queued.
    fn admit(&self, command: &Command) -> bool {
        let caller = owner::Caller {
            owner: self.owner,
            application: self.application,
        };
        let admitted = self.ownership.admit(caller, command);
        if !admitted {
            elaris_core::log::warn!("engine", "refused a command for a view of another owner");
        }
        admitted
    }

    pub(crate) fn batch(&self) -> CommandBatch<'_> {
        CommandBatch {
            engine: self,
            queued: Cell::new(false),
        }
    }

    /// Takes only updates owned by this window's tabs. Other windows' notifications remain queued.
    pub(crate) fn updates_for(
        &self,
        tabs: impl FnOnce() -> Vec<TabId>,
        private: bool,
    ) -> Vec<Update> {
        let mut pending = self
            .updates
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let receiver = self
            .updates
            .receiver
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.extend(receiver.try_iter());
        if pending.is_empty() {
            return Vec::new();
        }
        let tabs = tabs();
        let window = Owner {
            private,
            ..self.owner
        }
        .key();
        let mut owned = Vec::new();
        let mut retained = VecDeque::new();
        // The window's tab list is fixed for this batch. Page events often
        // arrive together, so only scan it once per run of the same tab.
        let mut last_owned = None;
        while let Some(update) = pending.pop_front() {
            if matches!(update, Update::WindowRequest(..)) {
                retained.push_back(update);
                continue;
            }
            if let Update::ExtensionBindings(bindings) = update {
                *self
                    .updates
                    .extension_bindings
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bindings);
                continue;
            }
            if let Update::ExtensionIcon(button) = update {
                let mut icons = self
                    .updates
                    .extension_icons
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                match button {
                    Some(button) => {
                        if let Some(icon) = button.icon {
                            Arc::make_mut(&mut icons).insert(
                                button.id,
                                Pixels::from_rgba(icon.width, icon.height, icon.rgba),
                            );
                        }
                    }
                    None => *icons = Default::default(),
                }
                continue;
            }
            if let Update::Failed(error) = update {
                let mut failure = self
                    .updates
                    .failure
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                failure.0 += 1;
                failure.1 = error;
                continue;
            }
            // An update with an origin goes only to the windows of that context, and a private
            // download only to private windows. Other windows' updates stay queued.
            if let Some(origin) = update.origin() {
                let private_mismatch = matches!(&update, Update::Download(_, download, _) if download.private != private);
                if origin != window || private_mismatch {
                    hold(&mut retained, update);
                    continue;
                }
            }
            match update_tab(&update) {
                Some(id) if !id.is_live() => {}
                Some(id) if last_owned == Some(id) || tabs.contains(&id) => {
                    last_owned = Some(id);
                    owned.push(update);
                }
                Some(_) => retained.push_back(update),
                None => owned.push(update),
            }
        }
        *pending = retained;
        owned
    }

    pub(crate) fn take_window_request(
        &self,
        accepts: impl Fn(&elaris::ladybird::WindowRequest) -> bool,
    ) -> Option<(u64, Box<elaris::ladybird::WindowRequest>)> {
        if !self.owner.is_engine_default() {
            return None;
        }
        let mut pending = self
            .updates
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = pending.iter().position(
            |update| matches!(update, Update::WindowRequest(_, request) if accepts(request)),
        )?;
        let Update::WindowRequest(id, request) = pending.remove(index)? else {
            unreachable!()
        };
        Some((id, request))
    }

    /// Returns a terminal failure once for each window's observed revision.
    pub(crate) fn failure_after(&self, seen: u64) -> Option<(u64, String)> {
        let failure = self
            .updates
            .failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (failure.0 != seen).then(|| failure.clone())
    }

    /// Drops queued notifications for a view that its owning window has destroyed.
    pub(crate) fn discard_tab_updates(&self, tab: TabId) {
        let mut pending = self
            .updates
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.retain(|update| update_tab(update) != Some(tab));
    }

    /// Drops queued progress of private downloads once their session has ended, so a later
    /// private window does not list them again.
    pub(crate) fn discard_private_downloads(&self) {
        let mut pending = self
            .updates
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let receiver = self
            .updates
            .receiver
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.extend(receiver.try_iter());
        pending.retain(
            |update| !matches!(update, Update::Download(_, download, _) if download.private),
        );
    }

    /// How many times the engine has restarted after failing. A restart leaves every view closed,
    /// so a browser that sees this change opens its tabs again.
    pub(crate) fn restarts(&self) -> u64 {
        self.updates.restarts.load(Ordering::Acquire)
    }

    /// Asks the engine to close every view and stop, without waiting for it; the process waits
    /// for it as it exits.
    pub(crate) fn shut_down(&self) {
        self.application().send(Command::Shutdown);
    }
}

/// Install request numbers start over in each registry. A window can still send
/// an old answer after the restart queue was drained, before its next poll.
#[cfg(any(test, feature = "ladybird-bridge"))]
pub(crate) fn drain_for_runtime(
    commands: &Receiver<Command>,
    generation: u64,
    mut apply: impl FnMut(Command),
) -> bool {
    drain(commands, |command| {
        if !matches!(&command, Command::Extensions(_, origin, ..) if *origin != generation) {
            apply(command);
        }
    })
}

/// Applies every queued command in order, except resizes: only each tab's newest is applied,
/// after the rest. A live resize sends a size every UI frame, and laying out only the newest keeps
/// Ladybird on the size the window has now rather than working through old ones. Returns false
/// once the engine should stop, without applying anything queued after that.
#[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
fn drain(commands: &Receiver<Command>, mut apply: impl FnMut(Command)) -> bool {
    let mut resizes: Vec<(TabId, ViewCommand)> = Vec::new();
    loop {
        match commands.try_recv() {
            Ok(Command::Shutdown) | Err(TryRecvError::Disconnected) => return false,
            Ok(Command::View(tab, resize @ ViewCommand::Resize { .. })) => {
                resizes.retain(|(t, _)| *t != tab);
                resizes.push((tab, resize));
            }
            Ok(command) => apply(command),
            Err(TryRecvError::Empty) => break,
        }
    }
    for (tab, resize) in resizes {
        apply(Command::View(tab, resize));
    }
    true
}

/// The engine thread's side of an [`Engine`] with no thread behind it, for tests to play.
#[cfg(test)]
pub(crate) struct FakeEngine {
    pub(crate) commands: Receiver<Command>,
    pub(crate) updates: Sender<Update>,
}

#[cfg(test)]
impl Engine {
    /// Plays the engine thread restarting Ladybird.
    pub(crate) fn fake_restart(&self) {
        self.updates.restarts.fetch_add(1, Ordering::AcqRel);
    }

    pub(crate) fn fake() -> (Self, FakeEngine) {
        let (commands, received) = std::sync::mpsc::channel();
        let (sender, updates) = std::sync::mpsc::channel();
        let engine = Self {
            commands,
            owner: Owner::DEFAULT,
            lease: None,
            ownership: Arc::default(),
            application: false,
            updates: Arc::new(SharedUpdates {
                extension_icons: Mutex::default(),
                extension_bindings: Mutex::default(),
                receiver: Mutex::new(updates),
                pending: Mutex::new(VecDeque::new()),
                restarts: AtomicU64::new(0),
                failure: Mutex::default(),
            }),
            wake: Wake::default(),
        };
        let fake = FakeEngine {
            commands: received,
            updates: sender,
        };
        (engine, fake)
    }
}

#[cfg(test)]
impl Surface {
    /// What the engine thread does as it shows a frame.
    pub(crate) fn fake_frame(&self) {
        self.count_frame();
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod ownership_tests;
