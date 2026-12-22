// SPDX-License-Identifier: GPL-3.0-only

//! Rounded webpage panes and their pointer, wheel, and keyboard input.

mod arrange;
mod crash;
mod divider;
mod input;
mod layout;
pub(crate) mod menu;
mod overlay;
mod page;
mod panes;
mod picker;
mod toolbar;

pub(crate) use arrange::{PaneDrag, PaneHandle, poll_handle};
pub(crate) use input::ime;
pub(crate) use input::paste;
#[cfg(target_os = "macos")]
pub(crate) use input::{PageEdit, menu_edit, redo};
pub(super) use input::{mouse_kind, page_key};
pub(crate) use layout::view;
pub(crate) use overlay::{page_origin, pane_right_gap};
pub(super) use page::{page_hover, page_surface};
pub(crate) use panes::{DropPreview, drop_preview, focus_key, over_page, page_focus_key};
pub(crate) use picker::PICKER;
pub(super) use toolbar::{
    field_width, floating as floating_toolbar, hovered as toolbar_hovered, opaque_over,
    shrunk as toolbar_shrunk,
};

/// A native child window cannot be painted behind a floating toolbar or sidebar.
#[cfg(all(windows, not(feature = "ladybird-bridge")))]
pub(crate) fn native_page_rect(state: &crate::app::AppState) -> Option<[f32; 4]> {
    if super::sidebar::floating(state) {
        return None;
    }
    let [x, y, width, height] = state.split_rect;
    let top = if toolbar::overlays_pane(state) {
        super::theme::COMPACT_TOOLBAR_HEIGHT
    } else {
        0.0
    };
    Some([x, y + top, width, height - top])
}
