// SPDX-License-Identifier: GPL-3.0-only

//! The picker Customize Folder opens: an icon grid, a colour row, and a reset. Each choice
//! applies at once and leaves the other untouched; the plain folder icon keeps its open and
//! close motion in any colour.

use elaris_session::folder_style::{FolderColor, FolderIcon};
use elaris_ui::tok::{space, type_};
use elaris_ui::{
    Align, Color, Cursor, Cx, El, Icon, Shape, Side, Tx, canvas, col, el, icon, row, text,
};

use crate::app::AppState;
use crate::tab::FolderId;
use crate::ui::components::menu::Popover;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

const COLUMNS: usize = 6;
const CELL: f32 = 32.0;
const SWATCH: f32 = 20.0;
/// How far the arrow reaches out of the panel toward the header; also the panel's gap to the
/// sidebar.
const ARROW: f32 = 6.0;
const MENU: &str = "folder-style-menu";

/// Opens the picker on `folder` with keyboard focus on the folder's current icon.
pub(in crate::ui) fn open(state: &mut AppState, folder: FolderId, tx: &mut Tx) {
    state.customize_folder(folder);
    #[cfg(elaris_ui = "macos")]
    if crate::platform::macos::folder_style::claim(state.window_id) {
        return;
    }
    let current = state.browser.folder(folder).and_then(|found| found.icon);
    tx.focus(icon_key(current.map_or("Folder", FolderIcon::label)), false);
}

pub(crate) fn icon_key(label: &str) -> String {
    format!("folder-style-icon-{}", label.to_lowercase())
}

pub(super) fn view(state: &AppState, cx: &mut Cx<AppState>, theme: &Theme, overlays: &mut Vec<El>) {
    let Some((folder, point)) = state.folder_style_picker() else {
        return;
    };
    let Some(found) = state.browser.folder(folder) else {
        return;
    };
    let return_to = crate::ui::sidebar::tabs::folder_key(folder);
    let header = cx.window_layout(&return_to);
    // A collapsed sidebar's docked rect is a zero-width strip at the window's edge; while it
    // floats, the panel over the page is the sidebar the picker sits beside.
    let sidebar = cx.window_layout(if state.sidebar.peeking {
        "sidebar-peek"
    } else {
        "sidebar"
    });
    let on_right = state.sidebar_on_right();
    #[cfg(elaris_ui = "macos")]
    if crate::platform::macos::folder_style::installed() {
        use elaris_ui::PopoverEdge;
        let (rect, edge) = match (header, sidebar) {
            (Some(header), Some(sidebar)) => {
                let x = if on_right {
                    sidebar[0]
                } else {
                    sidebar[0] + sidebar[2]
                };
                (
                    [x, header[1], 1.0, header[3]],
                    if on_right {
                        PopoverEdge::Left
                    } else {
                        PopoverEdge::Right
                    },
                )
            }
            _ => ([point.x, point.y, 1.0, 1.0], PopoverEdge::Bottom),
        };
        overlays.push(crate::platform::macos::folder_style::anchor(rect, edge));
        return;
    }
    let body = panel(
        found.icon,
        found.color,
        theme,
        move |state: &mut AppState, change| change.apply(state, folder),
    );
    let popover = Popover::new("folder-style")
        .label(format!("Customize \u{201c}{}\u{201d}", found.name))
        .open(true)
        .on_close_anywhere(AppState::close_folder_style_picker)
        .child(body);
    // Beside the sidebar, level with the header, so the picker never covers the folder it
    // restyles. A header that is not laid out falls back to
    // where the menu was.
    let popover = match (header, sidebar) {
        (Some(header), Some(sidebar)) => {
            let edge = if on_right {
                sidebar[0]
            } else {
                sidebar[0] + sidebar[2]
            };
            let side = if on_right { Side::Left } else { Side::Right };
            popover.placement(side, Align::Start).beside(
                [edge, header[1], 0.0, header[3]],
                ARROW,
                return_to,
            )
        }
        _ => popover.at(point.x, point.y, return_to),
    };
    popover.build(state, theme, overlays);
    if let Some((header, panel)) = header.zip(cx.window_layout(MENU)) {
        overlays.extend(arrow(header, panel, theme));
    }
}

/// The small arrow on the panel's edge that points at the header's middle. It follows the
/// panel's laid-out rect, so it still points at the header when the panel shifts up near the
/// bottom of the window or flips to the other side. Under a chip in the tab strip it sits on the
/// panel's top edge, even when the panel shifts sideways to stay in the window.
fn arrow(header: [f32; 4], panel: [f32; 4], theme: &Theme) -> Option<El> {
    if panel[1] >= header[1] + header[3] {
        let middle = header[0] + header[2] / 2.0;
        let left = panel[0] + theme::MENU_RADIUS / 2.0;
        let right = panel[0] + panel[2] - theme::MENU_RADIUS / 2.0;
        if middle - ARROW < left || middle + ARROW > right {
            return None;
        }
        let outline = vec![[0.0, ARROW + 1.0], [ARROW, 0.0], [2.0 * ARROW, ARROW + 1.0]];
        let shape = Shape::new()
            .fill(outline.clone(), theme.overlay_panel)
            .stroke(outline, 1.0, theme.overlay_border)
            .view_box(2.0 * ARROW, ARROW + 1.0);
        return Some(
            canvas(shape)
                .key("folder-style-arrow")
                .absolute(middle - ARROW, panel[1] - ARROW)
                .size(2.0 * ARROW, ARROW + 1.0)
                .a11y_hidden(),
        );
    }
    let middle = header[1] + header[3] / 2.0;
    // Kept off the rounded corners, where its base would leave a gap to the panel's edge.
    let top = panel[1] + theme::MENU_RADIUS / 2.0;
    let bottom = panel[1] + panel[3] - theme::MENU_RADIUS / 2.0;
    if middle - ARROW < top || middle + ARROW > bottom {
        return None;
    }
    // The panel is right of the header when its left edge is past the header's middle.
    let pointing_left = panel[0] > header[0] + header[2] / 2.0;
    let (x, tip, base) = if pointing_left {
        (panel[0] - ARROW, 0.0, ARROW + 1.0)
    } else {
        (panel[0] + panel[2] - 1.0, ARROW + 1.0, 0.0)
    };
    let outline = vec![[base, 0.0], [tip, ARROW], [base, 2.0 * ARROW]];
    let shape = Shape::new()
        .fill(
            vec![[base, 0.0], [tip, ARROW], [base, 2.0 * ARROW]],
            theme.overlay_panel,
        )
        .stroke(outline, 1.0, theme.overlay_border)
        .view_box(ARROW + 1.0, 2.0 * ARROW);
    Some(
        canvas(shape)
            .key("folder-style-arrow")
            .absolute(x, middle - ARROW)
            .size(ARROW + 1.0, 2.0 * ARROW)
            .a11y_hidden(),
    )
}

#[derive(Clone, Copy)]
pub(crate) enum Change {
    Icon(Option<FolderIcon>),
    Color(Option<FolderColor>),
    Reset,
}

impl Change {
    pub(crate) fn apply(self, state: &mut AppState, folder: FolderId) {
        match self {
            Self::Icon(icon) => state.browser.set_folder_icon(folder, icon),
            Self::Color(color) => state.browser.set_folder_color(folder, color),
            Self::Reset => {
                state.browser.set_folder_icon(folder, None);
                state.browser.set_folder_color(folder, None);
            }
        }
    }
}

#[cfg(elaris_ui = "macos")]
pub(crate) fn size() -> (f32, f32) {
    let padding = 2.0 * space::S3;
    let width = COLUMNS as f32 * (CELL + space::S1) - space::S1;
    let height = 3.0 * theme::MENU_ROW_HEIGHT
        + 2.0 * CELL
        + SWATCH
        + 7.0 * space::S1
        + 2.0 * (1.0 + 2.0 * theme::MENU_SEPARATOR_GAP);
    (width + padding, height + padding)
}

pub(crate) fn panel<S: 'static>(
    selected: Option<FolderIcon>,
    color: Option<FolderColor>,
    theme: &Theme,
    edit: impl Fn(&mut S, Change) + Copy + 'static,
) -> El {
    let ink = theme.folder_picker_ink(color);
    let choices = std::iter::once(None).chain(FolderIcon::ALL.map(Some));
    let cells: Vec<El> = choices
        .map(|choice| {
            let glyph = choice.map_or(&icons::FOLDER, icons::folder_icon);
            let label = choice.map_or("Folder", FolderIcon::label);
            icon_cell(edit, choice, glyph, label, selected == choice, ink, theme)
        })
        .collect();
    let mut grid = col().gap(space::S1);
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        grid = grid.child(row().gap(space::S1).children(cells.by_ref().take(COLUMNS)));
    }
    let swatches = std::iter::once(None)
        .chain(FolderColor::ALL.map(Some))
        .map(|choice| swatch(edit, choice, color == choice, theme));
    let reset = row()
        .key("folder-style-reset")
        .h(theme::MENU_ROW_HEIGHT)
        .px(theme::MENU_ROW_PADDING)
        .center_y()
        .radius(theme::MENU_ITEM_RADIUS)
        .continuous_corners()
        .hover(theme.hover)
        .press(theme.press)
        .focus_highlight(theme.overlay_selected)
        .focusable(true)
        .press_on_return()
        .role("button")
        .label("Use Default Folder")
        .on_press(move |state| edit(state, Change::Reset))
        .child(
            text("Use Default Folder")
                .font(type_::BODY)
                .color(theme.text),
        );
    col()
        .gap(space::S1)
        .child(heading("Icon", theme))
        .child(grid.role("radiogroup").label("Icon").focus_group())
        .child(separator(theme))
        .child(heading("Colour", theme))
        .child(
            row()
                .gap(space::S1)
                .role("radiogroup")
                .label("Colour")
                .focus_group()
                .children(swatches),
        )
        .child(separator(theme))
        .child(reset)
}

fn icon_cell<S: 'static>(
    edit: impl Fn(&mut S, Change) + 'static,
    choice: Option<FolderIcon>,
    glyph: &'static Icon,
    label: &'static str,
    chosen: bool,
    ink: Color,
    theme: &Theme,
) -> El {
    let cell = el()
        .key(icon_key(label))
        .size(CELL, CELL)
        .center()
        .radius(theme::MENU_ITEM_RADIUS)
        .continuous_corners()
        .hover(theme.hover)
        .press(theme.press)
        .focus_highlight(theme.overlay_selected)
        .focusable(true)
        .focus_selected(chosen)
        .press_on_return()
        .role("radio")
        .label(label)
        .help(label)
        .checked(chosen)
        .cursor(Cursor::Pointer)
        .on_press(move |state| edit(state, Change::Icon(choice)))
        .child(icon(glyph, theme::ICON).color(if chosen { ink } else { theme.icon }));
    if chosen {
        cell.fill(theme.overlay_selected).border(1.0, theme.accent)
    } else {
        cell
    }
}

fn swatch<S: 'static>(
    edit: impl Fn(&mut S, Change) + 'static,
    choice: Option<FolderColor>,
    chosen: bool,
    theme: &Theme,
) -> El {
    let label = choice.map_or("Default", FolderColor::label);
    el().key(format!("folder-style-colour-{}", label.to_lowercase()))
        .size(SWATCH, SWATCH)
        .center()
        .radius(SWATCH / 2.0)
        .fill(theme.folder_picker_ink(choice))
        .hover_brightness(1.1)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .focusable(true)
        .focus_selected(chosen)
        .press_on_return()
        .role("radio")
        .label(label)
        .help(label)
        .checked(chosen)
        .cursor(Cursor::Pointer)
        .on_press(move |state| edit(state, Change::Color(choice)))
        .children(chosen.then(|| {
            canvas(
                elaris_ui::Shape::new()
                    .stroke(
                        icons::TICK.to_vec(),
                        theme::TICK_STROKE,
                        theme.overlay_panel,
                    )
                    .view_box(theme::ICON, theme::ICON),
            )
            .size(12.0, 12.0)
            .a11y_hidden()
        }))
}

fn heading(label: &'static str, theme: &Theme) -> El {
    row()
        .h(theme::MENU_ROW_HEIGHT)
        .center_y()
        .a11y_hidden()
        .child(text(label).font(type_::LABEL).color(theme.text_muted))
}

fn separator(theme: &Theme) -> El {
    el().h(1.0)
        .my(theme::MENU_SEPARATOR_GAP)
        .fill(theme.separator)
        .a11y_hidden()
}

#[cfg(test)]
mod tests {
    use elaris_session::folder_style::{FolderColor, FolderIcon};
    use elaris_ui::{Env, Key, KeyEvent, Mods, Runtime};

    use elaris_core::settings::SidebarSide;

    use crate::app::AppState;
    use crate::tab::{FolderId, TabSection};
    use crate::ui::sidebar::tabs::folder_key;

    struct Window {
        runtime: Runtime<AppState>,
        outer: FolderId,
        nested: FolderId,
    }

    fn window() -> Window {
        window_sized(800.0)
    }

    fn window_sized(height: f32) -> Window {
        let mut state = AppState::new(Some("https://one.example/"));
        let tab = state.browser.active_tab().unwrap().id();
        let outer = state.browser.create_folder(&[tab], "Work").unwrap();
        let nested = state
            .browser
            .create_empty_folder(TabSection::Regular, Some(outer), "Dev")
            .unwrap();
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, height),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        Window {
            runtime,
            outer,
            nested,
        }
    }

    fn settle(runtime: &mut Runtime<AppState>) {
        runtime.frame(0.016);
        runtime.frame(0.3);
    }

    fn click_at(runtime: &mut Runtime<AppState>, [x, y]: [f32; 2]) {
        runtime.pointer_move(x, y);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        settle(runtime);
    }

    fn center(runtime: &Runtime<AppState>, key: &str) -> [f32; 2] {
        let ([x, y, w, h], _) = runtime.presented(key).unwrap();
        [x + w / 2.0, y + h / 2.0]
    }

    fn click(runtime: &mut Runtime<AppState>, key: &str) {
        let point = center(runtime, key);
        click_at(runtime, point);
    }

    fn press(runtime: &mut Runtime<AppState>, key: Key) {
        runtime.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(runtime);
    }

    /// Right-clicks `folder`'s header and picks Customize Folder from its menu.
    fn customize(runtime: &mut Runtime<AppState>, folder: FolderId) {
        let [x, y] = center(runtime, &folder_key(folder));
        runtime.secondary_down(x, y);
        runtime.secondary_up(x, y);
        settle(runtime);
        let item = runtime
            .elements()
            .into_iter()
            .find(|element| {
                element.role == "menuitem" && element.label.as_deref() == Some("Customize…")
            })
            .expect("Customize Folder in the folder menu");
        let [x, y, w, h] = item.rect;
        click_at(runtime, [x + w / 2.0, y + h / 2.0]);
    }

    fn open(runtime: &Runtime<AppState>) -> bool {
        runtime.presented("folder-style-menu").is_some()
    }

    fn style(
        runtime: &Runtime<AppState>,
        folder: FolderId,
    ) -> (Option<FolderIcon>, Option<FolderColor>) {
        let found = runtime.state.browser.folder(folder).unwrap();
        (found.icon, found.color)
    }

    /// The header icon's test id: `open` or `shut` for the animated folder, else the icon's label.
    fn header_icon(runtime: &Runtime<AppState>, folder: FolderId) -> String {
        let key = format!("{}-icon", folder_key(folder));
        runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_ref() == Some(&key))
            .and_then(|element| element.test_id)
            .unwrap()
    }

    fn rect(runtime: &Runtime<AppState>, key: &str) -> [f32; 4] {
        runtime
            .presented(key)
            .unwrap_or_else(|| panic!("{key} not presented"))
            .0
    }

    /// The vertical middle of `rect`.
    fn middle(rect: [f32; 4]) -> f32 {
        rect[1] + rect[3] / 2.0
    }

    #[test]
    fn the_picker_opens_beside_the_sidebar_level_with_the_header() {
        for side in [SidebarSide::Left, SidebarSide::Right] {
            let mut window = window();
            let runtime = &mut window.runtime;
            runtime.update(|state, _| state.set_sidebar_side(side));
            settle(runtime);
            customize(runtime, window.outer);
            settle(runtime);
            let header = rect(runtime, &folder_key(window.outer));
            let sidebar = rect(runtime, "sidebar");
            let panel = rect(runtime, "folder-style-menu");
            let arrow = rect(runtime, "folder-style-arrow");
            if side == SidebarSide::Left {
                assert_eq!(panel[0], sidebar[0] + sidebar[2] + super::ARROW);
                assert_eq!(arrow[0], panel[0] - super::ARROW, "{side:?}");
            } else {
                assert_eq!(panel[0] + panel[2], sidebar[0] - super::ARROW);
                assert_eq!(arrow[0], panel[0] + panel[2] - 1.0, "{side:?}");
            }
            assert_eq!(panel[1], header[1], "{side:?}");
            assert_eq!(middle(arrow), middle(header), "{side:?}");
        }
    }

    #[test]
    fn the_picker_opens_outside_the_floating_sidebar_with_its_arrow_at_the_header() {
        for side in [SidebarSide::Left, SidebarSide::Right] {
            let mut window = window();
            let runtime = &mut window.runtime;
            runtime.update(|state, _| {
                state.set_sidebar_side(side);
                state.sidebar.collapsed = true;
            });
            runtime.frame(0.0);
            let edge = if side == SidebarSide::Left {
                2.0
            } else {
                1278.0
            };
            runtime.pointer_move(edge, 320.0);
            runtime.frame(1.0);
            runtime.frame(1.0);
            customize(runtime, window.nested);
            settle(runtime);
            let panel = rect(runtime, "sidebar-peek");
            let header = rect(runtime, &folder_key(window.nested));
            let picker = rect(runtime, "folder-style-menu");
            let arrow = rect(runtime, "folder-style-arrow");
            if side == SidebarSide::Left {
                assert_eq!(picker[0], panel[0] + panel[2] + super::ARROW, "{side:?}");
                assert_eq!(arrow[0], picker[0] - super::ARROW, "{side:?}");
            } else {
                assert_eq!(picker[0] + picker[2], panel[0] - super::ARROW, "{side:?}");
                assert_eq!(arrow[0], picker[0] + picker[2] - 1.0, "{side:?}");
            }
            assert_eq!(picker[1], header[1], "{side:?}");
            assert_eq!(middle(arrow), middle(header), "{side:?}");
        }
    }

    #[test]
    fn near_the_bottom_the_picker_shifts_up_and_its_arrow_still_points_at_the_header() {
        let mut window = window_sized(360.0);
        let runtime = &mut window.runtime;
        // The feedback bar can leave the nested header below the sidebar’s scroll clip.
        let header_key = folder_key(window.nested);
        runtime.update(move |_, tx| tx.scroll_into_view(header_key));
        settle(runtime);
        customize(runtime, window.nested);
        settle(runtime);
        let header = rect(runtime, &folder_key(window.nested));
        let panel = rect(runtime, "folder-style-menu");
        assert!(panel[1] < header[1], "{panel:?} shifts above {header:?}");
        assert!(panel[1] + panel[3] <= 360.0);
        assert_eq!(middle(rect(runtime, "folder-style-arrow")), middle(header));
    }

    #[test]
    fn a_nested_folder_takes_an_icon_and_a_colour_separately_and_resets_both() {
        let mut window = window();
        let runtime = &mut window.runtime;
        let nested = window.nested;
        customize(runtime, nested);
        assert!(open(runtime));
        assert!(runtime.state.context_menu().is_none());

        click(runtime, "folder-style-colour-teal");
        assert_eq!(style(runtime, nested), (None, Some(FolderColor::Teal)));
        assert!(matches!(
            header_icon(runtime, nested).as_str(),
            "open" | "shut"
        ));

        click(runtime, "folder-style-icon-code");
        assert_eq!(
            style(runtime, nested),
            (Some(FolderIcon::Code), Some(FolderColor::Teal))
        );
        assert_eq!(header_icon(runtime, nested), "Code");

        click(runtime, "folder-style-icon-folder");
        assert_eq!(style(runtime, nested), (None, Some(FolderColor::Teal)));
        click(runtime, "folder-style-icon-star");
        click(runtime, "folder-style-colour-default");
        assert_eq!(style(runtime, nested), (Some(FolderIcon::Star), None));

        click(runtime, "folder-style-colour-pink");
        click(runtime, "folder-style-reset");
        assert_eq!(style(runtime, nested), (None, None));
        assert!(open(runtime), "choices keep the picker open");
        assert_eq!(style(runtime, window.outer), (None, None));

        press(runtime, Key::Escape);
        assert!(!open(runtime));
    }

    fn focused(runtime: &Runtime<AppState>) -> Option<String> {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    #[test]
    fn the_menu_key_on_a_folder_reaches_customize_and_escape_closes_it() {
        let mut window = window();
        let runtime = &mut window.runtime;
        let nested = window.nested;
        runtime.set_full_keyboard_access(true);
        runtime.update(move |_, tx| tx.focus(folder_key(nested), true));
        settle(runtime);
        assert_eq!(focused(runtime), Some(folder_key(nested)));
        press(runtime, Key::ContextMenu);
        assert_eq!(runtime.state.context_folder(), Some(nested));
        assert_eq!(
            focused(runtime).as_deref(),
            Some("sidebar-context-menu-item0"),
            "the menu takes focus"
        );
        for _ in 0..3 {
            press(runtime, Key::Down);
        }
        let label = runtime
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.label);
        assert_eq!(label.as_deref(), Some("Customize…"));
        press(runtime, Key::Enter);
        assert!(open(runtime));
        assert_eq!(
            focused(runtime).as_deref(),
            Some("folder-style-icon-folder")
        );
        press(runtime, Key::Escape);
        assert!(!open(runtime));
        assert_eq!(
            focused(runtime),
            Some(folder_key(nested)),
            "focus goes back to the folder"
        );
    }

    #[test]
    fn escape_on_a_folder_menu_opened_from_the_keyboard_goes_back_to_the_folder() {
        let mut window = window();
        let runtime = &mut window.runtime;
        let nested = window.nested;
        runtime.set_full_keyboard_access(true);
        runtime.update(move |_, tx| tx.focus(folder_key(nested), true));
        settle(runtime);
        press(runtime, Key::ContextMenu);
        assert!(runtime.state.context_menu().is_some());
        press(runtime, Key::Escape);
        assert!(runtime.state.context_menu().is_none());
        assert_eq!(focused(runtime), Some(folder_key(nested)));
    }

    #[test]
    fn escape_closes_the_picker_after_focus_leaves_it() {
        let mut window = window();
        let runtime = &mut window.runtime;
        runtime.set_full_keyboard_access(true);
        customize(runtime, window.nested);
        assert!(open(runtime));
        let outer = window.outer;
        runtime.update(move |_, tx| tx.focus(folder_key(outer), true));
        settle(runtime);
        assert_eq!(focused(runtime), Some(folder_key(outer)));
        assert!(open(runtime));
        press(runtime, Key::Escape);
        assert!(!open(runtime));
    }

    /// Runs the floating sidebar's hide timer `seconds` after the last frame, as `poll` does.
    fn settle_peek(runtime: &mut Runtime<AppState>, seconds: f64) {
        runtime.frame(seconds);
        runtime.update_if(|state, tx| crate::ui::settle_sidebar_peek(state, tx.clock(), tx));
        // Long enough for a leaving sidebar to finish its exit.
        runtime.frame(0.0);
        runtime.frame(1.0);
        runtime.frame(0.0);
    }

    #[test]
    fn the_floating_sidebar_stays_while_its_folder_picker_is_open() {
        for escape in [true, false] {
            let mut window = window();
            let runtime = &mut window.runtime;
            runtime.update(|state, _| state.sidebar.collapsed = true);
            runtime.frame(0.0);
            runtime.pointer_move(2.0, 320.0);
            runtime.frame(1.0);
            runtime.frame(1.0);
            assert!(runtime.presented("sidebar-peek").is_some());
            customize(runtime, window.nested);
            assert!(open(runtime));

            // Off the sidebar onto the page, past the hide delay.
            runtime.pointer_move(900.0, 400.0);
            settle_peek(runtime, 1.0);
            settle_peek(runtime, 1.0);
            assert!(runtime.presented("sidebar-peek").is_some());
            assert!(open(runtime));

            if escape {
                press(runtime, Key::Escape);
            } else {
                click_at(runtime, [900.0, 400.0]);
            }
            assert!(!open(runtime));
            runtime.pointer_move(900.0, 400.0);
            settle_peek(runtime, 0.0);
            settle_peek(runtime, 0.2);
            assert!(runtime.presented("sidebar-peek").is_none());
        }
    }

    #[test]
    fn a_press_outside_or_losing_the_folder_closes_the_picker() {
        let mut window = window();
        let runtime = &mut window.runtime;
        customize(runtime, window.outer);
        assert!(open(runtime));
        click_at(runtime, [1200.0, 700.0]);
        assert!(!open(runtime));
        assert_eq!(style(runtime, window.outer), (None, None));

        customize(runtime, window.nested);
        let nested = window.nested;
        runtime.update(move |state, _| state.browser.ungroup_folder(nested));
        settle(runtime);
        assert!(!open(runtime));
    }

    #[test]
    fn arrows_pick_an_icon_and_tab_moves_on_to_the_colours() {
        let mut window = window();
        let runtime = &mut window.runtime;
        let outer = window.outer;
        customize(runtime, outer);
        let focused = |runtime: &Runtime<AppState>| {
            runtime
                .elements()
                .into_iter()
                .find(|element| element.focused)
                .and_then(|element| element.key)
        };
        assert_eq!(
            focused(runtime).as_deref(),
            Some("folder-style-icon-folder")
        );
        // The first arrow shows the highlight where it is; the next moves it and picks.
        press(runtime, Key::Right);
        press(runtime, Key::Right);
        assert_eq!(focused(runtime).as_deref(), Some("folder-style-icon-work"));
        assert_eq!(style(runtime, outer), (Some(FolderIcon::Work), None));
        press(runtime, Key::Tab);
        assert_eq!(
            focused(runtime).as_deref(),
            Some("folder-style-colour-default")
        );
        press(runtime, Key::Right);
        assert_eq!(
            style(runtime, outer),
            (Some(FolderIcon::Work), Some(FolderColor::Red))
        );
    }
}
