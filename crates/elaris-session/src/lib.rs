// SPDX-License-Identifier: GPL-3.0-only

//! Browser session state independent of storage, rendering, platform windows and page engines.
//! Live identities are process-local. Persisted relationships use positions within one snapshot.

pub mod find;
pub mod folder_style;
pub mod internal;
pub mod spaces;
pub mod split;
pub mod tabs;

mod session;
mod windows;

pub use session::{
    PinnedPage, Restore, Session, SessionFavicon, SessionFolder, SessionIdentity, SessionSpace,
    SessionSplit, SessionTab, decode, encode,
};
pub use windows::WindowSessions;
