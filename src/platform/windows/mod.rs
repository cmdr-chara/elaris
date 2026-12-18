// SPDX-License-Identifier: GPL-3.0-only

//! Windows integration for file replacement, console interrupts and native web content.

pub(crate) mod files;
pub(crate) mod termination;
#[cfg(not(feature = "ladybird-bridge"))]
mod webview;
#[cfg(not(feature = "ladybird-bridge"))]
pub(crate) use webview::{close_window, connect, focus_chrome, poll};
