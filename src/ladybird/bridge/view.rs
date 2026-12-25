// SPDX-License-Identifier: GPL-3.0-only

//! A page view: its navigation, frame, input and accessibility commands.

use std::ffi::CString;
#[cfg(target_os = "linux")]
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::Rc;

use elaris_core::permissions::{PermissionKind, PermissionState};

use super::app::Owner;
use super::ffi::*;
use crate::engine_api::{MediaAction, MouseKind, PlaybackAction, WheelPhase};
use crate::ladybird::{
    DisplayMetadata, FileDragStage, Frame, GpuFrame, GpuPoll, Key, KeyEvent, MouseEvent,
    PasskeyAnswer, PastedContent, PinchEvent,
};

const NO_FRAME: i32 = 1;
const BUSY: i32 = 2;
#[cfg(target_os = "linux")]
const BITMAP_FRAME: i32 = 3;
const PIXEL_FORMAT_RGBA8: i32 = 1;
const KEY_PRESS: i32 = 1;
const KEY_RELEASE: i32 = 2;

/// One page view. It keeps its application alive and, like it, stays on the initializing thread.
pub struct WebView {
    pub(super) id: u64,
    pub(super) context: Rc<elaris_core::context::BrowsingContextId>,
    pub(super) raw: NonNull<RawView>,
    /// Keeps the bridge alive until after this view is destroyed.
    pub(super) _owner: Rc<Owner>,
}

impl WebView {
    pub fn set_shields(
        &self,
        enabled: bool,
        sites: &[String],
        rules: Option<&std::ffi::CStr>,
    ) -> Result<(), String> {
        let json = CString::new(serde_json::to_vec(sites).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        status_result(unsafe {
            elaris_ladybird_set_view_shields(
                self.raw.as_ptr(),
                enabled.into(),
                json.as_ptr(),
                rules.map_or(std::ptr::null(), std::ffi::CStr::as_ptr),
            )
        })
    }

    pub fn shields_snapshot(
        &self,
        logging: Option<bool>,
    ) -> Result<crate::engine_api::ShieldsSnapshot, String> {
        let mut json = std::ptr::null_mut();
        status_result(unsafe {
            elaris_ladybird_shields_snapshot(
                self.raw.as_ptr(),
                logging.map_or(-1, i32::from),
                &mut json,
            )
        })?;
        let result = serde_json::from_slice(unsafe { std::ffi::CStr::from_ptr(json) }.to_bytes());
        unsafe { elaris_ladybird_free_string(json) };
        result.map_err(|_| "Invalid Shields snapshot".into())
    }

    /// Which context this view belongs to.
    pub fn context(&self) -> elaris_core::context::BrowsingContextId {
        *self.context
    }

    pub fn is_private(&self) -> bool {
        self.context.kind() == elaris_core::context::SessionKind::Private
    }
    pub fn set_display_metadata(&self, display: DisplayMetadata) -> Result<(), String> {
        // SAFETY: The view is live and owned by this thread.
        status_result(unsafe {
            elaris_ladybird_set_display_metadata(
                self.raw.as_ptr(),
                display.id.unwrap_or(0),
                display.refresh_rate,
            )
        })
    }

    /// Searches the page case-insensitively and highlights all matches.
    pub fn find(&mut self, query: &str, request_id: u64) -> Result<(), String> {
        let query = CString::new(query)
            .map_err(|_| "find query contains an interior NUL byte".to_owned())?;
        // SAFETY: The view is live on its owner's thread and the query outlives the call.
        status_result(unsafe {
            elaris_ladybird_find(self.raw.as_ptr(), query.as_ptr(), request_id)
        })
    }

    /// Selects the next highlighted match and reports its position asynchronously.
    pub fn find_next(&mut self, request_id: u64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_find_next(self.raw.as_ptr(), request_id) })
    }

    /// Selects the previous highlighted match and reports its position asynchronously.
    pub fn find_previous(&mut self, request_id: u64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_find_previous(self.raw.as_ptr(), request_id) })
    }

    /// Asks the active document to exit element fullscreen.
    pub fn exit_web_fullscreen(&mut self) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe { elaris_ladybird_exit_web_fullscreen(self.raw.as_ptr()) })
    }

    /// Starts or stops reporting the page's accessibility tree. Starting asks for it whole.
    pub fn set_accessibility(&mut self, enabled: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe {
            elaris_ladybird_set_accessibility(self.raw.as_ptr(), i32::from(enabled))
        })
    }

    /// Asks the page to `"press"`, `"focus"` or `"scroll_into_view"` an accessibility node.
    pub fn accessibility_action(&mut self, node: i64, action: &str) -> Result<(), String> {
        let action = CString::new(action).map_err(|error| error.to_string())?;
        // SAFETY: The view is live on its owner thread and borrows the string for this call.
        status_result(unsafe {
            elaris_ladybird_accessibility_action(self.raw.as_ptr(), node, action.as_ptr())
        })
    }

    /// Sets a range input's value. The page ignores any other kind of node.
    pub fn accessibility_set_value(&mut self, node: i64, value: f64) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe {
            elaris_ladybird_accessibility_set_value(self.raw.as_ptr(), node, value)
        })
    }

    pub fn accessibility_set_text(
        &mut self,
        node: i64,
        text: &str,
        replace_selection: bool,
    ) -> Result<(), String> {
        let text = CString::new(text).map_err(|error| error.to_string())?;
        // SAFETY: The view is live on its owner thread and borrows the string for this call.
        status_result(unsafe {
            elaris_ladybird_accessibility_set_text(
                self.raw.as_ptr(),
                node,
                text.as_ptr(),
                replace_selection.into(),
            )
        })
    }

    /// Sets the caret (`start == end`) or selection in a text node, in character offsets.
    pub fn accessibility_select(&mut self, node: i64, start: i32, end: i32) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe {
            elaris_ladybird_accessibility_select(self.raw.as_ptr(), node, start, end)
        })
    }

    /// Answers the view's current external link request; stale ids are ignored.
    pub fn reply_to_external_url(&mut self, request_id: u64, open: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe {
            elaris_ladybird_reply_to_external_url(self.raw.as_ptr(), request_id, i32::from(open))
        })
    }

    /// Answers a step of a passkey ceremony; a step the ceremony has left is ignored.
    pub fn reply_to_passkey(
        &mut self,
        request_id: u64,
        answer: PasskeyAnswer,
    ) -> Result<(), String> {
        let view = self.raw.as_ptr();
        // SAFETY: The view is live on its owner thread, and the PIN's bytes outlive the call.
        status_result(unsafe {
            match answer {
                PasskeyAnswer::Choose(index) => {
                    let index = i32::try_from(index).map_err(|error| error.to_string())?;
                    elaris_ladybird_reply_to_passkey(view, request_id, index)
                }
                PasskeyAnswer::Cancel => elaris_ladybird_reply_to_passkey(view, request_id, -1),
                PasskeyAnswer::Pin(pin) => {
                    let pin = CString::new(pin).map_err(|error| error.to_string())?;
                    elaris_ladybird_reply_to_passkey_pin(view, request_id, pin.as_ptr())
                }
            }
        })
    }

    /// Replies to the active permission prompt if its document still owns it.
    pub fn reply_to_permission(
        &mut self,
        request_id: u64,
        choice: Option<bool>,
    ) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe {
            elaris_ladybird_reply_to_permission(
                self.raw.as_ptr(),
                request_id,
                permission_choice(choice),
            )
        })
    }

    /// Allows the active permission prompt only while its site is in use. Nothing is saved.
    pub fn allow_permission_while_visiting(&mut self, request_id: u64) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe {
            elaris_ladybird_reply_to_permission(
                self.raw.as_ptr(),
                request_id,
                PERMISSION_ALLOW_WHILE_VISITING,
            )
        })
    }

    /// Reads or changes one decision for the committed origin of a private view.
    pub fn private_site_permission(
        &mut self,
        origin: &str,
        kind: PermissionKind,
        choice: Option<PermissionState>,
    ) -> Result<Option<PermissionState>, String> {
        let origin = CString::new(origin).map_err(|error| error.to_string())?;
        let key = CString::new(kind.key()).map_err(|error| error.to_string())?;
        let mut result = -1;
        // SAFETY: The view is live on its owner thread; the strings and out pointer last for the call.
        status_result(unsafe {
            elaris_ladybird_private_site_permission(
                self.raw.as_ptr(),
                origin.as_ptr(),
                key.as_ptr(),
                choice.map_or(-1, |state| permission_choice(state.choice())),
                &mut result,
            )
        })?;
        Ok(match result {
            0 => Some(PermissionState::Ask),
            1 => Some(PermissionState::Allow),
            2 => Some(PermissionState::Block),
            _ => None,
        })
    }

    pub fn reply_to_authentication(
        &mut self,
        request_id: u64,
        credentials: Option<&crate::engine_api::AuthenticationCredentials>,
    ) -> Result<(), String> {
        let (username, username_size, password, password_size) = match credentials {
            Some(value) => (
                value.username.as_ptr(),
                value.username.len(),
                value.password.as_ptr(),
                value.password.len(),
            ),
            None => (std::ptr::null(), 0, std::ptr::null(), 0),
        };
        // SAFETY: Both UTF-8 buffers live through the owner-thread call. Only cancellation passes a null username.
        status_result(unsafe {
            elaris_ladybird_reply_to_authentication(
                self.raw.as_ptr(),
                request_id,
                username,
                username_size,
                password,
                password_size,
            )
        })
    }

    /// Replies to the requested page dialog if its document still owns it.
    pub fn reply_to_dialog(
        &mut self,
        request_id: u64,
        response: Option<&str>,
    ) -> Result<(), String> {
        let text = response.unwrap_or_default();
        // SAFETY: The view is live on its owner thread and the text is borrowed for the call.
        status_result(unsafe {
            elaris_ladybird_reply_to_dialog(
                self.raw.as_ptr(),
                request_id,
                i32::from(response.is_some()),
                text.as_ptr(),
                text.len(),
            )
        })
    }

    /// Replies to the picker that still owns the request ID.
    pub fn reply_to_picker(
        &mut self,
        request_id: u64,
        response: Option<&[u8]>,
    ) -> Result<(), String> {
        let (bytes, size) =
            response.map_or((std::ptr::null(), 0), |bytes| (bytes.as_ptr(), bytes.len()));
        // SAFETY: The view belongs to this thread and the response is borrowed for the call.
        status_result(unsafe {
            elaris_ladybird_reply_to_picker(self.raw.as_ptr(), request_id, bytes, size)
        })
    }

    /// Asks the live page whether the tab can close, including its beforeunload handler.
    pub fn preflight_close(&mut self) -> Result<(), String> {
        // SAFETY: The handle belongs to this live view on its owner thread.
        status_result(unsafe { elaris_ladybird_preflight_close(self.raw.as_ptr()) })
    }

    pub fn find_end(&mut self) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_find_end(self.raw.as_ptr()) })
    }

    /// Reads the selected webpage text asynchronously without blocking the owner thread.
    pub fn selected_text(&mut self, request_id: u64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_selected_text(self.raw.as_ptr(), request_id) })
    }

    pub fn preview_element(
        &mut self,
        point: Option<[i32; 2]>,
        depth: Option<u8>,
    ) -> Result<(), String> {
        let mode = depth.map_or(if point.is_some() { -1 } else { -2 }, i32::from);
        let [x, y] = point.unwrap_or_default();
        status_result(unsafe { elaris_ladybird_preview_element(self.raw.as_ptr(), mode, x, y) })
    }

    pub fn pick_element(&mut self, request_id: u64, [x, y]: [i32; 2]) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_pick_element(self.raw.as_ptr(), request_id, x, y) })
    }

    /// Saves a PNG of the visible page, or the whole page, to the download directory.
    pub fn take_screenshot(&mut self, full: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe {
            elaris_ladybird_take_screenshot(self.raw.as_ptr(), i32::from(full))
        })
    }

    /// Translates the page into `language`, or downloads what that needs; with no language, shows
    /// the page as it was.
    pub fn translate(&mut self, language: &str, download: bool) -> Result<(), String> {
        let language = CString::new(language)
            .map_err(|_| "language contains an interior NUL byte".to_owned())?;
        // SAFETY: The view is live on its owner's thread, and the string outlives the call.
        status_result(unsafe {
            elaris_ladybird_translate(self.raw.as_ptr(), language.as_ptr(), i32::from(download))
        })
    }

    /// Asks Ladybird to keep what this hidden tab holds so its view can close. It answers with
    /// [`Event::Discarded`](crate::ladybird::Event::Discarded). A forced request sleeps any hidden
    /// tab, even one Ladybird would keep loaded.
    pub fn discard(&mut self, memory_pressure: bool, force: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe {
            elaris_ladybird_discard(
                self.raw.as_ptr(),
                i32::from(memory_pressure),
                i32::from(force),
            )
        })
    }

    /// Gives this new view the history and state its tab had when it went to sleep. False when
    /// there is none, and the page must be loaded instead.
    pub fn restore_discarded(&mut self) -> Result<bool, String> {
        // SAFETY: The view is live on its owner's thread.
        match unsafe { elaris_ladybird_restore_discarded(self.raw.as_ptr()) } {
            1 => Ok(true),
            0 => Ok(false),
            _ => Err(super::ffi::last_error()),
        }
    }

    pub fn load(&mut self, url: &str) -> Result<(), String> {
        let url = CString::new(url).map_err(|_| "URL contains an interior NUL byte".to_owned())?;
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_load(self.raw.as_ptr(), url.as_ptr()) })
    }

    pub fn check_search_host(&mut self, input: &str, request: u64) {
        if let Ok(input) = CString::new(input) {
            // SAFETY: The owner-thread call borrows the input only to start the lookup.
            unsafe { elaris_ladybird_check_search_host(self.raw.as_ptr(), input.as_ptr(), request) }
        }
    }

    pub fn extension(&mut self, command: crate::ladybird::ExtensionCommand) -> Result<(), String> {
        use crate::ladybird::ExtensionCommand::*;
        let (action, token) = match command {
            Click(serial) => (1, serial),
            Remove(serial) => (2, serial),
            Answer(token, accepted) => (if accepted { 4 } else { 5 }, token),
        };
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe { elaris_ladybird_extension(self.raw.as_ptr(), action, token) })
    }

    pub fn extension_command(&mut self, shortcut: &str) -> Result<(), String> {
        let shortcut = CString::new(shortcut).map_err(|_| "invalid extension shortcut")?;
        // SAFETY: The view and shortcut live through this call on the engine thread.
        status_result(unsafe {
            elaris_ladybird_extension_command(self.raw.as_ptr(), shortcut.as_ptr())
        })
    }

    pub fn reload(&mut self) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_reload(self.raw.as_ptr()) })
    }

    /// Reloads the current page without using cached resources.
    pub fn reload_bypassing_cache(&mut self) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_reload_bypassing_cache(self.raw.as_ptr()) })
    }

    /// Opens the page's highlighted source in a new tab, reported as a source tab event.
    pub fn view_source(&mut self) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_view_source(self.raw.as_ptr()) })
    }

    /// Sets the page zoom factor.
    pub fn set_zoom(&mut self, zoom: f64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread; the bridge validates zoom.
        status_result(unsafe { elaris_ladybird_set_zoom(self.raw.as_ptr(), zoom) })
    }

    pub fn stop_loading(&mut self) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_stop_loading(self.raw.as_ptr()) })
    }

    /// Requests the targets in one direction of the view's session history.
    pub fn navigation_items(&mut self, direction: i32, request: u64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread and the bridge validates the direction.
        status_result(unsafe {
            elaris_ladybird_navigation_items(self.raw.as_ptr(), direction, request)
        })
    }

    /// Traverses to a step reported by the view's session history.
    pub fn traverse_to_step(&mut self, step: i32) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_traverse_to_step(self.raw.as_ptr(), step) })
    }

    /// Moves through the session history: -1 goes back, 1 forward.
    pub fn traverse_history(&mut self, delta: i32) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_traverse_history(self.raw.as_ptr(), delta) })
    }

    /// Whether the view is on screen; a hidden one stops painting.
    pub fn set_visible(&mut self, visible: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_set_visible(self.raw.as_ptr(), visible.into()) })
    }

    /// Sets the viewport in device pixels and the display scale it is laid out at.
    pub fn resize(&mut self, width: i32, height: i32, scale: f64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_resize(self.raw.as_ptr(), width, height, scale) })
    }

    /// The frame on display, or `None` before the first one.
    pub fn frame(&self) -> Result<Option<Frame>, String> {
        let mut raw = RawFrame::default();
        // SAFETY: The view is live on its owner's thread and `raw` is a valid output.
        match unsafe { elaris_ladybird_frame(self.raw.as_ptr(), &mut raw) } {
            0 => {}
            NO_FRAME => return Ok(None),
            _ => return Err(last_error()),
        }
        // Copying sizes its buffer from these, so anything but the documented layout is refused.
        if raw.format != PIXEL_FORMAT_RGBA8
            || raw.width <= 0
            || raw.height <= 0
            || i64::from(raw.stride) != i64::from(raw.width) * 4
        {
            return Err("Ladybird described an unsupported frame".to_owned());
        }
        Ok(Some(Frame {
            width: raw.width as u32,
            height: raw.height as u32,
            stride: raw.stride as usize,
            scale: raw.device_pixel_ratio,
            damage: [
                raw.damage_x,
                raw.damage_y,
                raw.damage_width,
                raw.damage_height,
            ],
            serial: raw.serial,
        }))
    }

    /// Makes [`Self::gpu_frame`] available (macOS and Linux). Once on, call [`Self::release_frames`] as
    /// the host's GPU finishes frames.
    pub fn set_gpu_frames(&mut self, enabled: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_set_gpu_frames(self.raw.as_ptr(), enabled.into()) })
    }

    /// Lets the Compositor show the view's frames itself, in a CoreAnimation context it reports
    /// with [`Event::RemoteLayer`] (macOS). Frames then arrive there, not through [`Self::gpu_frame`].
    pub fn set_remote_layer(&mut self, enabled: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe {
            elaris_ladybird_set_remote_layer(self.raw.as_ptr(), enabled.into())
        })
    }

    /// Asks for the frame on display; it arrives as [`Event::Snapshot`]. Unlike
    /// [`Self::copy_frame`], it works while a remote layer shows the frames.
    pub fn request_snapshot(&mut self, revision: u64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_request_snapshot(self.raw.as_ptr(), revision) })
    }

    /// Copies the frame on display into a GPU surface of the bridge's own.
    pub fn gpu_frame(&self) -> Result<GpuPoll, String> {
        let mut raw = RawGpuFrame::default();
        // SAFETY: The view is live on its owner's thread and `raw` is a valid output.
        match unsafe { elaris_ladybird_gpu_frame(self.raw.as_ptr(), &mut raw) } {
            0 => {}
            NO_FRAME => return Ok(GpuPoll::NoFrame),
            BUSY => return Ok(GpuPoll::Busy),
            #[cfg(target_os = "linux")]
            BITMAP_FRAME => return Ok(GpuPoll::Bitmap),
            _ => return Err(last_error()),
        }
        #[cfg(target_os = "linux")]
        let owned_fd = (raw.dmabuf_fd >= 0).then(|| {
            // SAFETY: The bridge duplicated this descriptor for the host, which owns it now.
            unsafe { std::os::fd::OwnedFd::from_raw_fd(raw.dmabuf_fd) }
        });
        #[cfg(target_os = "macos")]
        let shared = !raw.io_surface.is_null();
        #[cfg(target_os = "linux")]
        let shared = owned_fd.is_some();
        if !shared || raw.width <= 0 || raw.height <= 0 {
            return Err("Ladybird described an unsupported GPU frame".to_owned());
        }
        Ok(GpuPoll::Frame(GpuFrame {
            #[cfg(target_os = "macos")]
            io_surface: raw.io_surface,
            #[cfg(target_os = "linux")]
            dmabuf: crate::ladybird::DmabufPlane {
                fd: owned_fd.ok_or_else(|| {
                    "Ladybird sent a DMA-BUF frame without a descriptor".to_owned()
                })?,
                offset: raw.dmabuf_offset,
                stride: raw.dmabuf_stride,
                format: raw.dmabuf_format,
                modifier: raw.dmabuf_modifier,
                size: [raw.dmabuf_width as u32, raw.dmabuf_height as u32],
            },
            #[cfg(target_os = "linux")]
            bitmap_id: raw.bitmap_id,
            width: raw.width as u32,
            height: raw.height as u32,
            scale: raw.device_pixel_ratio,
            serial: raw.serial,
        }))
    }

    /// Tells the bridge the host's GPU has finished drawing the frame `completed_serial`, so the
    /// surfaces of older frames can take new ones.
    pub fn release_frames(&mut self, completed_serial: u64) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe {
            elaris_ladybird_release_frames(self.raw.as_ptr(), completed_serial)
        })
    }

    /// Copies the frame `frame` described into a new RGBA buffer and clears its damage.
    pub fn copy_frame(&mut self, frame: &Frame) -> Result<Vec<u8>, String> {
        self.copy_frame_into(frame, Vec::new())
    }

    pub fn copy_frame_into(&mut self, frame: &Frame, mut rgba: Vec<u8>) -> Result<Vec<u8>, String> {
        // Left uninitialised: zeroing a frame-sized buffer costs as much as a fast copy.
        let length = frame
            .stride
            .checked_mul(frame.height as usize)
            .ok_or("Ladybird frame is too large")?;
        rgba.clear();
        rgba.try_reserve_exact(length).map_err(|e| e.to_string())?;
        // SAFETY: The buffer has room for `length` bytes; C++ checks it matches the frame.
        let status =
            unsafe { elaris_ladybird_copy_frame(self.raw.as_ptr(), rgba.as_mut_ptr(), length) };
        status_result(status)?;
        // SAFETY: A successful copy wrote every byte of the frame.
        unsafe { rgba.set_len(length) };
        Ok(rgba)
    }

    pub fn edit(&mut self, edit: &crate::ladybird::Edit) -> Result<(), String> {
        use crate::ladybird::Edit::*;
        let (command, text): (i32, &str) = match edit {
            Copy => (0, ""),
            Cut => (1, ""),
            SelectAll => (2, ""),
            Mark(s) => (3, s),
            Commit(s) => (4, s),
            Paste(content) => return self.paste(content),
        };
        // SAFETY: Text is borrowed only during this call on the view's owner thread.
        status_result(unsafe {
            elaris_ladybird_edit(self.raw.as_ptr(), command, text.as_ptr(), text.len())
        })
    }

    /// Pastes the clipboard into the focused field, with each representation the page can take.
    fn paste(&mut self, content: &PastedContent) -> Result<(), String> {
        let html = content.html.as_deref().unwrap_or_default().as_bytes();
        let png = content.png.as_deref().unwrap_or_default();
        let clipboard = RawClipboard {
            text: content.text.as_ptr(),
            text_length: content.text.len(),
            html: html.as_ptr(),
            html_length: html.len(),
            png: png.as_ptr(),
            png_length: png.len(),
        };
        // SAFETY: The clipboard borrows its bytes from `content`, which outlives the call on the view's owner thread.
        status_result(unsafe {
            elaris_ladybird_paste(
                self.raw.as_ptr(),
                &clipboard,
                i32::from(content.plain_text_only),
            )
        })
    }

    pub fn load_prepared(&mut self, source: u64, request: u64) -> Result<(), String> {
        // SAFETY: The bridge resolves both identifiers on the owner thread.
        status_result(unsafe { elaris_ladybird_load_prepared(self.raw.as_ptr(), source, request) })
    }

    /// Releases a prepared navigation Elaris chose not to open.
    pub fn discard_prepared(&mut self, request: u64) -> Result<(), String> {
        // SAFETY: The view lives on the calling engine thread.
        status_result(unsafe { elaris_ladybird_discard_prepared(self.raw.as_ptr(), request) })
    }

    /// Keeps the link the context menu `request` was opened on, for `load_prepared` in another view.
    pub fn prepare_context_target(&mut self, request: u64) -> Result<(), String> {
        // SAFETY: The bridge checks that this request is still current.
        status_result(unsafe { elaris_ladybird_prepare_context_target(self.raw.as_ptr(), request) })
    }

    /// Opens the link the context menu `request` was opened on in Peek, as a Shift click would.
    pub fn peek_context_target(&mut self, request: u64) -> Result<(), String> {
        // SAFETY: The bridge checks that this request is still current.
        status_result(unsafe { elaris_ladybird_peek_context_target(self.raw.as_ptr(), request) })
    }

    /// Asks for the image the context menu `request` was opened on, which arrives as
    /// [`Event::ContextImage`](crate::ladybird::Event::ContextImage).
    pub fn copy_context_image(&mut self, request: u64) -> Result<(), String> {
        // SAFETY: The bridge checks that this request is still current.
        status_result(unsafe { elaris_ladybird_copy_context_image(self.raw.as_ptr(), request) })
    }

    pub fn open_context_target(&mut self, request: u64, new_tab: bool) -> Result<(), String> {
        // SAFETY: The bridge checks that this request is still current.
        status_result(unsafe {
            elaris_ladybird_open_context_target(self.raw.as_ptr(), request, new_tab.into())
        })
    }

    /// Clicks an extension's item of the last page menu, which the extension hears of.
    pub fn click_extension_menu_item(&mut self, item: u64) -> Result<(), String> {
        // SAFETY: The view lives on the calling engine thread, and the engine ignores an item
        // that is no longer in its last menu.
        status_result(unsafe {
            elaris_ladybird_click_extension_menu_item(self.raw.as_ptr(), item, 0)
        })
    }

    pub fn media_action(&mut self, action: crate::ladybird::MediaAction) -> Result<(), String> {
        // SAFETY: The view lives on the calling engine thread.
        status_result(unsafe {
            elaris_ladybird_media_action(
                self.raw.as_ptr(),
                match action {
                    MediaAction::TogglePlay => 1,
                    MediaAction::ToggleMute => 2,
                    MediaAction::TogglePictureInPicture => 3,
                },
            )
        })
    }

    pub fn playback(&mut self, action: PlaybackAction) -> Result<(), String> {
        let (command, seconds) = match action {
            PlaybackAction::Play => (1, 0.0),
            PlaybackAction::Pause => (2, 0.0),
            PlaybackAction::Previous => (3, 0.0),
            PlaybackAction::Next => (4, 0.0),
            PlaybackAction::Seek(seconds) => (5, seconds),
        };
        status_result(unsafe { elaris_ladybird_playback(self.raw.as_ptr(), command, seconds) })
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<(), String> {
        // SAFETY: The view lives on the calling engine thread.
        status_result(unsafe { elaris_ladybird_set_muted(self.raw.as_ptr(), muted.into()) })
    }

    pub fn set_screen_origin(&mut self, [x, y]: [i32; 2]) -> Result<(), String> {
        status_result(unsafe { elaris_ladybird_set_screen_origin(self.raw.as_ptr(), x, y) })
    }

    pub fn mouse_event(&mut self, event: MouseEvent) -> Result<(), String> {
        let raw = RawMouseEvent {
            kind: match event.kind {
                MouseKind::Down => 1,
                MouseKind::Up => 2,
                MouseKind::Move => 3,
                MouseKind::Leave => 4,
                MouseKind::Wheel => 5,
                MouseKind::Cancel => 6,
            },
            x: event.x,
            y: event.y,
            button: event.button,
            buttons: event.buttons,
            modifiers: event.modifiers,
            wheel_delta_x: event.wheel.0,
            wheel_delta_y: event.wheel.1,
            wheel_precise: event.precise.into(),
            wheel_phase: match event.phase {
                WheelPhase::None => 0,
                WheelPhase::Ongoing => 1,
                WheelPhase::Momentum => 2,
                WheelPhase::Ended => 3,
            },
            click_count: event.clicks,
            locked: event.locked_movement.is_some().into(),
            locked_movement_x: event.locked_movement.map_or(0.0, |movement| movement.0),
            locked_movement_y: event.locked_movement.map_or(0.0, |movement| movement.1),
        };
        // SAFETY: The view is live on its owner's thread and `raw` outlives the call.
        status_result(unsafe { elaris_ladybird_mouse_event(self.raw.as_ptr(), &raw) })
    }

    pub fn pinch_event(&mut self, event: PinchEvent) -> Result<(), String> {
        let raw = RawPinchEvent {
            x: event.x,
            y: event.y,
            modifiers: event.modifiers,
            scale_delta: event.scale_delta,
            continues_gesture: event.continues.into(),
        };
        // SAFETY: The view is live on its owner's thread and `raw` outlives the call.
        status_result(unsafe { elaris_ladybird_pinch_event(self.raw.as_ptr(), &raw) })
    }

    /// Answers the page's pointer lock request: granted once the host holds the pointer, or refused.
    pub fn answer_pointer_lock(&mut self, granted: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe {
            elaris_ladybird_answer_pointer_lock(self.raw.as_ptr(), i32::from(granted))
        })
    }

    /// Releases the pointer lock the page holds.
    pub fn release_pointer_lock(&mut self) -> Result<(), String> {
        // SAFETY: The view is live on its owner thread.
        status_result(unsafe { elaris_ladybird_release_pointer_lock(self.raw.as_ptr()) })
    }

    /// Sends one stage of a file drag from another app at a device-pixel point. `paths` are the
    /// dragged files; the bridge needs them on the drag's start.
    pub fn file_drag_event(
        &mut self,
        stage: FileDragStage,
        point: [i32; 2],
        modifiers: i32,
        paths: &[PathBuf],
    ) -> Result<(), String> {
        // Each path ends in a NUL byte, as the file picker's reply does.
        let mut bytes = Vec::new();
        for path in paths {
            bytes.extend_from_slice(path.as_os_str().as_encoded_bytes());
            bytes.push(0);
        }
        // SAFETY: The view is live on its owner's thread and `bytes` outlives the call.
        status_result(unsafe {
            elaris_ladybird_file_drag_event(
                self.raw.as_ptr(),
                match stage {
                    FileDragStage::Start => 1,
                    FileDragStage::Move => 2,
                    FileDragStage::End => 3,
                    FileDragStage::Drop => 4,
                },
                point[0],
                point[1],
                modifiers,
                bytes.as_ptr(),
                bytes.len(),
            )
        })
    }

    pub fn key_event(&mut self, event: KeyEvent) -> Result<(), String> {
        let (key, code_point) = match event.key {
            Key::Character(c) => (1, u32::from(c)),
            Key::Return => (2, 0),
            Key::Backspace => (3, 0),
            Key::Delete => (4, 0),
            Key::Tab => (5, 0),
            Key::Escape => (6, 0),
            Key::Left => (7, 0),
            Key::Right => (8, 0),
            Key::Up => (9, 0),
            Key::Down => (10, 0),
            Key::Home => (11, 0),
            Key::End => (12, 0),
            Key::PageUp => (13, 0),
            Key::PageDown => (14, 0),
            Key::Function(n @ 1..=19) => (32 + i32::from(n) - 1, 0),
            Key::Function(_) => return Err("unsupported function key".into()),
            Key::Insert => (15, 0),
            Key::PrintScreen => (16, 0),
            Key::ScrollLock => (17, 0),
            Key::Pause => (18, 0),
            Key::ShiftLeft => (19, 0),
            Key::ShiftRight => (20, 0),
            Key::ControlLeft => (21, 0),
            Key::ControlRight => (22, 0),
            Key::AltLeft => (23, 0),
            Key::AltRight => (24, 0),
            Key::SuperLeft => (25, 0),
            Key::SuperRight => (26, 0),
            Key::CapsLock => (27, 0),
            Key::NumLock => (28, 0),
            Key::ContextMenu => (29, 0),
        };
        let raw = RawKeyEvent {
            kind: if event.pressed {
                KEY_PRESS
            } else {
                KEY_RELEASE
            },
            key,
            modifiers: event.modifiers,
            code_point,
            repeat: event.repeat.into(),
        };
        // SAFETY: The view is live on its owner's thread and `raw` outlives the call.
        status_result(unsafe { elaris_ladybird_key_event(self.raw.as_ptr(), &raw) })
    }

    pub fn set_focus(&mut self, focused: bool) -> Result<(), String> {
        // SAFETY: The view is live on its owner's thread.
        status_result(unsafe { elaris_ladybird_set_focus(self.raw.as_ptr(), focused.into()) })
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        // SAFETY: The view handle is uniquely owned by this wrapper and its bridge is still alive.
        unsafe { elaris_ladybird_destroy_view(self.raw.as_ptr()) };
    }
}
