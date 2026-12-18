// SPDX-License-Identifier: GPL-3.0-only

//! The search panel beside a folder header. Resting the pointer on a collapsed folder opens it
//! after the tab preview's delay, without taking focus; clicking its field focuses it. It lists the folder's tabs, the most recently used first, and picking
//! one shows it while the folder stays closed. Listing a tab never wakes it.

use elaris_ui::tok::{space, type_};
use elaris_ui::{
    Cx, El, Key, KeyEvent, ScrollSpec, SelectionStyle, TextEdit, Transition, Tx, col, icon, row,
    text, text_input,
};

use super::hover::{self, OPEN_DELAY, SWITCH_DELAY};
use super::tabs::{dim_if_asleep, folder_key};
use crate::app::AppState;
use crate::tab::{FolderId, Tab, TabId};
use crate::ui::components::rule::hairline;
use crate::ui::tab_switcher::{ROW, tab_entry, tab_panel};
use crate::ui::{icons, theme, theme::Theme};

/// Long enough to cross from the header into the panel.
const LEAVE_DELAY: f64 = 0.25;
const WIDTH: f32 = 320.0;
const VISIBLE_ROWS: usize = 7;
const GAP: f32 = space::S2;
const EDGE: f32 = space::S3;
pub(crate) const INPUT: &str = "folder-panel-input";
const PANEL: &str = "folder-panel";
const LIST: &str = "folder-panel-list";

#[derive(Default)]
pub(crate) struct FolderPanel {
    /// The header under the pointer, waiting out the open delay.
    candidate: Option<FolderId>,
    shown: Option<FolderId>,
    /// When the candidate opens or the panel closes, on the window clock.
    due: Option<f64>,
    over_header: bool,
    over_panel: bool,
    /// Its field has focus: it stays until Escape, a pick, or a press outside.
    engaged: bool,
    /// Where focus goes back to when Escape closes it; the page when unset.
    previous_focus: Option<String>,
    query: TextEdit,
    selected: Option<TabId>,
}

impl FolderPanel {
    fn open(&mut self, folder: FolderId, previous_focus: Option<String>) {
        *self = Self {
            shown: Some(folder),
            over_header: true,
            previous_focus,
            ..Self::default()
        };
    }

    /// Drops the panel as the tabs redraw elsewhere. One whose field has focus stays until the
    /// panel poll or its moved header closes it, which gives focus back.
    pub(crate) fn reset(&mut self) {
        if !self.engaged {
            *self = Self::default();
        }
    }

    fn schedule_close(&mut self, now: f64) {
        if self.shown.is_some() && !self.engaged && !self.over_header && !self.over_panel {
            self.due = Some(now + LEAVE_DELAY);
        }
    }
}

/// The folder whose panel shows.
pub(crate) fn shown(state: &AppState) -> Option<FolderId> {
    state.sidebar.folder_panel.shown
}

/// A panel opens beside the docked sidebar, or under a folder's chip in the tab strip.
fn allowed(state: &AppState) -> bool {
    hover::allowed(state)
        && state.renaming_folder.is_none()
        && state.renaming_tab.is_none()
        && state.browser.peek.is_none()
}

/// A folder with tabs in it, which the pointer opens only while it is collapsed.
fn valid(state: &AppState, folder: FolderId, engaged: bool) -> bool {
    state
        .browser
        .folder(folder)
        .is_some_and(|found| engaged || found.collapsed)
        && state.browser.folder_tabs(folder).next().is_some()
}

/// The folder's tabs at any depth, the most recently used first, that match the query by title
/// or address.
fn matches(state: &AppState, folder: FolderId) -> Vec<TabId> {
    let query = state.sidebar.folder_panel.query.text.trim().to_lowercase();
    let inside: std::collections::HashMap<TabId, &Tab> = state
        .browser
        .folder_tabs(folder)
        .map(|tab| (tab.id(), tab))
        .collect();
    state
        .browser
        .recent_tabs()
        .into_iter()
        .filter(|id| {
            inside.get(id).is_some_and(|tab| {
                query.is_empty()
                    || tab.title.to_lowercase().contains(&query)
                    || tab.url.to_lowercase().contains(&query)
            })
        })
        .collect()
}

fn entry_key(id: TabId) -> String {
    format!("folder-panel-tab-{}", id.raw())
}

/// Follows the pointer over `folder`'s header, for its panel and the tint over its tabs.
pub(in crate::ui) fn attach(header: El, folder: FolderId) -> El {
    header.on_hover_change(move |state: &mut AppState, inside, tx| {
        let now = tx.clock();
        let tinted =
            crate::ui::components::hover_highlight::update(state, &folder_key(folder), inside, tx);
        let collapsed = state
            .browser
            .folder(folder)
            .is_some_and(|found| found.collapsed);
        let open = allowed(state) && collapsed && valid(state, folder, false);
        let panel = &mut state.sidebar.folder_panel;
        if inside {
            if panel.shown == Some(folder) {
                panel.over_header = true;
                if !panel.engaged {
                    panel.due = None;
                }
            } else if open && !panel.engaged {
                panel.candidate = Some(folder);
                panel.due = Some(
                    now + if panel.shown.is_some() {
                        SWITCH_DELAY
                    } else {
                        OPEN_DELAY
                    },
                );
            }
        } else {
            if panel.candidate == Some(folder) {
                panel.candidate = None;
                panel.due = None;
            }
            if panel.shown == Some(folder) {
                panel.over_header = false;
            }
            panel.schedule_close(now);
        }
        wake(state, tx);
        if !tinted {
            tx.live_only();
        }
    })
}

fn wake(state: &AppState, tx: &mut Tx) {
    if let Some(due) = state.sidebar.folder_panel.due {
        tx.wake_at(due);
    }
}

/// Closes the panel, giving focus back when its field had it and `restore` asks.
fn close(state: &mut AppState, tx: &mut Tx, restore: bool) -> bool {
    let panel = std::mem::take(&mut state.sidebar.folder_panel);
    if panel.shown.is_none() {
        return panel.candidate.is_some();
    }
    if restore && panel.engaged {
        let page = crate::ui::viewport::focus_key(&state.browser);
        tx.focus(panel.previous_focus.as_deref().unwrap_or(page), false);
    }
    tx.animated();
    true
}

/// A folder header moved or resized, so a panel anchored to it closes.
pub(in crate::ui) fn header_moved(state: &mut AppState, folder: FolderId, tx: &mut Tx) {
    if state.sidebar.folder_panel.shown == Some(folder) {
        close(state, tx, true);
    }
}

fn select_first(state: &mut AppState) {
    let first = shown(state).and_then(|folder| matches(state, folder).first().copied());
    state.sidebar.folder_panel.selected = first;
}

fn pick(state: &mut AppState, tab: TabId, tx: &mut Tx) {
    close(state, tx, false);
    state.omnibox.close();
    state.activate(tab);
    tx.focus(crate::ui::viewport::focus_key(&state.browser), false);
    tx.animated();
}

/// Opens a waiting candidate, closes a panel the pointer left, and drops a panel whose folder
/// changed or that another surface replaced.
pub(crate) fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let panel = &state.sidebar.folder_panel;
    if let Some(folder) = panel.shown
        && (!allowed(state) || !valid(state, folder, panel.engaged))
    {
        // Find, the tab switcher and the omnibox focus their own surface as they open; giving
        // focus back would take it away.
        let restore = !state.find_open && state.tab_switcher.is_none() && !state.omnibox.open;
        return close(state, tx, restore);
    }
    if let Some(folder) = panel.candidate
        && (!allowed(state) || !valid(state, folder, false))
    {
        let panel = &mut state.sidebar.folder_panel;
        panel.candidate = None;
        if panel.shown.is_none() {
            panel.due = None;
        }
    }
    let mut changed = false;
    if let Some(folder) = state.sidebar.folder_panel.shown {
        let found = matches(state, folder);
        let panel = &mut state.sidebar.folder_panel;
        if panel.selected.is_none_or(|id| !found.contains(&id)) {
            let first = found.first().copied();
            changed |= panel.selected != first;
            panel.selected = first;
        }
    }
    let panel = &mut state.sidebar.folder_panel;
    if panel.due.is_none_or(|due| now < due) {
        return changed;
    }
    panel.due = None;
    if let Some(folder) = panel.candidate.take()
        && panel.shown != Some(folder)
    {
        let panel = &mut state.sidebar.folder_panel;
        panel.open(folder, tx.focused().map(str::to_owned));
        select_first(state);
        hover::dismiss(state);
        tx.animated();
        return true;
    }
    if panel.shown.is_some() && !panel.engaged && !panel.over_header && !panel.over_panel {
        return close(state, tx, false);
    }
    changed
}

fn input_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(folder) = shown(state) else {
        return false;
    };
    match event.key {
        Key::Escape => {
            close(state, tx, true);
        }
        Key::Enter => {
            if let Some(tab) = state.sidebar.folder_panel.selected {
                pick(state, tab, tx);
            }
        }
        Key::Up | Key::Down => {
            let found = matches(state, folder);
            let panel = &mut state.sidebar.folder_panel;
            if found.is_empty() {
                return true;
            }
            let index = panel
                .selected
                .and_then(|id| found.iter().position(|&tab| tab == id));
            let up = matches!(event.key, Key::Up);
            let index = match (up, index) {
                (true, Some(index)) => index.saturating_sub(1),
                (true, None) => found.len() - 1,
                (false, Some(index)) => (index + 1).min(found.len() - 1),
                (false, None) => 0,
            };
            panel.selected = Some(found[index]);
            tx.scroll_into_view_in(LIST, entry_key(found[index]));
        }
        _ => return false,
    }
    true
}

fn placement(
    window: [f32; 2],
    sidebar: [f32; 4],
    anchor: [f32; 4],
    on_right: bool,
    height: f32,
) -> [f32; 3] {
    // The panel sits on the page side and narrows rather than covering the sidebar.
    let free = if on_right {
        sidebar[0] - GAP - EDGE
    } else {
        window[0] - EDGE - (sidebar[0] + sidebar[2] + GAP)
    };
    let width = WIDTH.min(free.max(0.0));
    let x = if on_right {
        sidebar[0] - GAP - width
    } else {
        sidebar[0] + sidebar[2] + GAP
    };
    let y = anchor[1].clamp(EDGE, (window[1] - EDGE - height).max(EDGE));
    [x, y, width]
}

pub(in crate::ui) fn view(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    reduced: bool,
) -> Option<El> {
    let panel = &state.sidebar.folder_panel;
    let folder = state.browser.folder(panel.shown?)?;
    if !allowed(state) || !valid(state, folder.id, panel.engaged) {
        return None;
    }
    let anchor = cx.window_layout(&folder_key(folder.id))?;
    let list = cx.window_layout("sidebar")?;
    let window = cx.layout_size("window")?;
    // A header scrolled out of the tab list has nothing to point at.
    let middle = anchor[1] + anchor[3] / 2.0;
    if middle < list[1] || middle > list[1] + list[3] {
        return None;
    }
    let found = matches(state, folder.id);
    // The field, the rule, the panel's padding and the gaps between them.
    let chrome = theme::ROW_HEIGHT + 1.0 + 4.0 * space::S2;
    let rows = found.len().clamp(1, VISIBLE_ROWS) as f32 * ROW;
    let list_height = rows.min((window[1] - 2.0 * EDGE - chrome).max(ROW));
    let [x, y, width] = placement(
        window,
        list,
        anchor,
        state.sidebar_on_right(),
        list_height + chrome,
    );

    let label = format!("Search {}", folder.name);
    let mut field = text_input(&panel.query, type_::BODY);
    if let Some(selected) = panel.selected {
        field = field.active_descendant(entry_key(selected));
    }
    let field = field
        .key(INPUT)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .selection_style(SelectionStyle::new(theme.selection).ink(theme.text))
        .placeholder(label.as_str(), theme.text_muted)
        .label(label.as_str())
        .no_focus_ring()
        .on_edit(|state: &mut AppState| &mut state.sidebar.folder_panel.query)
        .on_input_change(|state: &mut AppState, tx| {
            select_first(state);
            if let Some(first) = state.sidebar.folder_panel.selected {
                tx.scroll_into_view_in(LIST, entry_key(first));
            }
        })
        .on_input_key(input_key)
        .on_focus_change(|state: &mut AppState, focused, _| {
            let panel = &mut state.sidebar.folder_panel;
            if focused && panel.shown.is_some() {
                panel.engaged = true;
                panel.candidate = None;
                panel.due = None;
            }
        });
    let search = row()
        .key("folder-panel-search")
        .w_full()
        .h(theme::ROW_HEIGHT)
        .px(space::S3)
        .gap(space::S2)
        .center_y()
        .child(
            icon(&icons::SEARCH, theme::ICON)
                .color(theme.text_muted)
                .a11y_hidden(),
        )
        .child(field);

    let tabs: std::collections::HashMap<_, _> = state
        .browser
        .tabs()
        .iter()
        .map(|tab| (tab.id(), tab))
        .collect();
    let mut items = col().key("folder-panel-items").w_full();
    for id in &found {
        let Some(tab) = tabs.get(id) else {
            continue;
        };
        let id = *id;
        let selected = panel.selected == Some(id);
        let entry = tab_entry(entry_key(id), tab, selected, theme);
        items = items.child(
            dim_if_asleep(entry, tab)
                .on_pointer_move_local(move |state: &mut AppState, _, tx| {
                    let panel = &mut state.sidebar.folder_panel;
                    if panel.selected != Some(id) {
                        panel.selected = Some(id);
                        tx.instant();
                    }
                })
                .on_press_tx(move |state: &mut AppState, tx| pick(state, id, tx)),
        );
    }
    if found.is_empty() {
        items = items.child(
            row()
                .key("folder-panel-empty")
                .w_full()
                .h(ROW)
                .px(space::S3)
                .center_y()
                .child(
                    text("No matching tabs")
                        .font(type_::LABEL)
                        .color(theme.text_muted),
                ),
        );
    }

    let mut surface = tab_panel(PANEL, theme)
        .absolute(x, y)
        .w(width)
        .gap(space::S2)
        .radius(state.chrome_radius())
        .role("dialog")
        .label(label)
        // Keeps a press on the padding from reaching the page behind the panel.
        .on_press(|_: &mut AppState| {})
        .on_hover_change(|state: &mut AppState, inside, tx| {
            let now = tx.clock();
            let panel = &mut state.sidebar.folder_panel;
            panel.over_panel = inside;
            if inside {
                panel.candidate = None;
                if !panel.engaged {
                    panel.due = None;
                }
            } else {
                panel.schedule_close(now);
            }
            wake(state, tx);
            tx.live_only();
        })
        .transition(if reduced {
            Transition::none()
        } else {
            Transition::asymmetric(Transition::scale(0.97), Transition::none())
        })
        .child(search)
        .child(hairline(theme.overlay_border))
        .child(
            col()
                .key(LIST)
                .w_full()
                .h(list_height)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .role("listbox")
                .label(format!("Tabs in {}", folder.name))
                .child(items),
        );
    if panel.engaged {
        surface = surface.modal_tx(true, |state: &mut AppState, tx| {
            close(state, tx, true);
        });
    }
    Some(surface)
}

#[cfg(test)]
mod tests {
    use elaris_ui::{Env, KeyEvent, Mods, Runtime};

    use super::*;
    use crate::tab::TabSection;

    struct Window {
        runtime: Runtime<AppState>,
        tabs: [TabId; 4],
        folder: FolderId,
    }

    /// One tab outside the folder, active; three in the collapsed "Work" folder, the last asleep.
    /// The second was used more recently than the first.
    fn window(size: (f32, f32)) -> Window {
        let mut state = AppState::new(Some("https://outside.example/"));
        let outside = state.browser.active_tab().unwrap().id();
        let inside = [
            "https://alpha.example/one",
            "https://beta.example/two",
            "https://gamma.example/three",
        ]
        .map(|url| state.browser.open_tab(url).unwrap());
        for (tab, title) in inside
            .iter()
            .zip(["Alpha notes", "Beta board", "Gamma docs"])
        {
            state.browser.tab_mut(*tab).unwrap().title = title.into();
        }
        state.browser.tab_mut(inside[2]).unwrap().asleep = true;
        let folder = state.browser.create_folder(&inside, "Work").unwrap();
        state.browser.set_folder_collapsed(folder, true);
        state.browser.activate_tab(inside[0]);
        state.browser.activate_tab(inside[1]);
        state.browser.activate_tab(outside);
        let mut runtime = Runtime::new(state, crate::ui::view, size, Env::default());
        runtime.poll = Some(crate::app::poll);
        runtime.set_system_reduced_motion(true);
        runtime.frame(0.0);
        runtime.frame(0.016);
        Window {
            runtime,
            tabs: [outside, inside[0], inside[1], inside[2]],
            folder,
        }
    }

    fn center(runtime: &Runtime<AppState>, key: &str) -> [f32; 2] {
        let ([x, y, w, h], _) = runtime.presented(key).unwrap();
        [x + w / 2.0, y + h / 2.0]
    }

    fn hover_header(window: &mut Window) {
        let [x, y] = center(&window.runtime, &folder_key(window.folder));
        window.runtime.pointer_move(x, y);
        window.runtime.frame(0.0);
    }

    fn open(runtime: &Runtime<AppState>) -> bool {
        runtime.presented(PANEL).is_some()
    }

    fn focused(runtime: &Runtime<AppState>) -> Option<String> {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    fn rows(runtime: &Runtime<AppState>) -> Vec<TabId> {
        let panel = shown(&runtime.state).unwrap();
        matches(&runtime.state, panel)
    }

    fn press(runtime: &mut Runtime<AppState>, key: Key) {
        runtime.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        runtime.frame(0.016);
    }

    fn asleep(runtime: &Runtime<AppState>, tab: TabId) -> bool {
        let tab = runtime.state.browser.tab(tab).unwrap();
        tab.asleep && !tab.engine.sleep_requested
    }

    #[test]
    fn resting_on_a_collapsed_folder_opens_its_tabs_without_taking_focus() {
        let mut window = window((1000.0, 640.0));
        let before = focused(&window.runtime);
        hover_header(&mut window);
        window.runtime.frame(0.39);
        assert!(!open(&window.runtime));
        window.runtime.frame(0.02);
        window.runtime.frame(0.016);
        assert!(open(&window.runtime));
        assert_eq!(focused(&window.runtime), before);
        let [_, alpha, beta, gamma] = window.tabs;
        assert_eq!(rows(&window.runtime), [beta, alpha, gamma]);
        let input = window
            .runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(INPUT))
            .unwrap();
        assert_eq!(input.label.as_deref(), Some("Search Work"));
        // Rows fade in to their resting opacity.
        window.runtime.frame(0.3);
        let (_, opacity) = window.runtime.presented(&entry_key(gamma)).unwrap();
        assert_eq!(opacity, theme::ASLEEP_OPACITY);
        assert!(asleep(&window.runtime, gamma));
        let ([sidebar_x, _, sidebar_w, _], _) = window.runtime.presented("sidebar").unwrap();
        let ([x, ..], _) = window.runtime.presented(PANEL).unwrap();
        assert!(x >= sidebar_x + sidebar_w);
    }

    #[test]
    fn a_tab_name_field_keeps_the_folder_panel_closed() {
        let mut window = window((1000.0, 640.0));
        let tab = window.tabs[0];
        window
            .runtime
            .update(|state, tx| state.start_tab_rename(tab, tx));
        hover_header(&mut window);
        window.runtime.frame(0.5);
        window.runtime.frame(0.016);
        assert!(!open(&window.runtime));
    }

    #[test]
    fn a_press_on_the_panel_padding_stays_on_the_panel() {
        let mut window = window((1000.0, 640.0));
        hover_header(&mut window);
        window.runtime.frame(0.41);
        window.runtime.frame(0.43);
        assert!(open(&window.runtime));
        let ([x, y, _, h], _) = window.runtime.presented(PANEL).unwrap();
        let (px, py) = (x + 3.0, y + h - 3.0);
        window.runtime.pointer_move(px, py);
        window.runtime.frame(0.45);
        let before = focused(&window.runtime);
        window.runtime.pointer_down(px, py);
        window.runtime.pointer_up(px, py);
        window.runtime.frame(0.47);
        assert_eq!(focused(&window.runtime), before);
        assert!(open(&window.runtime));
    }

    #[test]
    fn an_open_or_empty_folder_shows_no_panel() {
        let mut window = window((1000.0, 640.0));
        let folder = window.folder;
        window
            .runtime
            .update(|state, _| state.toggle_folder(folder));
        window.runtime.frame(0.016);
        hover_header(&mut window);
        window.runtime.frame(0.5);
        assert!(!open(&window.runtime));

        let empty = window
            .runtime
            .state
            .browser
            .create_empty_folder(TabSection::Regular, None, "Later")
            .unwrap();
        window
            .runtime
            .update(move |state, _| state.browser.set_folder_collapsed(empty, true));
        window.runtime.frame(0.016);
        window.runtime.frame(0.016);
        window.folder = empty;
        hover_header(&mut window);
        window.runtime.frame(0.5);
        assert!(!open(&window.runtime));
    }

    #[test]
    fn the_pointer_can_cross_into_the_panel_and_leaving_it_closes_it() {
        let mut window = window((1000.0, 640.0));
        hover_header(&mut window);
        window.runtime.frame(0.41);
        window.runtime.frame(0.016);
        let [x, y] = center(&window.runtime, PANEL);
        window.runtime.pointer_move(x, y);
        window.runtime.frame(0.0);
        window.runtime.frame(0.5);
        assert!(open(&window.runtime));
        window.runtime.pointer_move(900.0, 620.0);
        window.runtime.frame(0.0);
        window.runtime.frame(0.2);
        assert!(open(&window.runtime), "leaving waits a moment");
        window.runtime.frame(0.06);
        window.runtime.frame(0.016);
        assert!(!open(&window.runtime));
    }

    #[test]
    fn clicking_a_row_shows_that_tab_and_keeps_the_folder_closed() {
        let mut window = window((1000.0, 640.0));
        let [_, alpha, _, gamma] = window.tabs;
        hover_header(&mut window);
        window.runtime.frame(0.41);
        window.runtime.frame(0.016);
        let [x, y] = center(&window.runtime, &entry_key(alpha));
        window.runtime.pointer_move(x, y);
        window.runtime.frame(0.016);
        window.runtime.pointer_down(x, y);
        window.runtime.pointer_up(x, y);
        window.runtime.frame(0.016);
        let state = &window.runtime.state;
        assert_eq!(state.browser.active_tab().unwrap().id(), alpha);
        assert!(state.browser.folder(window.folder).unwrap().collapsed);
        assert!(crate::ui::folder_icon_open(&window.runtime, window.folder));
        assert_eq!(shown(state), None);
        assert!(asleep(&window.runtime, gamma));
    }

    #[test]
    fn starting_a_drag_closes_the_panel() {
        let mut window = window((1000.0, 640.0));
        hover_header(&mut window);
        window.runtime.frame(0.41);
        window.runtime.frame(0.016);
        assert!(open(&window.runtime));
        let [x, y] = center(&window.runtime, &folder_key(window.folder));
        window.runtime.pointer_down(x, y);
        window.runtime.pointer_move(x, y + 40.0);
        window.runtime.frame(0.016);
        window.runtime.pointer_move(x, y + 80.0);
        window.runtime.frame(0.016);
        assert!(window.runtime.state.tab_drag.is_dragging());
        assert!(!open(&window.runtime));
        window.runtime.pointer_up(x, y + 80.0);
    }

    #[test]
    fn the_search_filters_by_title_or_address_and_enter_shows_the_tab_in_the_closed_folder() {
        let mut window = window((1000.0, 640.0));
        let [outside, alpha, beta, gamma] = window.tabs;
        let folder = window.folder;
        search(&mut window);

        press(&mut window.runtime, Key::Text("example/t".into()));
        assert_eq!(rows(&window.runtime), [beta, gamma]);
        press(&mut window.runtime, Key::Down);
        assert_eq!(
            window.runtime.state.sidebar.folder_panel.selected,
            Some(gamma)
        );
        assert!(
            asleep(&window.runtime, gamma),
            "selecting a row loads nothing"
        );
        press(&mut window.runtime, Key::Up);
        press(&mut window.runtime, Key::Up);
        assert_eq!(
            window.runtime.state.sidebar.folder_panel.selected,
            Some(beta)
        );

        for _ in 0.."example/t".len() {
            press(&mut window.runtime, Key::Backspace);
        }
        press(&mut window.runtime, Key::Text("alpha".into()));
        assert_eq!(rows(&window.runtime), [alpha]);
        press(&mut window.runtime, Key::Enter);
        window.runtime.frame(0.016);
        let state = &window.runtime.state;
        assert_eq!(state.browser.active_tab().unwrap().id(), alpha);
        assert_ne!(state.browser.active_tab().unwrap().id(), outside);
        assert!(state.browser.folder(folder).unwrap().collapsed);
        assert!(crate::ui::folder_icon_open(&window.runtime, window.folder));
        assert!(!open(&window.runtime));
        assert_eq!(
            focused(&window.runtime),
            Some(crate::ui::viewport::focus_key(&window.runtime.state.browser).to_string())
        );
        assert!(asleep(&window.runtime, gamma));
    }

    #[test]
    fn a_menu_a_move_or_a_lost_folder_closes_the_panel() {
        let mut window = window((1000.0, 640.0));
        let folder = window.folder;
        let reopen = search;

        reopen(&mut window);
        let tab = window.tabs[0];
        window.runtime.update(move |state, _| {
            state.open_context_menu(Some(tab), elaris_ui::PointerPress { x: 10.0, y: 10.0 });
        });
        window.runtime.frame(0.016);
        assert!(!open(&window.runtime));
        window
            .runtime
            .update(|state, _| state.dismiss_context_menu());

        reopen(&mut window);
        window.runtime.update(move |state, _| {
            state.open_context_menu(Some(tab), elaris_ui::PointerPress { x: 10.0, y: 10.0 });
            state.customize_folder(folder);
        });
        window.runtime.frame(0.016);
        assert!(!open(&window.runtime), "the folder picker closes the panel");
        hover_header(&mut window);
        window.runtime.frame(0.5);
        window.runtime.frame(0.016);
        assert!(!open(&window.runtime), "and keeps hover from reopening it");
        window
            .runtime
            .update(|state, _| state.close_folder_style_picker());

        reopen(&mut window);
        window.runtime.update(move |state, _| {
            let above = state.browser.open_tab("https://above.example/").unwrap();
            state
                .browser
                .move_tab_to(above, TabSection::Regular, 0)
                .unwrap();
        });
        window.runtime.frame(0.016);
        window.runtime.frame(0.016);
        assert!(
            !open(&window.runtime),
            "the header moved away from the panel"
        );

        reopen(&mut window);
        window
            .runtime
            .update(move |state, _| state.browser.ungroup_folder(folder));
        window.runtime.frame(0.016);
        assert!(!open(&window.runtime));
        assert_eq!(shown(&window.runtime.state), None);
    }

    #[test]
    fn renaming_a_folder_keeps_the_floating_sidebar_out() {
        let mut window = window((1000.0, 640.0));
        window.runtime.update(|state, _| {
            state.sidebar.collapsed = true;
            state.sidebar.peeking = true;
            state.sidebar.peek_inside = true;
        });
        window.runtime.frame(0.016);
        window.runtime.frame(0.5);
        let folder = window.folder;
        window
            .runtime
            .update(move |state, tx| state.start_folder_rename(folder, tx));
        window.runtime.frame(0.016);
        window.runtime.frame(0.016);
        let field = crate::app::folders::rename_key(folder);
        assert_eq!(focused(&window.runtime), Some(field.clone()));
        // The pointer leaves the sidebar, which would otherwise slide out by now.
        window
            .runtime
            .update(|state, _| state.sidebar.peek_inside = false);
        for _ in 0..120 {
            window.runtime.frame(0.016);
        }
        assert!(window.runtime.state.sidebar.peeking);
        assert_eq!(focused(&window.runtime), Some(field));
    }

    #[test]
    fn the_panel_stays_inside_a_short_window() {
        let height = 260.0;
        let mut window = window((720.0, height));
        // The space heading can put the folder below the fold in this short window.
        let key = folder_key(window.folder);
        window
            .runtime
            .update(|_, tx| tx.scroll_into_view_in("tabs-scroll", key));
        window.runtime.frame(0.016);
        window.runtime.frame(0.016);
        hover_open(&mut window);
        let ([x, y, w, h], _) = window.runtime.presented(PANEL).unwrap();
        assert!(x >= EDGE && x + w <= 720.0 - EDGE);
        assert!(y >= EDGE && y + h <= height - EDGE + 0.5, "{y} {h}");
    }

    /// Opens the panel by resting the pointer on the folder's header, coming from the page.
    fn hover_open(window: &mut Window) {
        window.runtime.pointer_move(900.0, 200.0);
        window.runtime.frame(0.016);
        hover_header(window);
        window.runtime.frame(0.5);
        window.runtime.frame(0.016);
        assert!(open(&window.runtime));
    }

    /// Opens the panel by hover and clicks its field, which takes focus.
    fn search(window: &mut Window) {
        hover_open(window);
        let [x, y] = center(&window.runtime, INPUT);
        window.runtime.pointer_move(x, y);
        window.runtime.pointer_down(x, y);
        window.runtime.pointer_up(x, y);
        window.runtime.frame(0.016);
        window.runtime.frame(0.016);
        assert_eq!(focused(&window.runtime).as_deref(), Some(INPUT));
    }

    #[test]
    fn ctrl_tab_from_the_search_leaves_focus_on_the_tab_switcher() {
        let mut window = window((1000.0, 640.0));
        window.runtime.on_key = Some(crate::shortcuts::on_key);
        search(&mut window);
        window.runtime.key(KeyEvent {
            key: Key::Tab,
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        window.runtime.frame(0.016);
        window.runtime.frame(0.032);
        assert!(window.runtime.state.tab_switcher.is_some());
        assert!(!open(&window.runtime));
        assert_ne!(focused(&window.runtime).as_deref(), Some(INPUT));
        assert_ne!(
            focused(&window.runtime),
            Some(crate::ui::viewport::focus_key(&window.runtime.state.browser).to_string())
        );
    }

    #[test]
    fn the_panel_narrows_to_fit_beside_a_wide_sidebar() {
        let sidebar = [0.0, 0.0, 400.0, 640.0];
        let [x, _, width] = placement([720.0, 640.0], sidebar, [0.0; 4], false, 200.0);
        assert_eq!(x, 400.0 + GAP);
        assert_eq!(x + width, 720.0 - EDGE);
        let right = [320.0, 0.0, 400.0, 640.0];
        let [x, _, width] = placement([720.0, 640.0], right, [0.0; 4], true, 200.0);
        assert_eq!(x, EDGE);
        assert_eq!(x + width, 320.0 - GAP);
        let [_, _, width] = placement([1400.0, 640.0], sidebar, [0.0; 4], false, 200.0);
        assert_eq!(width, WIDTH);
    }
}
