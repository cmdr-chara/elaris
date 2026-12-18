// SPDX-License-Identifier: GPL-3.0-only

//! Operating-system integration. Shared browser code uses the facades declared here; the `macos` and `linux` modules
//! hold each platform's implementation and are compiled only on their own target.

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(all(windows, not(feature = "ladybird-bridge")))]
pub(crate) mod windows;
#[cfg(windows)]
pub(crate) mod windows_files;

pub(crate) mod default_browser;
pub(crate) mod desktop_drag;
pub(crate) mod haptics;
pub(crate) mod trackpad;

/// Tells the compositor-facing layer which colour the page shows, so frames that arrive before a page
/// draws match it. Only Wayland needs this; elsewhere it does nothing.
pub(crate) fn note_page_backdrop(page: elaris_ui::Color) {
    #[cfg(target_os = "linux")]
    crate::engine::wayland::note_page(page);
    #[cfg(not(target_os = "linux"))]
    let _ = page;
}
