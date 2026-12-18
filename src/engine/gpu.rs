// SPDX-License-Identifier: GPL-3.0-only

//! Page frames Rune's GPU draws in place, with no CPU copy.
//!
//! macOS: the bridge copies each frame on the GPU into an IOSurface of its own and the surface is
//! wrapped for Rune. Rune keeps the surfaces it has drawn until its window rests, so it never gets
//! Ladybird's own backing stores, which the Compositor does not repaint while another process holds
//! them. The bridge reuses a surface once Rune reports it has drawn a newer frame, and frees its
//! spare ones once the page stops painting.
//!
//! Linux: each frame is the dmabuf of Ladybird's backing store. Under Wayland a tab's frames go to
//! a subsurface of its own under the window (`wayland`), which the desktop's compositor shows as
//! they are committed; it releases each buffer once it no longer reads it. Elsewhere, and for a
//! Peek card, Rune copies the dmabuf into a texture of its own the first time it draws it, and
//! then tells the engine it has read it. Ladybird paints into a store again only after that.

use std::sync::Arc;
#[cfg(any(target_os = "macos", test))]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
#[cfg(target_os = "linux")]
use std::sync::{Mutex, OnceLock};

use elaris::ladybird::GpuFrame;
use elaris_ui::NativeSurface;

#[cfg(target_os = "macos")]
use elaris_ui::native_surface::macos::PixelBuffer;
#[cfg(target_os = "macos")]
use elaris_ui::native_surface::{ColorInfo, FrameTiming};

#[cfg(target_os = "macos")]
const CPU_FRAMES_VARIABLE: &str = "ELARIS_CPU_FRAMES";
#[cfg(target_os = "linux")]
const GPU_FRAMES_VARIABLE: &str = "ELARIS_GPU_FRAMES";

/// Whether new tabs show their frames through the GPU. On macOS that is the default and
/// `ELARIS_CPU_FRAMES=1` copies through the CPU instead. On Linux it is the default under Wayland,
/// where the frames show in subsurfaces, and opt-in with `ELARIS_GPU_FRAMES=1` elsewhere (X11),
/// where Rune draws them; `ELARIS_GPU_FRAMES=0` turns it off. Either needs a Ladybird built with
/// Vulkan dmabuf images.
pub(super) fn enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            elaris_core::dev::var(CPU_FRAMES_VARIABLE).is_none_or(|value| value == "0")
        })
    }
    #[cfg(target_os = "linux")]
    {
        static ENABLED: OnceLock<bool> = OnceLock::new();
        *ENABLED.get_or_init(|| {
            let wanted = match elaris_core::dev::var(GPU_FRAMES_VARIABLE) {
                Some(value) => value != "0",
                None => super::wayland::session() && !presents_on_proprietary_nvidia(),
            };
            #[cfg(feature = "ladybird-bridge")]
            if wanted && !elaris::ladybird::gpu_frames_supported() {
                // Vulkan did not start, so every page is painted on the CPU.
                CPU_FALLBACK.store(true, Ordering::Release);
                return false;
            }
            wanted
        })
    }
}

/// Set only when Vulkan fails to start. Ladybird can still paint on the GPU and read pixels
/// back for a view that needs bitmap frames.
#[cfg(target_os = "linux")]
static CPU_FALLBACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether pages are painted on the CPU because the GPU path failed, not because it was off.
pub(crate) fn cpu_fallback() -> bool {
    #[cfg(target_os = "linux")]
    return CPU_FALLBACK.load(Ordering::Acquire);
    #[cfg(not(target_os = "linux"))]
    false
}

/// Whether the desktop may present on a GPU run by the proprietary NVIDIA driver. Its Vulkan
/// dmabuf export and modifier support differ from Mesa's, and a refused dmabuf leaves pages blank,
/// so frames go through the CPU there unless `ELARIS_GPU_FRAMES=1` asks for the GPU path. A hybrid
/// laptop keeps the GPU path only when its desktop's GPU is found and runs another driver:
/// Ladybird paints on that GPU, and without it every frame is read back from the NVIDIA one. When
/// the desktop's GPU can't be found, NVIDIA is assumed.
#[cfg(target_os = "linux")]
fn presents_on_proprietary_nvidia() -> bool {
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
    #[cfg(feature = "ladybird-bridge")]
    let nvidia = nvidia
        && super::wayland::compositor_presentation()
            .and_then(|presentation| drm_driver(presentation.device))
            .is_none_or(|driver| driver == "nvidia");
    nvidia
}

/// The kernel driver behind DRM device number `device`, such as `amdgpu` or `nvidia`.
#[cfg(all(target_os = "linux", feature = "ladybird-bridge"))]
fn drm_driver(device: u64) -> Option<String> {
    let path = format!(
        "/sys/dev/char/{}:{}/device/driver",
        libc::major(device),
        libc::minor(device)
    );
    let driver = std::fs::read_link(path).ok()?;
    Some(driver.file_name()?.to_string_lossy().into_owned())
}

/// Whether the Compositor may show frames in a layer of its own (`Surface::hosts_layer`):
/// on whenever `CALayerHost` exists, unless a development build sets `ELARIS_REMOTE_LAYERS=0`.
/// Never in unit tests, whose fake engine has no Compositor.
#[cfg(target_os = "macos")]
pub(super) fn remote_layers() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        !cfg!(test)
            && elaris_core::dev::var(REMOTE_LAYERS_VARIABLE).is_none_or(|value| value != "0")
            && remote_layer::supported()
    })
}

#[cfg(target_os = "macos")]
const REMOTE_LAYERS_VARIABLE: &str = "ELARIS_REMOTE_LAYERS";

#[cfg(target_os = "linux")]
type Wake = Arc<dyn Fn() + Send + Sync>;

/// Where the engine shows a tab's GPU frames, shared with the window that draws them.
#[derive(Clone)]
pub(crate) struct GpuSurface {
    native: NativeSurface,
    /// Which of the current view's frames the host renderer has finished with.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    #[cfg(target_os = "macos")]
    frames: Arc<ViewFrames>,
    /// The sRGB colour the hosted layer paints behind the page's content (`set_layer_background`).
    #[cfg(target_os = "macos")]
    background: Arc<std::sync::Mutex<Option<[f32; 4]>>>,
    #[cfg(target_os = "linux")]
    linux: Arc<Mutex<Arc<Linux>>>,
}

/// What the Linux path remembers between frames.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Linux {
    /// Frame releases from Rune and Wayland, combined across a live handoff.
    completion: Arc<Completion>,
    /// The subsurface the frames show in under Wayland, made the first time the tab is hosted.
    page: OnceLock<Option<Arc<super::wayland::PageSurface>>>,
    /// Frames go to `page` rather than to Rune.
    hosted: std::sync::atomic::AtomicBool,
    /// Rune shows `page` in place of its own drawing. Set only once a frame has been committed
    /// to it, so the window never cuts a hole for a subsurface the compositor has nothing in.
    attached: std::sync::atomic::AtomicBool,
    /// The compositor refused the page's frames, which Rune shows from then on.
    refused: std::sync::atomic::AtomicBool,
    /// The view is showing a bitmap in Rune rather than a native GPU surface.
    bitmap: std::sync::atomic::AtomicBool,
    /// Rune failed to import a frame after accepting its buffer, so the view needs bitmaps.
    rune_failed: std::sync::atomic::AtomicBool,
    /// Each backing store's buffer as Rune imported it, which it does once per buffer.
    buffers: Mutex<std::collections::HashMap<RuneBufferKey, Arc<DmabufBuffer>>>,
    pending_buffer: Mutex<Option<BufferKey>>,
}

/// The newest frame of the current view that Rune has finished drawing (macOS). A reopened view
/// starts its serials over while a frame of the view before it can still be drawing, so each frame
/// id carries its view's generation above the serial, and a frame of another view counts for
/// nothing.
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct ViewFrames(AtomicU64);

#[cfg(any(target_os = "macos", test))]
impl ViewFrames {
    const SERIAL_BITS: u32 = 48;
    const SERIAL: u64 = (1 << Self::SERIAL_BITS) - 1;

    /// Starts a new view, whose serials count from zero. Engine thread only.
    fn begin(&self) {
        let view = self.0.load(Ordering::Acquire) & !Self::SERIAL;
        self.0
            .store(view.wrapping_add(1 << Self::SERIAL_BITS), Ordering::Release);
    }

    /// The id to push the current view's frame `serial` with. Engine thread only.
    fn id(&self, serial: u64) -> u64 {
        self.0.load(Ordering::Acquire) & !Self::SERIAL | serial & Self::SERIAL
    }

    /// Notes that the frame pushed as `id` was drawn. True when it is the current view's newest.
    fn finish(&self, id: u64) -> bool {
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                (current & !Self::SERIAL == id & !Self::SERIAL && id > current).then_some(id)
            })
            .is_ok()
    }

    /// The newest serial of the current view that has been drawn.
    fn completed(&self) -> u64 {
        self.0.load(Ordering::Acquire) & Self::SERIAL
    }
}

/// Tracks which renderer has finished with each Linux dmabuf frame. A frame is done with once
/// every renderer it went to has finished it, whichever renderer shows the page now: a frame
/// Rune drew while a subsurface buffer was still being made must not wait for Wayland, which
/// never saw it.
#[cfg(target_os = "linux")]
#[derive(Default)]
pub(super) struct Completion {
    state: Mutex<CompletionState>,
    wake: Mutex<Option<Wake>>,
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct CompletionState {
    completed: u64,
    /// The displayed store can be replayed on a renderer handoff or a subsurface resize.
    displayed: Option<u64>,
    rune: Held,
    wayland: Held,
}

/// The frames a renderer was given and has not finished, in any order.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Held {
    pending: std::collections::BTreeMap<u64, usize>,
    submitted: u64,
}

#[cfg(target_os = "linux")]
impl Held {
    fn submit(&mut self, serial: u64) {
        *self.pending.entry(serial).or_default() += 1;
        self.submitted = self.submitted.max(serial);
    }

    fn finish(&mut self, serial: u64) {
        if let Some(uses) = self.pending.get_mut(&serial) {
            *uses -= 1;
            if *uses == 0 {
                self.pending.remove(&serial);
            }
        }
    }

    /// Finishes every frame up to `serial`, for a renderer that reports how far it is done.
    fn finish_through(&mut self, serial: u64) {
        self.pending = self.pending.split_off(&serial.saturating_add(1));
    }

    /// The newest frame below every frame this renderer still holds, if it holds any, and the
    /// newest it was given. A frame it was never given is not held back by it.
    fn state(&self) -> (Option<u64>, u64) {
        let oldest = self
            .pending
            .first_key_value()
            .map(|(oldest, _)| oldest.saturating_sub(1));
        (oldest, self.submitted)
    }
}

#[cfg(target_os = "linux")]
impl Completion {
    fn wake(&self) {
        let wake = self
            .wake
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(wake) = wake {
            wake();
        }
    }

    fn advance(&self, mut state: std::sync::MutexGuard<'_, CompletionState>) {
        let before = state.completed;
        state.advance();
        let advanced = state.completed > before;
        drop(state);
        if advanced {
            self.wake();
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, CompletionState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn completed(&self) -> u64 {
        self.state().completed
    }

    /// Pins the store that either renderer may show again. A released serial cannot be reused.
    pub(super) fn display(&self, serial: u64) -> bool {
        let mut state = self.state();
        if serial <= state.completed || state.displayed.is_some_and(|shown| serial < shown) {
            return false;
        }
        state.displayed = Some(serial);
        self.advance(state);
        true
    }

    #[cfg(any(test, feature = "ladybird-bridge"))]
    fn clear_displayed(&self) {
        let mut state = self.state();
        state.displayed = None;
        self.advance(state);
    }

    pub(super) fn rune_submitted(&self, serial: u64) {
        let mut state = self.state();
        state.rune.submit(serial);
        self.advance(state);
    }

    pub(super) fn wayland_submitted(&self, serial: u64) {
        let mut state = self.state();
        state.wayland.submit(serial);
        self.advance(state);
    }

    pub(super) fn rune_finished(&self, serial: u64) {
        let mut state = self.state();
        state.rune.finish(serial);
        self.advance(state);
    }

    /// The compositor is done with every frame up to `serial`.
    pub(super) fn wayland_finished(&self, serial: u64) {
        let mut state = self.state();
        state.wayland.finish_through(serial);
        self.advance(state);
    }
}

#[cfg(target_os = "linux")]
impl CompletionState {
    fn advance(&mut self) {
        let (rune_held, rune_newest) = self.rune.state();
        let (wayland_held, wayland_newest) = self.wayland.state();
        let done = match (rune_held, wayland_held) {
            (Some(rune), Some(wayland)) => rune.min(wayland),
            (Some(held), None) | (None, Some(held)) => held,
            (None, None) => rune_newest.max(wayland_newest),
        };
        let done = self
            .displayed
            .map_or(done, |serial| done.min(serial.saturating_sub(1)));
        self.completed = self.completed.max(done);
    }
}

/// Tells `completion` Rune is done with frame `serial` when dropped. The frame's read callback owns
/// it, so it runs whether Rune reads the frame or replaces it unread, which drops the callback.
#[cfg(target_os = "linux")]
struct RuneFrame {
    linux: Arc<Linux>,
    serial: u64,
}

#[cfg(target_os = "linux")]
impl Drop for RuneFrame {
    fn drop(&mut self) {
        self.linux.completion.rune_finished(self.serial);
        self.linux.completion.wake();
    }
}

/// A backing store's dmabuf allocation and import layout.
#[cfg(target_os = "linux")]
type BufferKey = super::wayland::BufferKey;

#[cfg(target_os = "linux")]
type RuneBufferKey = (BufferKey, [u32; 2]);

#[cfg(target_os = "linux")]
use elaris_ui::native_surface::linux::{Dmabuf, DmabufBuffer, DmabufPlane};

/// A backing store is rarely more than a handful; this only bounds a resize's leftovers.
#[cfg(target_os = "linux")]
const KEPT_BUFFERS: usize = 32;

impl GpuSurface {
    #[cfg(target_os = "linux")]
    fn linux(&self) -> Arc<Linux> {
        Arc::clone(
            &self
                .linux
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// Starts a native view's serials with independent readers and completion callbacks.
    #[cfg(target_os = "linux")]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn begin_view(&self) {
        self.set_hosted(false);
        self.native.clear();
        *self
            .linux
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::default();
    }

    pub(super) fn new() -> Self {
        Self {
            native: NativeSurface::new(),
            #[cfg(target_os = "macos")]
            frames: Arc::default(),
            #[cfg(target_os = "macos")]
            background: Arc::default(),
            #[cfg(target_os = "linux")]
            linux: Arc::default(),
        }
    }

    pub(crate) fn shows_bitmap(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.linux().bitmap.load(Ordering::Acquire);
        #[cfg(target_os = "macos")]
        false
    }

    #[cfg(all(target_os = "linux", any(test, feature = "ladybird-bridge")))]
    pub(super) fn set_bitmap(&self, bitmap: bool) {
        if self.linux().bitmap.swap(bitmap, Ordering::AcqRel) == bitmap {
            return;
        }
        if bitmap {
            self.set_hosted(false);
        } else {
            super::wake_all_windows();
        }
    }

    #[cfg(all(target_os = "linux", feature = "ladybird-bridge"))]
    pub(super) fn complete_bitmap(&self, serial: u64) {
        // The bitmap copy is finished, but older GPU frames can still have readers.
        self.linux().completion.rune_submitted(serial);
        self.linux().completion.rune_finished(serial);
        self.linux().completion.clear_displayed();
    }

    pub(crate) fn native(&self) -> &NativeSurface {
        &self.native
    }

    /// The newest frame serial the host renderer has finished with.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn completed(&self) -> u64 {
        #[cfg(target_os = "macos")]
        {
            self.frames.completed()
        }
        #[cfg(target_os = "linux")]
        {
            self.linux().completion.completed()
        }
    }

    /// Runs `wake` whenever the GPU finishes a frame newer than any it finished before. Called once
    /// for each view the surface shows: on macOS that starts the view's frames from zero. The view
    /// before it keeps its last frame on screen until the new view pushes one.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn on_completed(&self, wake: impl Fn() + Send + Sync + 'static) {
        #[cfg(target_os = "macos")]
        {
            self.frames.begin();
            let frames = Arc::clone(&self.frames);
            self.native
                .set_observer(Arc::new(move |timing: FrameTiming| {
                    if timing.completed_at.is_some() && frames.finish(timing.frame_id) {
                        wake();
                    }
                }));
        }
        #[cfg(target_os = "linux")]
        {
            *self
                .linux()
                .completion
                .wake
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(wake));
        }
    }

    /// Shows the Compositor's CoreAnimation context `context_id` in place of pushed frames, or
    /// goes back to them for 0. Main thread only.
    #[cfg(target_os = "macos")]
    pub(crate) fn show_remote_layer(&self, context_id: u64) {
        let layer = u32::try_from(context_id)
            .ok()
            .filter(|&id| id != 0)
            .and_then(remote_layer::host);
        // SAFETY: `layer` is a CALayer made above, retained until the surface retains it.
        unsafe {
            self.native
                .set_layer(layer.as_ref().map(remote_layer::Host::as_ptr))
        };
        self.apply_layer_background();
    }

    /// Paints `rgba` (sRGB) behind the hosted layer's content. The window leaves the layer's whole
    /// place transparent, so while the page resizes to a new size the part its last frame doesn't
    /// cover would show the window behind it. Main thread only.
    #[cfg(target_os = "macos")]
    pub(crate) fn set_layer_background(&self, rgba: [f32; 4]) {
        let mut background = self
            .background
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if background.replace(rgba) != Some(rgba) {
            drop(background);
            self.apply_layer_background();
        }
    }

    #[cfg(target_os = "macos")]
    fn apply_layer_background(&self) {
        let background = *self
            .background
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let (Some(rgba), Some(layer)) = (background, self.native.layer()) {
            remote_layer::set_background(std::ptr::from_ref(&*layer).cast(), rgba);
        }
    }

    /// Whether Rune failed to import a frame since the last call, so the view needs bitmaps.
    #[cfg(target_os = "linux")]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn take_rune_failure(&self) -> bool {
        self.linux().rune_failed.swap(false, Ordering::AcqRel)
    }

    #[cfg(target_os = "linux")]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn waiting_for_buffer(&self) -> bool {
        let linux = self.linux();
        let pending = *linux
            .pending_buffer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.is_some_and(|key| {
            linux
                .page
                .get()
                .and_then(Option::as_ref)
                .is_some_and(|page| page.buffer_pending(key))
        })
    }

    #[cfg(target_os = "linux")]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn buffer_ready(&self) -> bool {
        let pending = self
            .linux()
            .pending_buffer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
        pending && !self.waiting_for_buffer()
    }

    /// Whether a subsurface shows the frames now, so a frame Rune could not import hides nothing.
    /// Until the compositor makes its first buffer, Rune shows the page.
    #[cfg(target_os = "linux")]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn subsurface_shown(&self) -> bool {
        self.can_host() && self.linux().attached.load(Ordering::Acquire)
    }

    /// Whether the frames can show in a subsurface of their own (Wayland).
    #[cfg(target_os = "linux")]
    pub(crate) fn can_host(&self) -> bool {
        let linux = self.linux();
        super::wayland::available()
            && !linux.refused.load(Ordering::Acquire)
            && !linux
                .page
                .get()
                .and_then(Option::as_ref)
                .is_some_and(|page| page.failed())
    }

    #[cfg(target_os = "linux")]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn take_host_failure(&self) -> bool {
        let linux = self.linux();
        if linux
            .page
            .get()
            .and_then(Option::as_ref)
            .is_some_and(|page| page.failed())
            && !linux.refused.swap(true, Ordering::AcqRel)
        {
            self.set_hosted(false);
            return true;
        }
        false
    }

    /// Shows the frames in the tab's own subsurface, or goes back to handing them to Rune. Rune
    /// shows whichever the window draws next. Always wakes all windows, even if already
    /// unhosted, so they see changes to bitmap or refusal state. Engine thread only.
    #[cfg(target_os = "linux")]
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn set_hosted(&self, hosted: bool) {
        if !hosted {
            *self
                .linux()
                .pending_buffer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        }
        let page = (hosted && self.can_host())
            .then(|| Self::page(&self.linux()))
            .flatten();
        let handle = page.as_ref().and_then(super::wayland::PageSurface::handle);
        if handle.is_none()
            && let Some(Some(page)) = self.linux().page.get()
        {
            page.detach();
        }
        self.linux()
            .hosted
            .store(handle.is_some(), Ordering::Release);
        if handle.is_none() && self.linux().attached.swap(false, Ordering::AcqRel) {
            self.native.set_wayland_surface(None);
        }
        super::wake_all_windows();
    }

    #[cfg(target_os = "linux")]
    fn page(linux: &Arc<Linux>) -> Option<Arc<super::wayland::PageSurface>> {
        linux
            .page
            .get_or_init(|| {
                let weak = Arc::downgrade(linux);
                let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                    let Some(linux) = weak.upgrade() else {
                        return;
                    };
                    linux.completion.wake();
                });
                super::wayland::PageSurface::new(Arc::clone(&linux.completion), wake)
            })
            .clone()
    }

    /// Shows `frame`: in the tab's subsurface as soon as it is committed, or in Rune's next draw,
    /// replacing any frame it has not drawn yet. False when the frame has to wait, for the
    /// subsurface's buffer to be made; the engine is woken to show it again.
    #[cfg_attr(not(feature = "ladybird-bridge"), allow(dead_code))]
    pub(super) fn show(&self, frame: GpuFrame) -> Result<Shown, String> {
        #[cfg(target_os = "macos")]
        {
            // SAFETY: The bridge finished its copy before returning the surface, and does not
            // write it again until Rune reports a frame newer than this one drawn.
            let buffer =
                unsafe { PixelBuffer::from_iosurface(frame.io_surface, ColorInfo::default())? };
            self.native.push(buffer, self.frames.id(frame.serial))?;
        }
        #[cfg(target_os = "linux")]
        match self.show_dmabuf(frame)? {
            Shown::Rune => {}
            Shown::RuneWaiting => {
                super::wake_all_windows();
                return Ok(Shown::RuneWaiting);
            }
            other => return Ok(other),
        }
        // `Pixels::set` wakes the window for a new frame; pushing a surface frame does not, and
        // without it the page only redraws when something else, such as the pointer, does.
        super::wake_all_windows();
        Ok(Shown::Rune)
    }

    #[cfg(target_os = "linux")]
    fn show_dmabuf(&self, frame: GpuFrame) -> Result<Shown, String> {
        use std::os::fd::OwnedFd;
        use std::os::unix::fs::MetadataExt;

        let linux = self.linux();
        let mut waiting = false;

        let GpuFrame {
            dmabuf,
            bitmap_id,
            width,
            height,
            scale,
            serial,
            ..
        } = frame;
        // The descriptor names the buffer: stores keep theirs, so the inode tells a new buffer
        // from the one a retired store's number once had.
        let file = std::fs::File::from(dmabuf.fd);
        let metadata = file.metadata().map_err(|error| error.to_string())?;
        let fd = OwnedFd::from(file);
        let key = (
            bitmap_id,
            metadata.dev(),
            metadata.ino(),
            dmabuf.size,
            dmabuf.offset,
            dmabuf.stride,
            dmabuf.modifier,
            dmabuf.format,
        );
        if linux.hosted.load(Ordering::Acquire)
            && let Some(page) = Self::page(&linux)
        {
            let shown = page.present(&super::wayland::Frame {
                key,
                fd: &fd,
                offset: dmabuf.offset,
                stride: dmabuf.stride,
                modifier: dmabuf.modifier,
                format: dmabuf.format,
                buffer_size: dmabuf.size,
                width,
                height,
                scale,
                serial,
            });
            let attached = linux.attached.load(Ordering::Acquire);
            *linux
                .pending_buffer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                matches!(shown, super::wayland::Presented::Pending).then_some(key);
            match shown {
                super::wayland::Presented::Shown => {
                    if !attached && let Some(handle) = page.handle() {
                        linux.attached.store(true, Ordering::Release);
                        self.native.set_wayland_surface(Some(handle));
                        super::wake_all_windows();
                    }
                    return Ok(Shown::Subsurface);
                }
                // Wayland may accept a tiled layout that Rune cannot import.
                super::wayland::Presented::Pending if attached || dmabuf.modifier != 0 => {
                    return Ok(Shown::Waiting);
                }
                // Until the compositor makes the buffer, Rune keeps showing the page, so a
                // compositor that never answers can't leave it blank or hold its stores.
                super::wayland::Presented::Pending => waiting = true,
                // Rune shows this frame and those after it.
                super::wayland::Presented::Failed => {
                    linux.refused.store(true, Ordering::Release);
                    self.set_hosted(false);
                }
            }
        }
        let key = (key, [width, height]);
        let buffer = {
            let mut buffers = linux
                .buffers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if buffers.len() >= KEPT_BUFFERS && !buffers.contains_key(&key) {
                buffers.clear();
            }
            match buffers.get(&key) {
                Some(buffer) => Arc::clone(buffer),
                None => {
                    let plane = DmabufPlane {
                        fd,
                        offset: dmabuf.offset,
                        stride: dmabuf.stride,
                        modifier: dmabuf.modifier,
                    };
                    // If Rune cannot import the buffer, request bitmap frames.
                    let Ok(buffer) = DmabufBuffer::new_cropped(
                        plane,
                        dmabuf.size,
                        dmabuf.format,
                        [width, height],
                    )
                    .inspect_err(|error| {
                        elaris_core::log::warn!("engine", "Rune cannot import a GPU frame: {error}")
                    }) else {
                        return Ok(Shown::NeedsBitmap);
                    };
                    let buffer = Arc::new(buffer);
                    buffers.insert(key, Arc::clone(&buffer));
                    buffer
                }
            }
        };
        if !linux.completion.display(serial) {
            return Ok(Shown::Rune);
        }
        linux.completion.rune_submitted(serial);
        let frame = RuneFrame {
            linux: Arc::clone(&linux),
            serial,
        };
        let read = Dmabuf::new(buffer).on_read(move |result| {
            if let Err(error) = result {
                // The frame never shows, but the store must still go back to Ladybird. Dropping
                // `frame` wakes the engine, which then switches the view to bitmaps.
                elaris_core::log::warn!("engine", "a GPU frame could not be shown: {error}");
                frame.linux.rune_failed.store(true, Ordering::Release);
            }
            drop(frame);
        });
        self.native.push_dmabuf(read, serial)?;
        Ok(if waiting {
            Shown::RuneWaiting
        } else {
            Shown::Rune
        })
    }
}

#[cfg(test)]
mod view_frames_tests {
    use super::ViewFrames;

    #[test]
    fn a_reopened_view_counts_its_own_frames_from_zero() {
        let frames = ViewFrames::default();
        frames.begin();
        assert!(frames.finish(frames.id(40)));
        assert_eq!(frames.completed(), 40);
        frames.begin();
        assert_eq!(frames.completed(), 0);
        for serial in 1..=3 {
            assert!(frames.finish(frames.id(serial)));
            assert_eq!(frames.completed(), serial);
        }
    }

    #[test]
    fn a_frame_of_the_view_before_finishing_late_counts_for_nothing() {
        let frames = ViewFrames::default();
        frames.begin();
        let old = frames.id(40);
        frames.begin();
        assert!(frames.finish(frames.id(2)));
        assert!(!frames.finish(old));
        assert_eq!(frames.completed(), 2);
    }

    #[test]
    fn an_older_frame_finishing_after_a_newer_one_does_not_move_back() {
        let frames = ViewFrames::default();
        frames.begin();
        assert!(frames.finish(frames.id(5)));
        assert!(!frames.finish(frames.id(3)));
        assert_eq!(frames.completed(), 5);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod completion_tests {
    use super::Completion;

    #[test]
    fn unhosted_tiled_frames_use_rune_and_validate_the_crop() {
        let gpu = super::GpuSurface::new();
        let file = tempfile::tempfile().unwrap();
        file.set_len(4096).unwrap();
        let frame = |width, serial| super::GpuFrame {
            dmabuf: elaris::ladybird::DmabufPlane {
                fd: file.try_clone().unwrap().into(),
                offset: 0,
                stride: 128,
                format: u32::from_le_bytes(*b"AR24"),
                modifier: 1,
                size: [32, 32],
            },
            bitmap_id: 1,
            width,
            height: 16,
            scale: 1.0,
            serial,
        };
        assert!(matches!(
            gpu.show_dmabuf(frame(16, 1)),
            Ok(super::Shown::Rune)
        ));
        assert!(matches!(
            gpu.show_dmabuf(frame(33, 2)),
            Ok(super::Shown::NeedsBitmap)
        ));
    }

    #[cfg(not(feature = "ladybird-bridge"))]
    #[test]
    fn bitmap_frames_do_not_trigger_the_cpu_notice() {
        let gpu = super::GpuSurface::new();
        gpu.set_bitmap(true);
        assert!(gpu.shows_bitmap());
        assert!(!super::cpu_fallback());
    }

    #[test]
    fn replacing_or_clearing_a_released_display_wakes_the_engine() {
        use std::sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        };
        let completion = Arc::new(Completion::default());
        let wakes = Arc::new(AtomicU64::new(0));
        let counted = wakes.clone();
        let weak = Arc::downgrade(&completion);
        *completion.wake.lock().unwrap() = Some(Arc::new(move || {
            // A wake can read completion again without taking a held lock.
            weak.upgrade().unwrap().completed();
            counted.fetch_add(1, Ordering::Relaxed);
        }));
        assert!(completion.display(1));
        completion.wayland_submitted(1);
        completion.wayland_finished(1);
        assert_eq!(wakes.load(Ordering::Relaxed), 0);
        assert!(completion.display(2));
        assert_eq!(completion.completed(), 1);
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        completion.wayland_submitted(2);
        completion.wayland_finished(2);
        completion.clear_displayed();
        assert_eq!(completion.completed(), 2);
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn reattached_wayland_store_stays_held_after_the_display_changes() {
        let completion = Completion::default();
        assert!(completion.display(7));
        completion.wayland_submitted(7);
        completion.wayland_finished(7);
        // A resize attaches the compositor-released current buffer again.
        completion.wayland_submitted(7);
        assert!(completion.display(8));
        completion.rune_submitted(8);
        completion.rune_finished(8);
        assert_eq!(completion.completed(), 6);
        completion.wayland_finished(7);
        assert_eq!(completion.completed(), 7);
    }

    #[test]
    fn reopened_view_ignores_old_frame_callbacks() {
        let surface = super::GpuSurface::new();
        let ui = surface.clone();
        let old = surface.linux();
        old.completion.rune_submitted(100);
        let callback = super::RuneFrame {
            linux: old.clone(),
            serial: 100,
        };
        surface.begin_view();
        assert!(!std::sync::Arc::ptr_eq(&old, &surface.linux()));
        drop(callback);
        assert_eq!(old.completion.completed(), 100);
        assert_eq!(ui.completed(), 0);
        ui.linux().completion.rune_submitted(1);
        assert_eq!(surface.completed(), 0);
    }

    #[test]
    fn displayed_store_survives_handoff_after_rune_finishes() {
        let completion = Completion::default();
        assert!(completion.display(7));
        completion.rune_submitted(7);
        completion.rune_finished(7);
        assert_eq!(completion.completed(), 6);
        assert!(completion.display(7));
        completion.wayland_submitted(7);
        assert!(completion.display(8));
        completion.rune_submitted(8);
        completion.rune_finished(8);
        assert_eq!(completion.completed(), 6);
        completion.wayland_finished(7);
        assert_eq!(completion.completed(), 7);
        assert!(!completion.display(7));
    }

    #[test]
    fn duplicate_rune_reads_each_hold_the_store() {
        let completion = Completion::default();
        completion.rune_submitted(7);
        completion.rune_submitted(7);
        completion.rune_finished(7);
        assert_eq!(completion.completed(), 6);
        completion.rune_finished(7);
        assert_eq!(completion.completed(), 7);
    }

    #[test]
    fn concurrent_renderer_releases_cannot_pass_a_held_frame() {
        let completion = std::sync::Arc::new(Completion::default());
        completion.rune_submitted(1);
        std::thread::scope(|scope| {
            for serial in 2..=32 {
                let completion = &completion;
                scope.spawn(move || {
                    completion.wayland_submitted(serial);
                    completion.wayland_finished(serial);
                    assert_eq!(completion.completed(), 0);
                });
            }
        });
        completion.rune_finished(1);
        assert_eq!(completion.completed(), 32);
    }

    #[test]
    fn bitmap_fallback_does_not_retire_a_wayland_buffer_still_being_read() {
        let completion = Completion::default();
        completion.wayland_submitted(7);
        completion.rune_submitted(8);
        completion.rune_finished(8);
        assert_eq!(completion.completed(), 6);
        completion.wayland_finished(7);
        assert_eq!(completion.completed(), 8);
    }

    /// The compositor may release buffers out of order. Its watermark still covers every frame
    /// below it, including ones whose own release reported an older watermark.
    #[test]
    fn an_out_of_order_wayland_release_retires_every_older_frame() {
        let completion = Completion::default();
        for serial in 5..=7 {
            completion.wayland_submitted(serial);
        }
        completion.wayland_finished(5);
        completion.wayland_finished(5);
        completion.wayland_finished(7);
        assert_eq!(completion.completed(), 7);
    }

    #[test]
    fn switching_from_a_layer_waits_for_both_renderers() {
        let completion = Completion::default();
        completion.wayland_submitted(7);
        completion.rune_submitted(7);
        completion.rune_finished(7);
        assert_eq!(completion.completed(), 6);

        completion.rune_submitted(8);
        completion.rune_finished(8);
        assert_eq!(completion.completed(), 6);

        completion.wayland_finished(7);
        assert_eq!(completion.completed(), 8);
    }

    #[test]
    fn switching_to_a_layer_waits_for_its_first_frame_release() {
        let completion = Completion::default();
        completion.rune_submitted(4);
        completion.rune_finished(4);
        assert_eq!(completion.completed(), 4);

        completion.rune_submitted(5);
        completion.wayland_submitted(5);
        completion.wayland_finished(5);
        assert_eq!(completion.completed(), 4);
        completion.rune_finished(5);
        assert_eq!(completion.completed(), 5);
    }

    /// The subsurface's first frame is the only one Wayland holds, so it must not hold back the
    /// frames before it, which Rune drew.
    #[test]
    fn a_layer_holding_its_first_frame_holds_none_older() {
        let completion = Completion::default();
        completion.rune_submitted(1);
        completion.rune_finished(1);
        completion.rune_submitted(2);
        completion.wayland_submitted(3);
        completion.rune_finished(2);
        assert_eq!(completion.completed(), 2);
    }

    /// Rune drops a newer frame unread while an older one is still being copied. The older frame
    /// is still in use, so the newer one finishing must not release it.
    #[test]
    fn a_newer_frame_finishing_first_does_not_release_an_older_one() {
        let completion = Completion::default();
        completion.rune_submitted(1);
        completion.rune_finished(1);
        completion.rune_submitted(2);
        completion.rune_submitted(3);
        completion.rune_finished(3);
        assert_eq!(completion.completed(), 1);

        completion.rune_finished(2);
        assert_eq!(completion.completed(), 3);
    }

    /// While a subsurface buffer is being made, Rune draws the page's frames; Wayland never sees
    /// them, so it must not hold them back.
    #[test]
    fn frames_rune_drew_alone_complete_without_wayland() {
        let completion = Completion::default();
        for serial in 1..=3 {
            completion.rune_submitted(serial);
            completion.rune_finished(serial);
            assert_eq!(completion.completed(), serial);
        }

        completion.wayland_submitted(4);
        completion.wayland_finished(3);
        assert_eq!(completion.completed(), 3);
        completion.wayland_submitted(5);
        completion.wayland_finished(4);
        assert_eq!(completion.completed(), 4);
    }
}

/// Where a GPU frame went.
pub(super) enum Shown {
    /// To the tab's subsurface, which needs no frame of the window's.
    #[cfg(target_os = "linux")]
    Subsurface,
    /// To Rune, which draws it in the window's next frame.
    Rune,
    /// Rune draws this frame while its first Wayland buffer is being made.
    #[cfg(target_os = "linux")]
    RuneWaiting,
    /// Nowhere yet: its subsurface buffer is still being made, and the subsurface keeps showing
    /// the previous frame.
    #[cfg(target_os = "linux")]
    Waiting,
    /// Neither Rune nor the native layer can show this buffer.
    #[cfg(target_os = "linux")]
    NeedsBitmap,
}

/// `CALayerHost` shows the layers another process commits into a CoreAnimation context. It is
/// not public API, so it is looked up and checked before use, as Ladybird's own macOS UI does.
#[cfg(target_os = "macos")]
mod remote_layer {
    use objc2_05::encode::{Encode, Encoding, RefEncode};
    use objc2_05::rc::Retained;
    use objc2_05::runtime::{AnyClass, AnyObject};
    use objc2_05::{msg_send, sel};
    use std::ptr::NonNull;

    fn class() -> Option<&'static AnyClass> {
        let class = AnyClass::get("CALayerHost")?;
        let layer = AnyClass::get("CALayer")?;
        let is_layer = std::iter::successors(Some(class), |class| class.superclass())
            .any(|ancestor| std::ptr::eq(ancestor, layer));
        (is_layer
            && class.instance_method(sel!(contextId)).is_some()
            && class.instance_method(sel!(setContextId:)).is_some())
        .then_some(class)
    }

    pub(super) fn supported() -> bool {
        class().is_some()
    }

    pub(super) struct Host(Retained<AnyObject>);

    impl Host {
        pub(super) fn as_ptr(&self) -> NonNull<std::ffi::c_void> {
            NonNull::from(&*self.0).cast()
        }
    }

    /// Core Graphics' opaque colour. Typed rather than passed as an object, so the message to the
    /// layer carries `^{CGColor=}`, which is what `setBackgroundColor:` takes and what debug
    /// builds of `msg_send!` check for.
    #[repr(C)]
    struct CGColor {
        _opaque: [u8; 0],
    }

    // SAFETY: `CGColor` is an opaque Core Graphics struct, as its encoding says.
    unsafe impl Encode for CGColor {
        const ENCODING: Encoding = Encoding::Struct("CGColor", &[]);
    }

    // SAFETY: A `CGColorRef` is a pointer to that struct.
    unsafe impl RefEncode for CGColor {
        const ENCODING_REF: Encoding = Encoding::Pointer(&<Self as Encode>::ENCODING);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorCreateGenericRGB(r: f64, g: f64, b: f64, a: f64) -> *mut CGColor;
        fn CGColorRelease(color: *mut CGColor);
    }

    /// Fills `layer` with `rgba` behind its content.
    pub(super) fn set_background(layer: *const std::ffi::c_void, [r, g, b, a]: [f32; 4]) {
        // SAFETY: `layer` points to a live CALayer, held by the caller; the colour is created and
        // released here, and the layer retains its own copy.
        unsafe {
            let layer: &AnyObject = &*layer.cast();
            let color = CGColorCreateGenericRGB(r.into(), g.into(), b.into(), a.into());
            let _: () = msg_send![layer, setBackgroundColor: color];
            CGColorRelease(color);
        }
    }

    /// A layer showing context `context_id`.
    pub(super) fn host(context_id: u32) -> Option<Host> {
        // SAFETY: `class` checked that CALayerHost is a CALayer with a `contextId` property; the
        // new object is owned here.
        unsafe {
            let layer: *mut AnyObject = msg_send![class()?, new];
            let layer = Retained::from_raw(layer)?;
            let _: () = msg_send![&*layer, setContextId: context_id];
            Some(Host(layer))
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        /// Debug builds check a message's argument types, which a colour passed as an object failed.
        #[test]
        fn a_background_colour_reaches_a_layer_with_the_type_it_takes() {
            #[link(name = "QuartzCore", kind = "framework")]
            unsafe extern "C" {}
            let class = AnyClass::get("CALayer").expect("QuartzCore provides CALayer");
            // SAFETY: A new CALayer, owned and released here.
            let layer = unsafe {
                let raw: *mut AnyObject = msg_send![class, new];
                Retained::from_raw(raw).expect("a new layer")
            };
            set_background(std::ptr::from_ref(&*layer).cast(), [0.1, 0.2, 0.3, 1.0]);
        }
    }
}
