// SPDX-License-Identifier: GPL-3.0-only

//! The shared omnibox: a centred panel for the sidebar layout and an in-place address bar for the
//! toolbar, both drawing the same editor and suggestions.

mod address_bar;
mod editor;
mod panel;
mod results;

pub(in crate::ui) use address_bar::address_bar;
pub(crate) use panel::view;
pub(in crate::ui) use panel::{
    centered_native_glass_scrim, centered_scrim, host_modal, scrim, surface, surface_with_glass,
};
