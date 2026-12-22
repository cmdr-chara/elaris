// SPDX-License-Identifier: GPL-3.0-only

//! Typed settings and comment-preserving TOML configuration persistence.

mod load;
mod write;

#[cfg(test)]
mod tests;

pub use load::{ConfigLoad, load_or_create, parse};
pub(crate) use write::write_atomic;
pub use write::{reset_settings, write_autoplay, write_change, write_permission};

const DEFAULT_CONFIG: &str = "# Elaris Browser configuration\n\n[general]\nconfirm_quit = true\nconfirm_folder_delete = true\n\n[appearance]\nshow_space_name = true\naccent = \"blue\"\nglass = true\nglass_style = \"frosted\"\ntint_opacity = 20\ngrain_enabled = false\ngrain = 40\naddress_bar = \"sidebar\"\ncollapsed_toolbar = true\nfont = \"Inter\"\nsidebar_side = \"left\"\nnew_tab_position = \"bottom\"\npage_style = \"card\"\n\n[pinned_tabs]\nclose = \"reset-hibernate-switch\"\nrestore_pinned_page = false\nother_sites_in_new_tab = true\n\n[linux]\nrune_compositor = false\n\n[macos]\nshow_dock_tag = true\n\n\n[split_view]\nmax_panes = 2\nall_titles = true\n\n[search]\nengine = \"google\"\n\n# Add your own search engines, then name one above:\n# [search.engines.kagi]\n# name = \"Kagi\"\n# url = \"https://kagi.com/search?q=%s\"\n# keyword = \"k\"\n\n[downloads]\ndirectory = \"default\"\nhide_idle_button = false\n\n[updates]\nautomatic_checks = true\nautomatic_downloads = true\n\n[startup]\nmode = \"restore\"\n\n[profiles]\nswitch = \"same-window\"\nclose_previous_window = false\n\n[pages]\nzoom = 100\nautoplay = \"allow\"\n\n[performance]\nreduce_motion = false\nmemory_saver = \"balanced\"\n";

const AUTOPLAY_KEY: &str = "autoplay";

// Version 1 is the existing unversioned format. Add a transition only for a format change.
const CONFIG_MIGRATIONS: &[elaris_migrator::ConfigStep] = &[];

fn editable_document(contents: &str) -> Result<toml_edit::DocumentMut, String> {
    elaris_migrator::config_document(contents, CONFIG_MIGRATIONS)
}
