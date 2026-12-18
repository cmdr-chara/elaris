// SPDX-License-Identifier: GPL-3.0-only

//! Event callback trampolines: decodes the bridge's C event stream into Rust events.

use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use crate::ladybird::{Event, Favicon};
use elaris_core::downloads::{Status as DownloadStatus, Update as DownloadUpdate};

#[repr(C)]
pub(super) struct RawEvent {
    kind: i32,
    view_id: u64,
    text: *const c_char,
    value: i32,
    favicon_rgba: *const u8,
    favicon_width: i32,
    favicon_height: i32,
    favicon_stride: i32,
    request_id: u64,
    selection: *const c_char,
    caret: [i32; 4],
    download_id: u64,
    bytes_downloaded: u64,
    total_bytes: u64,
    has_total_bytes: i32,
    download_status: i32,
    destination: *const c_char,
    error: *const c_char,
    current_match_index: u64,
    total_match_count: u64,
    has_total_match_count: i32,
    width: i32,
    height: i32,
    extension_menus: *const c_char,
}

const HISTORY_BACK: i32 = 1;
const HISTORY_FORWARD: i32 = 2;
const FIND_RESULT: i32 = 13;
const SELECTED_TEXT: i32 = 14;

pub(super) type EventCallback = unsafe extern "C" fn(*mut c_void, *const RawEvent);

#[derive(Default)]
pub(super) struct SessionDownloads {
    pub(super) owners: std::collections::HashMap<
        elaris_core::context::NativeSessionId,
        std::rc::Weak<elaris_core::context::BrowsingContextId>,
    >,
    active: std::collections::HashMap<
        (elaris_core::context::NativeSessionId, u64),
        std::rc::Rc<elaris_core::context::BrowsingContextId>,
    >,
}

impl SessionDownloads {
    fn update(
        &mut self,
        session: elaris_core::context::NativeSessionId,
        id: u64,
        status: DownloadStatus,
    ) {
        let Some(owner) = self.owners.get(&session).and_then(std::rc::Weak::upgrade) else {
            return;
        };
        if matches!(
            status,
            DownloadStatus::Downloading | DownloadStatus::Pending
        ) {
            self.active.insert((session, id), owner);
        } else {
            self.active.remove(&(session, id));
        }
    }
}

pub(super) struct CallbackState {
    pub(super) downloads: SessionDownloads,
    pub(super) callback: Box<dyn FnMut(u64, Event)>,
    pub(super) panicked: bool,
}

// The C++ callback executes synchronously from the owner's event-loop pump.
pub(super) unsafe extern "C" fn dispatch(context: *mut c_void, raw: *const RawEvent) {
    if context.is_null() || raw.is_null() {
        return;
    }
    // SAFETY: `Owner` keeps this boxed state alive until after the C++ bridge is destroyed, and
    // no Rust reference to it exists while C++ runs the pump that calls back.
    let state = unsafe { &mut *context.cast::<CallbackState>() };
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: C++ supplies a valid event and a borrowed, NUL-terminated event string for this call.
        let raw = unsafe { &*raw };
        let text = if raw.text.is_null() {
            String::new()
        } else {
            // SAFETY: Event text is documented by the C API as borrowed through callback return.
            unsafe { CStr::from_ptr(raw.text) }
                .to_string_lossy()
                .into_owned()
        };
        let event = match raw.kind {
            1 => Event::Navigation(text),
            2 => Event::Title(text),
            3 => Event::Loading(raw.value != 0),
            4 => Event::ReadyToPaint,
            5 => Event::History {
                back: raw.value & HISTORY_BACK != 0,
                forward: raw.value & HISTORY_FORWARD != 0,
            },
            6 => Event::Favicon(copy_favicon(raw)),
            7 => Event::NewTab {
                url: text,
                request: raw.request_id,
                activate: raw.value != 0,
            },
            8 => Event::ContextMenu(crate::ladybird::PageMenu {
                request: raw.request_id,
                url: text,
                image: raw.value & 1 != 0,
                copyable_image: raw.value & 128 != 0,
                editable: raw.value & 2 != 0,
                media: (raw.value & 4 != 0).then_some(crate::ladybird::MediaMenu {
                    playing: raw.value & 8 != 0,
                    muted: raw.value & 16 != 0,
                    can_enter_picture_in_picture: raw.value & 32 != 0,
                    in_picture_in_picture: raw.value & 64 != 0,
                }),
                extensions: if raw.extension_menus.is_null() {
                    Vec::new()
                } else {
                    // SAFETY: The bridge lends this string for the duration of the callback.
                    let json = unsafe { CStr::from_ptr(raw.extension_menus) }.to_string_lossy();
                    crate::ladybird::ExtensionMenu::parse_list(&json)
                },
                selection: if raw.selection.is_null() {
                    String::new()
                } else {
                    // SAFETY: The bridge lends this string for the duration of the callback.
                    unsafe { CStr::from_ptr(raw.selection) }
                        .to_string_lossy()
                        .into_owned()
                },
            }),
            9 => Event::Clipboard(text),
            10 => Event::ImeCaret((raw.value != 0).then_some(raw.caret)),
            45 | 46 => match extension_event(raw, text) {
                Some(event) => event,
                None => return,
            },
            44 => Event::PointerLock(raw.value != 0),
            11 => Event::NavigationCommitted(text),
            15 => Event::Peek {
                url: text,
                request: raw.request_id,
            },
            16 => Event::LoadError(text),
            21 => Event::CloseDecision(raw.value != 0),
            23 => Event::NavigationItems {
                request: raw.request_id,
                items: serde_json::from_str(&text).unwrap_or_default(),
            },
            22 => Event::FormPicker(
                serde_json::from_str(&text)
                    .ok()
                    .map(|picker| (raw.request_id, picker)),
            ),
            17 => Event::HoveredLink(text),
            18 => Event::Tooltip(text),
            19 => Event::Cursor(text),
            20 => {
                use crate::ladybird::{PageDialog, PageDialogKind};
                let kind = match raw.value {
                    1 => Some(PageDialogKind::Alert),
                    2 => Some(PageDialogKind::Confirm),
                    3 => Some(PageDialogKind::Prompt),
                    4 => Some(PageDialogKind::BeforeUnload),
                    _ => None,
                };
                Event::PageDialog(kind.map(|kind| PageDialog {
                    request_id: raw.request_id,
                    kind,
                    message: text,
                    default_text: if raw.selection.is_null() {
                        String::new()
                    } else {
                        // SAFETY: The bridge lends this string for the duration of the callback.
                        unsafe { CStr::from_ptr(raw.selection) }
                            .to_string_lossy()
                            .into_owned()
                    },
                }))
            }
            24 | 25 => {
                let key = if raw.selection.is_null() {
                    String::new()
                } else {
                    // SAFETY: The bridge lends this NUL-terminated string through callback return.
                    unsafe { CStr::from_ptr(raw.selection) }
                        .to_string_lossy()
                        .into_owned()
                };
                // Elaris names Ladybird's geolocation permission "location".
                let key = if key == "geolocation" {
                    "location".into()
                } else {
                    key
                };
                if raw.kind == 24 {
                    Event::PermissionPrompt((raw.value != 0).then_some(
                        crate::ladybird::PermissionPrompt {
                            request_id: raw.request_id,
                            requesting_origin: if raw.destination.is_null() {
                                text.clone()
                            } else {
                                // SAFETY: The bridge lends this NUL-terminated string through callback return.
                                unsafe { CStr::from_ptr(raw.destination) }
                                    .to_string_lossy()
                                    .into_owned()
                            },
                            origin: text,
                            key,
                            os_denied: raw.value == 2,
                        },
                    ))
                } else {
                    Event::PermissionSaved {
                        origin: text,
                        key,
                        allowed: raw.value == 1,
                    }
                }
            }
            26 => Event::PermissionUse {
                key: text,
                visible: raw.value != 0,
            },
            27 => Event::WebFullscreen(raw.value != 0),
            34 => Event::PlayingAudio(raw.value != 0),
            38 => Event::Discarded {
                kept: raw.value != 0,
                blockers: raw.request_id as u32,
            },
            37 => Event::Translation(serde_json::from_str(&text).unwrap_or_default()),
            36 => Event::Screenshot(if raw.value != 0 {
                Ok(text.into())
            } else {
                Err(text)
            }),
            35 => Event::Crashed(match raw.value {
                0 => None,
                2 => Some(crate::ladybird::Crash {
                    url: text,
                    out_of_memory: true,
                }),
                _ => Some(crate::ladybird::Crash {
                    url: text,
                    out_of_memory: false,
                }),
            }),
            33 => Event::WheelResult {
                cancelled: raw.value == 1,
                scrolled_horizontally: raw.value == 2,
            },
            39 => Event::RemoteLayer {
                context_id: raw.request_id,
            },
            40 => Event::Snapshot {
                revision: raw.request_id,
                frame: copy_snapshot(raw),
                edge_color: (raw.value >> 24 == 1).then(|| {
                    let [_, r, g, b] = raw.value.to_be_bytes();
                    [r, g, b]
                }),
            },
            41 => Event::SourceTab {
                request: raw.request_id,
                activate: raw.value != 0,
            },
            42 => Event::ContextImage(copy_bitmap(raw, None)),
            47 => Event::ExtensionSize {
                width: u32::try_from(raw.value).unwrap_or_default(),
                height: u32::try_from(raw.request_id).unwrap_or_default(),
            },
            28 if raw.value == 2 => Event::ExtensionPopup {
                name: text,
                request: raw.request_id,
            },
            28 => Event::Popup {
                request: raw.request_id,
                activate: raw.value != 0,
            },
            48 => Event::Activate,
            29 => Event::PopupClosed,
            32 => match crate::ladybird::AccessibilityEvent::parse(raw.value, &text) {
                Some(event) => Event::Accessibility(event),
                None => return,
            },
            31 => Event::BrowsingDataCleared {
                request: raw.request_id,
                cleared: raw.value != 0,
            },
            43 => Event::Passkey(
                (raw.value != 0)
                    .then(|| crate::ladybird::PasskeyPrompt::parse(raw.request_id, &text))
                    .flatten(),
            ),
            30 => Event::ExternalUrl((raw.value != 0).then(|| crate::ladybird::ExternalUrl {
                request_id: raw.request_id,
                url: text,
                // SAFETY: The bridge lends these NUL-terminated strings through callback return.
                origin: unsafe { borrowed_text(raw.destination) },
                application: unsafe { borrowed_text(raw.selection) },
                unavailable: raw.value == 2,
            })),
            12 => {
                let status = match raw.download_status {
                    1 => DownloadStatus::Downloading,
                    2 => DownloadStatus::Paused,
                    3 => DownloadStatus::Completed,
                    4 => DownloadStatus::Cancelled,
                    5 => DownloadStatus::Failed,
                    _ => return,
                };
                // A session's transfers carry its identity. Only the engine's own stream can reach
                // the default profile's history, and only by the identity-less path below.
                let session = std::num::NonZeroU64::new(raw.request_id)
                    .map(elaris_core::context::NativeSessionId);
                if let Some(session) = session {
                    state.downloads.update(session, raw.download_id, status);
                }
                let filename = if raw.selection.is_null() {
                    "download".to_owned()
                } else {
                    // SAFETY: Download strings are borrowed until the event callback returns.
                    unsafe { CStr::from_ptr(raw.selection) }
                        .to_string_lossy()
                        .into_owned()
                };
                let destination = if raw.destination.is_null() {
                    None
                } else {
                    // SAFETY: Download strings are borrowed until the event callback returns.
                    let path = unsafe { CStr::from_ptr(raw.destination) }
                        .to_string_lossy()
                        .into_owned();
                    (!path.is_empty()).then(|| PathBuf::from(path))
                };
                let error = if raw.error.is_null() {
                    None
                } else {
                    // SAFETY: Download strings are borrowed until the event callback returns.
                    Some(
                        unsafe { CStr::from_ptr(raw.error) }
                            .to_string_lossy()
                            .into_owned(),
                    )
                };
                let update = DownloadUpdate {
                    filename,
                    source_url: text,
                    destination,
                    status,
                    bytes_downloaded: raw.bytes_downloaded,
                    total_bytes: (raw.has_total_bytes != 0).then_some(raw.total_bytes),
                    error,
                    private: raw.value & 1 != 0,
                    can_resume: raw.value & 2 != 0,
                    retrying: raw.value & 4 != 0,
                    announced: raw.value & 8 != 0,
                    native_id: raw.download_id,
                };
                match session {
                    Some(session) => Event::SessionCommand(session, update),
                    None => Event::Download(update),
                }
            }
            FIND_RESULT => Event::FindResult {
                request_id: raw.request_id,
                current_match_index: raw.current_match_index,
                total_match_count: (raw.has_total_match_count != 0)
                    .then_some(raw.total_match_count),
            },
            SELECTED_TEXT => Event::SelectedText {
                request_id: raw.request_id,
                text,
            },
            _ => return,
        };
        (state.callback)(raw.view_id, event);
    }));
    state.panicked |= result.is_err();
}

fn extension_event(raw: &RawEvent, text: String) -> Option<Event> {
    use crate::ladybird::{ExtensionButton, ExtensionPrompt, ExtensionPromptKind};
    if raw.kind == 45 {
        return Some(Event::Extension((raw.request_id != 0).then(|| {
            ExtensionButton {
                serial: raw.request_id,
                name: text,
                enabled: raw.value != 0,
                icon: copy_bitmap(raw, Some(256)),
            }
        })));
    }
    let kind = match raw.value {
        0 => return Some(Event::ExtensionPrompt(None)),
        3 => ExtensionPromptKind::Permission,
        4 => ExtensionPromptKind::Notice,
        _ => return None,
    };
    Some(Event::ExtensionPrompt(Some(ExtensionPrompt {
        token: raw.request_id,
        kind,
        message: text,
    })))
}

fn copy_favicon(raw: &RawEvent) -> Option<Favicon> {
    copy_bitmap(raw, Some(elaris_core::bookmarks::Favicon::MAX))
}

fn copy_snapshot(raw: &RawEvent) -> Option<Favicon> {
    copy_bitmap(raw, None)
}

fn copy_bitmap(raw: &RawEvent, max_side: Option<u32>) -> Option<Favicon> {
    let width = u32::try_from(raw.favicon_width).ok()?;
    let height = u32::try_from(raw.favicon_height).ok()?;
    let stride = usize::try_from(raw.favicon_stride).ok()?;
    if width == 0 || height == 0 || raw.favicon_rgba.is_null() {
        return None;
    }
    let row_bytes = usize::try_from(width).ok()?.checked_mul(4)?;
    if stride < row_bytes {
        return None;
    }
    let height_usize = usize::try_from(height).ok()?;
    let source_len = stride.checked_mul(height_usize)?;
    if source_len > isize::MAX as usize {
        return None;
    }
    let scale = max_side
        .map_or(1.0, |max_side| width.max(height) as f32 / max_side as f32)
        .max(1.0);
    let (sample_width, sample_height) = (
        ((width as f32 / scale).round() as u32).max(1),
        ((height as f32 / scale).round() as u32).max(1),
    );
    let sample_width = usize::try_from(sample_width).ok()?;
    let sample_height = usize::try_from(sample_height).ok()?;
    let sample_row_bytes = sample_width.checked_mul(4)?;
    let sample_len = sample_row_bytes.checked_mul(sample_height)?;

    // SAFETY: The C bridge keeps bitmap bytes alive through this callback and supplies `source_len` bytes.
    let rows = unsafe { std::slice::from_raw_parts(raw.favicon_rgba, source_len) };
    let mut rgba = Vec::with_capacity(sample_len);
    if sample_width == width as usize && sample_height == height_usize {
        for row in rows.chunks_exact(stride).take(height_usize) {
            rgba.extend_from_slice(&row[..row_bytes]);
        }
    } else {
        for y in 0..sample_height {
            let source_y = ((y as f32 * scale) as usize).min(height_usize - 1);
            let row = source_y * stride;
            for x in 0..sample_width {
                let source_x = ((x as f32 * scale) as usize).min(width as usize - 1);
                let start = row + source_x * 4;
                rgba.extend_from_slice(&rows[start..start + 4]);
            }
        }
    }
    Some(Favicon {
        width: u32::try_from(sample_width).ok()?,
        height: u32::try_from(sample_height).ok()?,
        rgba,
    })
}

/// Copies a string the bridge lends for the duration of a callback.
///
/// # Safety
/// `text` must be null or a NUL-terminated string valid for this call.
unsafe fn borrowed_text(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: The caller guarantees a live NUL-terminated string.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::{CallbackState, RawEvent, copy_favicon, copy_snapshot, dispatch};
    use std::ffi::c_void;

    #[test]
    fn native_session_leases_scope_equal_download_ids() {
        use super::{DownloadStatus, SessionDownloads};
        use elaris_core::context::{Contexts, NativeSessionId};
        use std::rc::Rc;
        let mut contexts = Contexts::default();
        let mut downloads = SessionDownloads::default();
        let [a, b] = [2u64, 3].map(|key| {
            let id = contexts
                .open_persistent(
                    elaris_core::context::BrowsingContextId::Persistent(
                        elaris_core::context::ProfileId::DEFAULT,
                        elaris_core::context::ContainerId::from_raw(key).unwrap(),
                    ),
                    || Ok(NativeSessionId(key.try_into().unwrap())),
                )
                .unwrap();
            downloads
                .owners
                .insert(id, Rc::downgrade(&contexts.persistent_lease(id).unwrap()));
            downloads.update(id, 1, DownloadStatus::Downloading);
            id
        });
        downloads.update(b, 1, DownloadStatus::Completed);
        contexts.close_persistent(b, || Ok(())).unwrap();
        downloads.update(b, 1, DownloadStatus::Downloading);
        assert_eq!(downloads.active.len(), 1);
        assert!(contexts.close_persistent(a, || unreachable!()).is_err());
        downloads.update(a, 1, DownloadStatus::Cancelled);
        contexts.close_persistent(a, || Ok(())).unwrap();
    }

    fn bitmap_event(pixels: &[u8], width: i32, height: i32, stride: i32) -> RawEvent {
        RawEvent {
            kind: 6,
            view_id: 1,
            text: std::ptr::null(),
            value: 0,
            favicon_rgba: pixels.as_ptr(),
            favicon_width: width,
            favicon_height: height,
            favicon_stride: stride,
            request_id: 0,
            selection: std::ptr::null(),
            caret: [0; 4],
            download_id: 0,
            bytes_downloaded: 0,
            total_bytes: 0,
            has_total_bytes: 0,
            download_status: 0,
            destination: std::ptr::null(),
            error: std::ptr::null(),
            current_match_index: 0,
            total_match_count: 0,
            has_total_match_count: 0,
            width: 0,
            height: 0,
            extension_menus: std::ptr::null(),
        }
    }

    #[test]
    fn snapshot_reply_keeps_the_requested_revision() {
        let received = std::rc::Rc::new(std::cell::Cell::new(None));
        let reply = received.clone();
        let mut state = CallbackState {
            callback: Box::new(move |_, event| {
                if let crate::ladybird::Event::Snapshot {
                    revision,
                    edge_color,
                    ..
                } = event
                {
                    reply.set(Some((revision, edge_color)));
                }
            }),
            downloads: Default::default(),
            panicked: false,
        };
        let mut event = bitmap_event(&[], 0, 0, 0);
        event.kind = 40;
        event.request_id = 19;
        event.value = 0x0112_3456;
        // SAFETY: both callback state and raw event live through the synchronous dispatch.
        unsafe { dispatch(std::ptr::from_mut(&mut state).cast(), &event) };
        assert_eq!(received.get(), Some((19, Some([0x12, 0x34, 0x56]))));
    }

    #[test]
    fn favicons_are_bounded_but_snapshots_keep_their_size() {
        let (width, height, stride) = (64, 48, 64 * 4 + 8);
        let mut pixels = vec![0; stride * height];
        for y in 0..height {
            for x in 0..width {
                let start = y * stride + x * 4;
                pixels[start..start + 4].copy_from_slice(&[x as u8, y as u8, 0, 255]);
            }
        }
        let event = bitmap_event(&pixels, width as i32, height as i32, stride as i32);

        let icon = copy_favicon(&event).expect("valid favicon pixels");
        assert_eq!((icon.width, icon.height), (32, 24));
        assert_eq!(icon.rgba.len(), 32 * 24 * 4);
        assert_eq!(&icon.rgba[..8], &[0, 0, 0, 255, 2, 0, 0, 255]);

        let snapshot = copy_snapshot(&event).expect("valid snapshot pixels");
        assert_eq!((snapshot.width, snapshot.height), (64, 48));
        assert_eq!(snapshot.rgba.len(), 64 * 48 * 4);
    }

    #[test]
    fn callback_panics_are_contained_at_the_ffi_boundary() {
        let mut state = CallbackState {
            callback: Box::new(|_, _| panic!("callback regression test")),
            downloads: Default::default(),
            panicked: false,
        };
        let event = RawEvent {
            kind: 4,
            view_id: 1,
            text: std::ptr::null(),
            value: 0,
            favicon_rgba: std::ptr::null(),
            favicon_width: 0,
            favicon_height: 0,
            favicon_stride: 0,
            request_id: 0,
            selection: std::ptr::null(),
            caret: [0; 4],
            download_id: 0,
            bytes_downloaded: 0,
            total_bytes: 0,
            has_total_bytes: 0,
            download_status: 0,
            destination: std::ptr::null(),
            error: std::ptr::null(),
            current_match_index: 0,
            total_match_count: 0,
            has_total_match_count: 0,
            width: 0,
            height: 0,
            extension_menus: std::ptr::null(),
        };
        // SAFETY: Both pointers reference stack values that remain alive through the callback.
        unsafe {
            dispatch((&mut state as *mut CallbackState).cast::<c_void>(), &event);
        }
        assert!(state.panicked);
    }
}
