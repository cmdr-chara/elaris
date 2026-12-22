// SPDX-License-Identifier: GPL-3.0-only

//! Keyboard, IME and clipboard input for the page, and the native edit menu actions.

use super::panes::page_focus_key;
use crate::app::AppState;
use crate::engine::ViewCommand;
use crate::tab::TabId;
use elaris::engine_api::{Edit, MouseKind, PastedContent};
use elaris_ui::{Ime, Key, KeyEvent, Phase, Tx};

pub(in crate::ui) fn mouse_kind(phase: Phase, cancelled: bool) -> MouseKind {
    match phase {
        Phase::Down => MouseKind::Down,
        Phase::Move => MouseKind::Move,
        Phase::Up if cancelled => MouseKind::Cancel,
        Phase::Up => MouseKind::Up,
    }
}

/// Pastes the clipboard into the page. Plain text pastes alone when `plain_text_only` is set.
pub(crate) fn paste(id: TabId, plain_text_only: bool, tx: &mut Tx) {
    tx.read_clipboard(move |s: &mut AppState, content, tx| {
        let has_content = !content.text().is_empty()
            || (!plain_text_only && (content.html().is_some() || content.image().is_some()));
        if !s.omnibox.open
            && tx.focused() == Some(page_focus_key(&s.browser))
            && s.browser.input_page() == Some(id)
            && has_content
        {
            let pasted = PastedContent {
                text: content.text().to_owned(),
                html: content
                    .html()
                    .filter(|_| !plain_text_only)
                    .map(str::to_owned),
                png: content
                    .image()
                    .filter(|_| !plain_text_only)
                    .map(|image| image.png().to_vec()),
                plain_text_only,
            };
            s.browser.send(id, ViewCommand::Edit(Edit::Paste(pasted)));
        }
    });
}

#[cfg(target_os = "macos")]
pub(crate) enum PageEdit {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Applies a native edit menu action to the focused Ladybird page, if it owns focus.
#[cfg(target_os = "macos")]
pub(crate) fn menu_edit(state: &mut AppState, edit: PageEdit, tx: &mut Tx) -> bool {
    let Some(id) = state.browser.input_page().filter(|id| {
        tx.focused() == Some(page_focus_key(&state.browser))
            && !state.omnibox.open
            && state
                .browser
                .page(*id)
                .is_some_and(|page| !page.is_internal())
    }) else {
        return false;
    };
    match edit {
        PageEdit::Cut => state.browser.send(id, ViewCommand::Edit(Edit::Cut)),
        PageEdit::Copy => state.browser.send(id, ViewCommand::Edit(Edit::Copy)),
        PageEdit::Paste => paste(id, false, tx),
        PageEdit::SelectAll => state.browser.send(id, ViewCommand::Edit(Edit::SelectAll)),
    }
    true
}

pub(in crate::ui) fn page_key(state: &mut AppState, key: &KeyEvent, tx: &mut Tx) -> bool {
    // One Escape ends a pointer lock and a web fullscreen together, as a browser does.
    let released_lock = key.key == Key::Escape && state.browser.release_pointer_lock();
    if key.key == Key::Escape && state.browser.exit_web_fullscreen() {
        return true;
    }
    if released_lock {
        return true;
    }
    if key.key == Key::Escape && crate::ui::peek::dismiss(state, tx) {
        return true;
    }
    // Pointer-opened menus can leave focus on the page, which would keep Escape.
    if key.key == Key::Escape
        && (state.tab_drag.is_dragging()
            || state.has_split_picker()
            || state.pane_menu.is_some()
            || (cfg!(all(windows, not(feature = "ladybird-bridge"))) && state.spaces_ui.menu_open))
    {
        return crate::shortcuts::on_key(state, key, tx);
    }
    if crate::ui::tab_switcher::cycle_key(state, key, tx) {
        return true;
    }
    let Some(id) = state.browser.input_page().filter(|id| {
        state
            .browser
            .page(*id)
            .is_some_and(|page| !page.is_internal())
    }) else {
        return false;
    };
    if state.omnibox.open || state.page_menu.open() {
        return false;
    }
    // A keyboard jump to the start puts the first line back below a floating toolbar.
    if matches!(key.key, Key::Home | Key::PageUp | Key::Up) {
        super::toolbar::jumped_to_top(state, id, tx);
    }
    // Shift Command V pastes plain text. The engine would paste the clipboard it last saw instead.
    if key.mods.cmd
        && key.mods.shift
        && !key.mods.alt
        && matches!(key.key, Key::Command(c) if c.eq_ignore_ascii_case(&'v'))
    {
        paste(id, true, tx);
        return true;
    }
    if key.mods.cmd
        && !key.mods.shift
        && !key.mods.alt
        && let Key::Command(c) = key.key
    {
        let edit = match c {
            'a' => Some(Edit::SelectAll),
            'x' => Some(Edit::Cut),
            'c' => Some(Edit::Copy),
            'v' => {
                paste(id, false, tx);
                return true;
            }
            // The engine undoes (and redoes, with Control-Y off macOS) from the key itself. A
            // browser shortcut on Y comes first.
            'z' | 'y' if crate::shortcuts::shortcut(key).is_none() => None,
            _ => return false,
        };
        if let Some(edit) = edit {
            state.browser.send(id, ViewCommand::Edit(edit));
            return true;
        }
    }
    if let Key::Text(s) = &key.key
        && s.chars().count() > 1
    {
        state
            .browser
            .send(id, ViewCommand::Edit(Edit::Commit(s.clone())));
        return true;
    }
    state
        .browser
        .key(key, true, tx.key_repeat(), tx.physical_key())
}

/// Redoes in the page's focused text field, as ⇧⌘Z does: the engine has no ⌘Y of its own.
/// Reports whether a field in the page had the keyboard.
#[cfg(target_os = "macos")]
pub(crate) fn redo(state: &mut AppState, tx: &mut Tx) -> bool {
    let editing = state
        .browser
        .input_page()
        .and_then(|id| state.browser.page(id))
        .is_some_and(|tab| !tab.is_internal() && tab.ime_caret.is_some());
    if !editing || tx.focused() != Some(page_focus_key(&state.browser)) || state.page_menu.open() {
        return false;
    }
    let mods = elaris_ui::Mods {
        cmd: true,
        shift: true,
        ..elaris_ui::Mods::default()
    };
    let chord = KeyEvent {
        key: Key::Command('z'),
        mods,
    };
    for pressed in [true, false] {
        state.browser.key(&chord, pressed, false, None);
    }
    true
}

pub(crate) fn ime(state: &mut AppState, event: &Ime, tx: &mut Tx) -> bool {
    if tx.focused() != Some(page_focus_key(&state.browser))
        || state.omnibox.open
        || state.page_menu.open()
    {
        return false;
    }
    let Some(tab) = state
        .browser
        .input_page()
        .and_then(|id| state.browser.page(id))
        .filter(|tab| tab.ime_caret.is_some())
    else {
        return false;
    };
    let edit = match event {
        Ime::Preedit(text, ..) => Edit::Mark(text.clone()),
        Ime::Commit(text) => Edit::Commit(text.clone()),
        Ime::Disabled => Edit::Mark(String::new()),
        _ => return false,
    };
    state.browser.send(tab.id(), ViewCommand::Edit(edit));
    true
}
