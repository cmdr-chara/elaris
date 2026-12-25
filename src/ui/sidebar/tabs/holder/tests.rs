// SPDX-License-Identifier: GPL-3.0-only

//! A row kept as drawn looks, moves and answers as one drawn again on every change does.

use elaris::engine_api::Favicon;
use elaris_core::appearance::AccentColor;
use elaris_core::settings::{PinnedClose, SidebarSide};
use elaris_session::internal::InternalRoute;
use elaris_ui::{Env, Runtime, TextEdit, Tx};

use super::{KEEPS_ROWS, ROWS_DRAWN};
use crate::app::AppState;
use crate::engine::TabUpdate;
use crate::profiles::ProfileShared;
use crate::tab::{FolderId, Tab, TabId, TabSection};
use crate::ui::sidebar::tabs::folder_key;
use crate::ui::theme;

/// The tab on `name`'s site.
fn tab(state: &AppState, name: &str) -> TabId {
    let mut tabs = state.browser.tabs().iter();
    tabs.find(|tab| tab.url.contains(name))
        .unwrap_or_else(|| panic!("no tab on {name}"))
        .id()
}

fn folder(state: &AppState, name: &str) -> FolderId {
    let mut folders = state.browser.folders().iter();
    folders.find(|folder| folder.name == name).unwrap().id
}

/// The key of one `part` of the row of the tab on `name`'s site.
fn part(part: &str, name: &str) -> impl Fn(&AppState) -> String {
    move |state| format!("{part}-{}", tab(state, name).raw())
}

/// A window with two favourites, two pinned tabs, a folder within a folder and `more` tabs under
/// the five on their own. With none of those, every row is in view.
fn window(more: usize) -> Runtime<AppState> {
    // Two windows of one profile would pass their settings on to each other.
    ProfileShared::reset_test_windows();
    let mut state = AppState::new(Some("https://mail.example/"));
    state.browser.split_view_limit = 4;
    for name in [
        "calendar", "music", "notes", "news", "maps", "photos", "recipes", "trains", "weather",
        "films",
    ] {
        let url = format!("https://{name}.example/");
        state.browser.open_tab(&url).unwrap();
    }
    for index in 0..more {
        let url = format!("https://more-{index}.example/");
        state.browser.open_tab(&url).unwrap();
    }
    for (name, section, index) in [
        ("mail", TabSection::Favourite, 0),
        ("calendar", TabSection::Favourite, 1),
        ("music", TabSection::Pinned, 0),
        ("notes", TabSection::Pinned, 1),
    ] {
        let id = tab(&state, name);
        state.browser.move_tab_to(id, section, index).unwrap();
    }
    let home = ["photos", "recipes"].map(|name| tab(&state, name));
    state.browser.create_folder(&home, "Home").unwrap();
    state.browser.create_folder(&home[1..], "Food").unwrap();
    let news = tab(&state, "news");
    state.activate(news);
    let mut window = Runtime::new(state, crate::ui::view, (960.0, 900.0), Env::new(false, 1.0));
    window.poll = Some(crate::app::poll);
    window
}

/// Two windows told the same things: the first keeps the rows it has drawn, and the second draws
/// every row again on every change.
struct Twins {
    windows: [Runtime<AppState>; 2],
    pointer: [f32; 2],
}

impl Twins {
    fn new(more: usize) -> Self {
        let kept = window(more);
        KEEPS_ROWS.set(false);
        let fresh = window(more);
        KEEPS_ROWS.set(true);
        let mut twins = Self {
            windows: [kept, fresh],
            pointer: [0.0; 2],
        };
        twins.run("the window opens");
        twins
    }

    fn each<T>(&mut self, act: impl Fn(&mut Runtime<AppState>) -> T) -> [T; 2] {
        let [kept, fresh] = &mut self.windows;
        let kept = act(kept);
        KEEPS_ROWS.set(false);
        let fresh = act(fresh);
        KEEPS_ROWS.set(true);
        [kept, fresh]
    }

    /// Runs both until they rest, or for a second.
    fn run(&mut self, what: &str) {
        for frame in 0..60 {
            if !self.frame(what, frame) {
                break;
            }
        }
        self.compare(what);
    }

    /// Runs both for `frames`, moving or not.
    fn wait(&mut self, what: &str, frames: usize) {
        for frame in 0..frames {
            self.frame(what, frame);
        }
        self.compare(what);
    }

    /// Runs both for a frame, which has to be drawn the same, and tells whether they still move.
    fn frame(&mut self, what: &str, frame: usize) -> bool {
        let moving = self.each(|window| window.frame(1.0 / 60.0));
        let [kept, fresh] = self.windows.each_ref().map(shapes);
        let apart = kept
            .iter()
            .zip(&fresh)
            .position(|(kept, fresh)| kept != fresh);
        assert!(
            apart.is_none() && kept.len() == fresh.len(),
            "{what}, frame {frame}: {} shapes drawn and {} expected, the first apart {:#?}",
            kept.len(),
            fresh.len(),
            self.windows
                .each_ref()
                .map(|window| apart.map(|at| window.instances[at]))
        );
        assert_eq!(moving[0], moving[1], "{what}, frame {frame}: still moving");
        moving[0]
    }

    /// Both have to hold the same.
    fn compare(&self, what: &str) {
        for held in [elements, spoken, tabs] {
            let [kept, fresh] = self.windows.each_ref().map(held);
            let apart = kept.iter().zip(&fresh).find(|(kept, fresh)| kept != fresh);
            assert!(
                apart.is_none() && kept.len() == fresh.len(),
                "{what}: {} held and {} expected, the first apart {apart:#?}",
                kept.len(),
                fresh.len()
            );
        }
    }

    fn change(&mut self, what: &str, act: impl Fn(&mut AppState, &mut Tx)) {
        self.each(|window| window.update(|state, tx| act(state, tx)));
        self.run(what);
    }

    /// The page of the tab on `name`'s site sends `update`.
    fn page(&mut self, what: &str, name: &str, update: impl Fn() -> TabUpdate) {
        self.change(what, |state, _| {
            let id = tab(state, name);
            state.browser.tab_mut(id).unwrap().update(update());
        });
    }

    /// Moves the pointer to the middle of the element that `key` names.
    fn point(&mut self, key: impl Fn(&AppState) -> String) {
        let window = &self.windows[0];
        let key = key(&window.state);
        let presented = window.presented(&key);
        let ([x, y, width, height], _) = presented.unwrap_or_else(|| panic!("no {key}"));
        self.point_at([x + width / 2.0, y + height / 2.0]);
    }

    fn point_at(&mut self, [x, y]: [f32; 2]) {
        self.pointer = [x, y];
        self.each(|window| window.pointer_move(x, y));
    }

    fn down(&mut self) {
        let [x, y] = self.pointer;
        self.each(|window| window.pointer_down(x, y));
    }

    fn up(&mut self) {
        let [x, y] = self.pointer;
        self.each(|window| window.pointer_up(x, y));
    }

    /// Presses the element that `key` names.
    fn press(&mut self, what: &str, key: impl Fn(&AppState) -> String) {
        self.point(key);
        self.run("the pointer gets there");
        self.down();
        self.up();
        self.run(what);
    }

    /// Whether the tab on `name`'s site is open, in the window that keeps its rows.
    fn has(&self, name: &str) -> bool {
        let mut tabs = self.windows[0].state.browser.tabs().iter();
        tabs.any(|tab| tab.url.contains(name))
    }

    /// How many lists of regular tabs the window that keeps its rows holds.
    fn lists(&self) -> usize {
        lists(&self.windows[0])
    }
}

/// How many lists of regular tabs the window holds.
fn lists(window: &Runtime<AppState>) -> usize {
    let elements = window.elements().into_iter();
    elements
        .filter(|element| !element.exiting && element.key.as_deref() == Some("regular-rows"))
        .count()
}

/// What the window has drawn, to the bit.
fn shapes(window: &Runtime<AppState>) -> Vec<[[u32; 4]; 8]> {
    let shapes = window.instances.iter();
    shapes
        .map(|shape| {
            let [rect, radii, fill, border] = [shape.rect, shape.radii, shape.fill, shape.border]
                .map(|four| four.map(f32::to_bits));
            let [params, uv, clip] =
                [shape.params, shape.uv, shape.clip].map(|four| four.map(f32::to_bits));
            [rect, radii, fill, border, params, uv, clip, shape.fade]
        })
        .collect()
}

/// The window's elements, apart from their keys: those hold the tabs' numbers, which no two
/// windows share.
fn elements(window: &Runtime<AppState>) -> Vec<String> {
    let elements = window.elements().into_iter();
    elements
        .map(|mut element| {
            element.key = None;
            element.path.clear();
            format!("{element:?}")
        })
        .collect()
}

/// What screen readers are told, apart from names made of keys.
fn spoken(window: &Runtime<AppState>) -> Vec<String> {
    let items: Vec<serde_json::Map<String, serde_json::Value>> =
        serde_json::from_str(&window.a11y_json()).unwrap();
    let named_by_key = ["p", "i", "a", "ct", "ow"];
    items
        .into_iter()
        .map(|item| {
            let told = item
                .into_iter()
                .filter(|(name, _)| !named_by_key.contains(&name.as_str()));
            format!("{:?}", told.collect::<Vec<_>>())
        })
        .collect()
}

/// The tabs themselves, which tell what a press did.
fn tabs(window: &Runtime<AppState>) -> Vec<String> {
    let browser = &window.state.browser;
    let active = browser.active_tab().map(Tab::id);
    let tabs = browser.tabs().iter();
    tabs.map(|tab| {
        let shown = active == Some(tab.id());
        let (section, asleep, muted) = (tab.section(), tab.asleep, tab.muted);
        format!(
            "{} in {section:?}, shown {shown}, asleep {asleep}, muted {muted}",
            tab.url
        )
    })
    .collect()
}

#[test]
fn a_kept_row_shows_every_change_to_its_tab() {
    let mut twins = Twins::new(0);
    let title = |title: &'static str| move || TabUpdate::Title(title.into());
    twins.page("a page names itself", "maps", title("Atlas"));
    twins.page("a page loses its name", "maps", title(""));
    twins.page("a page goes elsewhere", "maps", || {
        TabUpdate::Navigation("https://maps.example/route".into())
    });

    let icon = |rgba: [u8; 4]| {
        move || {
            TabUpdate::Favicon(Some(Favicon {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
            }))
        }
    };
    twins.page("an icon arrives", "maps", icon([200, 30, 30, 255]));
    twins.page("another icon follows", "maps", icon([30, 30, 200, 255]));
    let asleep = |asleep| {
        move |state: &mut AppState, _: &mut Tx| {
            for name in ["maps", "trains"] {
                let id = tab(state, name);
                state.browser.tab_mut(id).unwrap().asleep = asleep;
            }
        }
    };
    twins.change("tabs fall asleep", asleep(true));
    twins.page(
        "a sleeping tab's icon changes",
        "maps",
        icon([9, 99, 9, 255]),
    );
    twins.change("they wake", asleep(false));
    twins.page("an icon goes", "maps", || TabUpdate::Favicon(None));

    twins.page("a page loads", "maps", || TabUpdate::Loading(true));
    for reduced in [true, false] {
        twins.each(|window| window.set_system_reduced_motion(reduced));
        twins.run(&format!("the system reduces motion: {reduced}"));
    }
    for reduced in [true, false] {
        let what = format!("the setting reduces motion: {reduced}");
        twins.change(&what, |state, _| state.settings.set_reduce_motion(reduced));
    }
    twins.page("the page has loaded", "maps", || TabUpdate::Loading(false));

    twins.page("a page plays", "maps", || TabUpdate::PlayingAudio(true));
    twins.press("its sound goes off", part("audio", "maps"));
    twins.press("its sound comes on", part("audio", "maps"));
    twins.page("the page is quiet", "maps", || {
        TabUpdate::PlayingAudio(false)
    });

    twins.change("a page of our own opens", |state, _| {
        state.open_tab_in_front("elaris://history").unwrap();
    });
    twins.change("it shows another", |state, _| {
        let id = tab(state, "history");
        let route = InternalRoute::parse("elaris://downloads").unwrap();
        state.browser.navigate_internal(id, route).unwrap();
    });

    twins.press("another tab is shown", part("tab", "trains"));
    twins.change("tabs are selected", |state, _| {
        state.tab_selection = ["maps", "films"].map(|name| tab(state, name)).to_vec();
    });
    twins.change("none is", |state, _| state.tab_selection.clear());
    twins.point(part("tab", "films"));
    twins.run("the pointer is on a row");
    twins.page("the row changes under it", "films", title("Tonight"));
}

#[test]
fn a_kept_row_of_a_pinned_tab_does_what_its_buttons_say() {
    let mut twins = Twins::new(0);
    twins.page("a pinned page is left", "music", || {
        TabUpdate::Navigation("https://music.example/album".into())
    });
    let asleep = |state: &mut AppState, _: &mut Tx| {
        let id = tab(state, "notes");
        state.browser.tab_mut(id).unwrap().asleep = true;
    };
    twins.change("another falls asleep", asleep);
    twins.press("a pinned tab is shown", part("tab", "music"));
    for behaviour in PinnedClose::ALL {
        twins.change(
            &format!("closing one is set to {behaviour:?}"),
            |state, _| {
                state.settings.pinned_close = behaviour;
            },
        );
    }
    // The button of a sleeping tab looks the same from here on, but no longer asks the setting.
    twins.change("closing one switches away", |state, _| {
        state.settings.pinned_close = PinnedClose::Switch;
    });
    twins.press("the sleeping tab closes", part("close", "notes"));
    assert!(!twins.has("notes"));
    assert!(twins.has("album"));
    twins.press("the pinned page is back", part("pinned-back", "music"));
    assert!(twins.has("music") && !twins.has("album"));
    twins.press("the pinned tab is left", part("close", "music"));
}

#[test]
fn a_kept_rows_close_button_fades_in_through_a_report_from_another_page() {
    let mut twins = Twins::new(0);
    twins.each(|window| window.set_paint_keep_strict(true));
    twins.change("a tab falls asleep", |state, _| {
        let id = tab(state, "maps");
        state.browser.tab_mut(id).unwrap().asleep = true;
    });
    twins.each(|window| {
        window.update(|state, _| {
            let id = tab(state, "maps");
            state.activate(id);
            // As its engine does once it is back.
            state.browser.tab_mut(id).unwrap().asleep = false;
        });
    });
    // How far the button is there, next to the row it is in, which brightens as its tab wakes.
    let shown = |twins: &Twins| {
        let window = &twins.windows[0];
        let opacity = |name| {
            let key = part(name, "maps")(&window.state);
            let mut elements = window.elements().into_iter();
            elements
                .find(|element| element.key.as_deref() == Some(key.as_str()))
                .map_or(0.0, |element| element.opacity)
        };
        opacity("close") / opacity("tab")
    };
    twins.wait("the sleeping tab is shown", 4);
    let before = shown(&twins);
    assert!(before > 0.0 && before < 0.9, "its button fades: {before}");
    twins.each(|window| {
        window.update(|state, tx| {
            tx.instant();
            let id = tab(state, "films");
            let page = state.browser.tab_mut(id).unwrap();
            page.update(TabUpdate::Title("Tonight".into()));
        });
    });
    twins.wait("another page names itself", 1);
    let after = shown(&twins);
    assert!(after > before && after < 0.95, "and goes on: {after}");
    twins.run("the button is there");
    assert!(shown(&twins) > 0.999);
}

#[test]
fn a_kept_row_takes_on_every_look() {
    let mut twins = Twins::new(0);
    for dark in [true, false] {
        twins.each(|window| window.set_system_dark(dark));
        twins.run(&format!("the system is dark: {dark}"));
    }
    for increased in [true, false] {
        twins.each(|window| window.set_system_increased_contrast(increased));
        twins.run(&format!("the system increases contrast: {increased}"));
    }
    for accent in [AccentColor::Pink, AccentColor::Blue] {
        twins.change(&format!("the accent is {accent:?}"), |state, _| {
            state.set_accent_color(accent);
        });
    }
    for opacity in [20, 90] {
        twins.change(&format!("the window's tint is {opacity}"), |state, _| {
            state.set_tint_opacity(opacity);
        });
    }
    for width in [theme::SIDEBAR_MIN_WIDTH, 320.0, theme::SIDEBAR_WIDTH] {
        twins.change(&format!("the sidebar is {width} wide"), |state, _| {
            state.sidebar.width = width;
        });
    }
    for side in [SidebarSide::Right, SidebarSide::Left] {
        twins.change(&format!("the sidebar is on the {side:?}"), |state, _| {
            state.set_sidebar_side(side);
        });
    }
}

#[test]
fn kept_rows_make_way_as_rows_drawn_again_do() {
    let mut twins = Twins::new(0);
    let header = |name: &'static str| move |state: &AppState| folder_key(folder(state, name));
    twins.point(header("Home"));
    twins.run("the pointer lights up a folder");
    twins.page("a tab in it changes while it is lit", "photos", || {
        TabUpdate::Title("Album".into())
    });
    twins.change("the sidebar narrows while it is lit", |state, _| {
        state.sidebar.width = theme::SIDEBAR_MIN_WIDTH;
    });
    twins.point_at([700.0, 450.0]);
    twins.run("the pointer leaves it");
    twins.change("the sidebar widens", |state, _| {
        state.sidebar.width = theme::SIDEBAR_WIDTH;
    });
    twins.press("the folder in it closes", header("Food"));
    twins.press("the folder closes", header("Home"));
    twins.press("the folder opens", header("Home"));

    twins.change("a name is edited", |state, tx| {
        state.start_tab_rename(tab(state, "maps"), tx);
    });
    twins.change("a tab has a name of its own", |state, _| {
        state.tab_name_input = TextEdit::new("Atlas".to_owned());
        state.commit_tab_rename();
    });

    twins.change("a tab opens", |state, _| {
        state.open_tab_in_front("https://extra.example/").unwrap();
    });
    twins.press("it closes", part("close", "extra"));
    for (section, index) in [
        (TabSection::Regular, 3),
        (TabSection::Pinned, 0),
        (TabSection::Favourite, 1),
        (TabSection::Regular, 0),
    ] {
        let what = format!("a tab moves to place {index} of {section:?}");
        twins.change(&what, |state, _| {
            let id = tab(state, "maps");
            state.browser.move_tab_to(id, section, index).unwrap();
        });
    }
    twins.change("a tab moves into a folder", |state, _| {
        state.move_tab_into_folder(tab(state, "maps"), folder(state, "Food"));
    });
    twins.change("and out", |state, _| {
        state.move_tab_out_of_folder(tab(state, "maps"));
    });

    twins.change("two tabs join", |state, _| {
        state.activate(tab(state, "trains"));
        state.place_split_tab(tab(state, "weather"), 1);
    });
    twins.change("they part", |state, _| {
        state.browser.exit_split_of(tab(state, "trains"));
    });
    twins.change("tabs of two sections share the page", |state, _| {
        state.activate(tab(state, "music"));
        state.place_split_tab(tab(state, "weather"), 1);
    });
    twins.change("they part too", |state, _| {
        state.browser.exit_split_of(tab(state, "music"));
    });

    twins.change("another space is on screen", |state, tx| {
        let work = state.browser.create_space("Work", None, None).unwrap();
        state.switch_space(work, tx);
    });
    twins.change("the first is back", |state, tx| {
        let first = state.browser.spaces().first();
        state.switch_space(first, tx);
    });
}

#[test]
fn kept_rows_step_aside_for_a_dragged_tab() {
    let mut twins = Twins::new(0);
    for drops in [true, false] {
        twins.point(part("tab", "films"));
        twins.down();
        twins.run("a tab is pressed");
        for over in ["trains", "maps", "photos", "notes"] {
            twins.point(part("tab", over));
            twins.run(&format!("it is dragged over {over}"));
        }
        if drops {
            twins.up();
            twins.run("it is dropped");
            let films = tab(&twins.windows[0].state, "films");
            let browser = &twins.windows[0].state.browser;
            assert_ne!(browser.tabs().last().map(Tab::id), Some(films));
        } else {
            twins.change("it goes back", |state, tx| {
                state.cancel_tab_drag();
                tx.motion(theme::TAB_REORDER_MOTION);
            });
            twins.up();
            twins.run("the button is up");
        }
    }
}

#[test]
fn a_row_kept_out_of_view_is_up_to_date_when_it_scrolls_in() {
    // A long list builds only the rows in view.
    for more in [40, 120] {
        scrolls_in(more);
    }
}

fn scrolls_in(more: usize) {
    let mut twins = Twins::new(more);
    let last = format!("more-{}", more - 1);
    let list = |_: &AppState| "tabs-scroll".to_owned();
    twins.point(list);
    let wheel = |twins: &mut Twins, what: &str, by: f32| {
        let [x, y] = twins.pointer;
        twins.each(|window| window.wheel(x, y, by));
        twins.run(what);
    };
    wheel(&mut twins, "the list scrolls", -300.0);
    twins.page("a row below changes", &last, || {
        TabUpdate::Title("Last of all".into())
    });
    twins.page("a row above changes", "music", || {
        TabUpdate::Title("Concert".into())
    });
    wheel(&mut twins, "the end scrolls in", -5000.0);
    wheel(&mut twins, "the start scrolls in", 5000.0);
}

#[test]
fn kept_rows_follow_the_list_into_the_floating_panel_and_back() {
    let mut twins = Twins::new(0);
    let title = |title: &'static str| move || TabUpdate::Title(title.into());
    let toggle = |state: &mut AppState, tx: &mut Tx| crate::ui::toggle_sidebar(state, tx);
    twins.change("the sidebar hides", toggle);
    twins.page("a page changes unseen", "maps", title("Hidden"));
    for returns in [true, false] {
        twins.point_at([2.0, 450.0]);
        twins.wait("the panel slides in", 30);
        assert_eq!(twins.lists(), 1);
        twins.page("a page changes in the panel", "maps", title("Floating"));

        // The panel leaves a moment after the pointer.
        twins.point_at([700.0, 450.0]);
        let keep = (theme::SIDEBAR_PEEK_KEEP * 60.0).ceil() as usize;
        twins.wait("the panel leaves", keep + 3);
        assert_eq!(twins.lists(), 1, "the panel's, sliding out");
        twins.each(|window| {
            window.update(|state, _| {
                let id = tab(state, "maps");
                let update = TabUpdate::Title("Leaving".into());
                state.browser.tab_mut(id).unwrap().update(update);
            });
        });
        twins.wait("a page changes meanwhile", 1);
        if returns {
            twins.point_at([2.0, 450.0]);
        }
        twins.wait(
            if returns {
                "the panel turns back"
            } else {
                "it is gone"
            },
            40,
        );
    }
    assert_eq!(twins.lists(), 0, "a hidden sidebar has no list");
    twins.page("a page changes unseen again", "maps", title("Hidden again"));
    twins.change("the sidebar shows", toggle);
    twins.page("a page changes in view", "maps", title("Docked"));
}

/// The tabs with a row of their own: two pinned, two in folders and five outside any.
const LONE_TABS: usize = 9;

/// How many rows of lone tabs were drawn since the last call, up to the end of `frames` more.
fn rows_drawn(window: &mut Runtime<AppState>, frames: usize) -> usize {
    for _ in 0..frames {
        window.frame(1.0 / 60.0);
    }
    ROWS_DRAWN.take()
}

fn name_maps(window: &mut Runtime<AppState>, title: &str) {
    window.update(|state, _| {
        let id = tab(state, "maps");
        let title = TabUpdate::Title(title.into());
        state.browser.tab_mut(id).unwrap().update(title);
    });
}

#[test]
fn a_change_draws_only_the_rows_it_shows_in_again() {
    let mut window = window(0);
    assert!(rows_drawn(&mut window, 60) >= LONE_TABS);

    window.update(|state, _| state.sidebar.pointer_inside = true);
    assert_eq!(
        rows_drawn(&mut window, 60),
        0,
        "nothing in the list changed"
    );
    name_maps(&mut window, "Atlas");
    assert_eq!(rows_drawn(&mut window, 60), 1, "one page changed its title");
    window.update(|state, _| state.activate(tab(state, "films")));
    assert_eq!(
        rows_drawn(&mut window, 60),
        2,
        "one tab was shown for another"
    );
    window.update(|state, _| drop(state.browser.open_tab("https://late.example/")));
    assert_eq!(rows_drawn(&mut window, 60), 1, "one tab was opened");
    window.update(|state, _| {
        let maps = tab(state, "maps");
        state.browser.close_tab(maps);
    });
    assert_eq!(rows_drawn(&mut window, 60), 0, "one tab was closed");
    window.set_system_dark(true);
    assert!(
        rows_drawn(&mut window, 60) >= LONE_TABS,
        "every colour changed"
    );
}

#[test]
fn lighting_a_folder_draws_none_of_its_tabs_again() {
    // A long list builds only the rows in view.
    for more in [0, 120] {
        let mut window = window(more);
        rows_drawn(&mut window, 60);
        let home = folder(&window.state, "Home");
        let tints = ["photos", "recipes"].map(|name| {
            let line = part("tab-line", name)(&window.state);
            format!("{line}-tint-{}", home.raw())
        });
        let assert_lit = |window: &Runtime<AppState>, lit: bool| {
            let elements = window.elements();
            for tint in &tints {
                let mut elements = elements.iter();
                let tint = elements.find(|element| element.key.as_ref() == Some(tint));
                assert_eq!(tint.unwrap().fill.a > 1e-4, lit, "{more} more tabs");
            }
        };
        assert_lit(&window, false);

        for _ in 0..2 {
            let (x, y) = window.find(&folder_key(home)).unwrap();
            window.pointer_move(x, y);
            assert_eq!(rows_drawn(&mut window, 60), 0, "the folder lights up");
            assert_lit(&window, true);
            // The tabs in the folder stay kept while only a row outside it changes.
            name_maps(&mut window, "Atlas");
            assert_eq!(rows_drawn(&mut window, 60), 1, "one page outside changed");
            window.pointer_move(700.0, 450.0);
            assert_eq!(rows_drawn(&mut window, 60), 0, "the pointer leaves it");
            assert_lit(&window, false);
            name_maps(&mut window, "Maps");
            assert_eq!(rows_drawn(&mut window, 60), 1, "one page outside changed");
        }
    }
}

/// The list of tabs outside the pinned ones, as screen readers get it.
fn regular_list(node: &serde_json::Value) -> Option<&serde_json::Value> {
    if node["key"] == "regular-rows" {
        return Some(node);
    }
    node["children"].as_array()?.iter().find_map(regular_list)
}

/// The places `node` and what is in it tell, in order.
fn places(node: &serde_json::Value, told: &mut Vec<u64>) {
    told.extend(node["position"].as_u64());
    for child in node["children"].as_array().into_iter().flatten() {
        places(child, told);
    }
}

/// Every folder, split and lone tab takes one place in the list, and a split's tabs count apart.
#[track_caller]
fn assert_places(window: &Runtime<AppState>, what: &str) {
    let tree = window.accessibility_json();
    let list = regular_list(&tree).expect("the list is there");
    let (mut place, mut splits) = (0, 0);
    for row in list["children"].as_array().unwrap() {
        place += 1;
        let mut told = Vec::new();
        places(row, &mut told);
        if told.len() > 1 {
            splits += 1;
            assert_eq!(told, [place, 1, 2], "{what}: {row}");
        } else {
            assert_eq!(told, [place], "{what}: {row}");
        }
    }
    assert!(place > 5, "{what}: {place} rows");
    assert_eq!(splits, 1, "{what}");
    assert_eq!(list["setSize"], place, "{what}");
}

#[test]
fn every_row_tells_its_place_in_the_list() {
    let mut window = window(3);
    window.update(|state, _| {
        let films = tab(state, "films");
        state
            .browser
            .move_tab_to(films, TabSection::Regular, 1)
            .unwrap();
        state.activate(tab(state, "news"));
        state.place_split_tab(tab(state, "weather"), 1);
    });
    rows_drawn(&mut window, 60);
    assert_places(&window, "a split and two folders");

    window.update(|state, _| drop(state.browser.open_tab("https://late.example/")));
    rows_drawn(&mut window, 60);
    assert_places(&window, "a tab opened");
    window.update(|state, _| {
        let films = tab(state, "films");
        state.browser.close_tab(films);
    });
    rows_drawn(&mut window, 60);
    assert_places(&window, "a tab closed");
    window.update(|state, _| {
        let home = folder(state, "Home");
        state.toggle_folder(home);
    });
    rows_drawn(&mut window, 60);
    assert_places(&window, "a folder closed");
}

#[test]
fn every_built_row_of_a_long_list_tells_its_place() {
    // Long enough to build only the rows in view.
    let mut window = window(120);
    // The tabs outside the pinned ones, and the two folders some of them are in.
    let count = 120 + (LONE_TABS as u64 - 2) + 2;
    for (to, end) in [(0.0, 1), (1.0e6, count)] {
        window.update(|_, tx| tx.scroll_to_instant("tabs-scroll", 0.0, to));
        rows_drawn(&mut window, 60);
        let tree = window.accessibility_json();
        let list = regular_list(&tree).expect("the list is there");
        let mut told = Vec::new();
        places(list, &mut told);
        assert_eq!(list["setSize"], count, "scrolled to {to}");
        assert!(told.contains(&end), "scrolled to {to}: {told:?}");
        assert!(
            told.is_sorted_by(|a, b| a < b),
            "scrolled to {to}: {told:?}"
        );
        let tabs = list["children"].as_array().unwrap().len();
        assert_eq!(told.len(), tabs, "scrolled to {to}: a row tells no place");
        assert!(tabs > 10 && tabs < 96, "{tabs} rows built");
    }
}

#[test]
fn the_floating_panel_keeps_its_rows_until_it_is_gone() {
    let mut window = window(0);
    window.update(crate::ui::toggle_sidebar);
    rows_drawn(&mut window, 60);
    window.pointer_move(2.0, 450.0);
    rows_drawn(&mut window, 30);
    name_maps(&mut window, "Floating");
    assert_eq!(rows_drawn(&mut window, 1), 1, "one row says so");

    window.pointer_move(700.0, 450.0);
    let keep = (theme::SIDEBAR_PEEK_KEEP * 60.0).ceil() as usize;
    rows_drawn(&mut window, keep + 3);
    assert!(window.presented("sidebar-peek").is_some(), "it slides out");
    assert_eq!(lists(&window), 1);
    name_maps(&mut window, "Leaving");
    assert_eq!(rows_drawn(&mut window, 1), 1, "one row says so meanwhile");

    rows_drawn(&mut window, 60);
    assert!(window.presented("sidebar-peek").is_none(), "it is gone");
    assert_eq!(lists(&window), 0, "a hidden sidebar has no list");
    name_maps(&mut window, "Hidden");
    assert_eq!(rows_drawn(&mut window, 1), 0, "no row is there to say so");
}
