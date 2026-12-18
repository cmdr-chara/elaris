// SPDX-License-Identifier: GPL-3.0-only

//! macOS integration: AppKit windows, the native menu bar, the drag overlay, and the Dock tag.

#[cfg(elaris_ui = "macos")]
pub(crate) mod customize;
pub(crate) mod default_browser;
pub(crate) mod desktop_drag;
pub(crate) mod dock_tag;
pub(crate) mod drag_overlay;
#[cfg(elaris_ui = "macos")]
pub(crate) mod folder_style;
pub(crate) mod haptics;
pub(crate) mod menu;
#[cfg(elaris_ui = "macos")]
pub(crate) mod site_controls;
pub(crate) mod titlebar;
pub(crate) mod trackpad;
pub(crate) mod window;
pub(crate) mod window_capture;
