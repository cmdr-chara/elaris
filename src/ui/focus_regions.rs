// SPDX-License-Identifier: GPL-3.0-only

//! F6 and Shift+F6 move keyboard focus between the window's regions: the toolbar, the tabs and
//! the page, in the order Tab walks them. Tab only walks the page once the page has focus, so without this a keyboard user
//! cannot leave a web page for the browser's own controls except through the address bar.
//!
//! The cycle never reaches a region that is not shown, and it leaves modal surfaces (the omnibox)
//! to their own keys. It is a fixed key, as in other browsers, not a rebindable shortcut.

use elaris_ui::{Key, KeyEvent, Tx};

use crate::app::AppState;

/// The toolbar control focus lands on: always present, and always enabled.
const TOOLBAR_ENTRY: &str = "reload";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Region {
    Tabs,
    Toolbar,
    Page,
}

/// The window's key-capture hook: runs F6 and Shift+F6, and leaves every other key alone.
pub(crate) fn capture(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    cycle(state, event, tx)
}

/// Runs F6 or Shift+F6. Reports whether `event` was one and the cycle took it.
fn cycle(state: &AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Function(6) || event.mods.cmd || event.mods.alt || event.mods.ctrl {
        return false;
    }
    if state.omnibox.open {
        return false;
    }
    let regions = regions(state);
    let here = tx.focused().map(|key| classify(state, key));
    let target = next(&regions, here, event.mods.shift);
    if let Some((region, key)) = target {
        // The ring shows for the chrome, where the keyboard has just arrived; a page draws its own.
        tx.focus(key.clone(), *region != Region::Page);
    }
    true
}

/// The regions on screen, in the order F6 visits them, each with the key focus lands on.
fn regions(state: &AppState) -> Vec<(Region, String)> {
    let mut regions = Vec::new();
    if !state.toolbar_hidden() {
        regions.push((Region::Toolbar, TOOLBAR_ENTRY.to_owned()));
    }
    if let Some(tab) = state.browser.active_tab()
        && !state.sidebar.collapsed
    {
        regions.push((Region::Tabs, format!("tab-{}", tab.id().raw())));
    }
    regions.push((
        Region::Page,
        super::viewport::page_focus_key(&state.browser).to_owned(),
    ));
    regions
}

/// The region `key` belongs to. Anything that is not the page or a tab control (the toolbar's
/// buttons, the find bar) is taken for the toolbar, so the next press reaches the page.
fn classify(state: &AppState, key: &str) -> Region {
    if key == super::viewport::page_focus_key(&state.browser) {
        Region::Page
    } else if key.starts_with("tab-")
        || key.starts_with("favourite-")
        || key == "omnibox-launcher"
        || key == "new-tab"
    {
        Region::Tabs
    } else {
        Region::Toolbar
    }
}

/// The region after `here` going forward, or before it going backward, wrapping. With focus
/// nowhere, forward starts at the first region and backward at the last.
fn next(
    regions: &[(Region, String)],
    here: Option<Region>,
    backward: bool,
) -> Option<&(Region, String)> {
    let len = regions.len();
    let position = here.and_then(|here| regions.iter().position(|(region, _)| *region == here));
    let index = match (position, backward) {
        (Some(at), false) => (at + 1) % len,
        (Some(at), true) => (at + len - 1) % len,
        (None, false) => 0,
        (None, true) => len.checked_sub(1)?,
    };
    regions.get(index)
}

/// The focus keys of the regions F6 would visit, for tests of what is skipped.
#[cfg(test)]
pub(crate) fn regions_for_test(state: &AppState) -> Vec<String> {
    regions(state).into_iter().map(|(_, key)| key).collect()
}
