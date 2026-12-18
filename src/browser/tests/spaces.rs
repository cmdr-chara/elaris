// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::tab::TabSection;

fn urls(browser: &Browser) -> Vec<String> {
    browser
        .shown_tabs()
        .iter()
        .map(|tab| tab.url.clone())
        .collect()
}

fn two_spaces() -> (Browser, elaris_session::spaces::SpaceId) {
    let mut browser = Browser::default();
    let work = browser.create_space("Work", None, None).unwrap();
    (browser, work)
}

#[test]
fn each_space_shows_only_its_own_tabs() {
    let (mut browser, work) = two_spaces();
    browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    browser.open_tab("https://work.example/").unwrap();
    assert_eq!(urls(&browser), ["https://work.example/"]);
    assert_eq!(browser.tabs().len(), 2);
    browser.focus_space(browser.spaces().first());
    assert_eq!(urls(&browser), ["https://home.example/"]);
}

#[test]
fn a_space_remembers_the_tab_it_showed() {
    let (mut browser, work) = two_spaces();
    let first = browser.open_tab("https://a.example/").unwrap();
    let second = browser.open_tab("https://b.example/").unwrap();
    browser.activate_tab(second);
    browser.focus_space(work);
    assert!(browser.active_tab().is_none());
    browser.focus_space(browser.spaces().first());
    assert_eq!(browser.active_tab().map(Tab::id), Some(second));
    assert_ne!(Some(first), browser.active_tab().map(Tab::id));
}

#[test]
fn favourites_are_shared_by_every_space() {
    let (mut browser, work) = two_spaces();
    let tab = browser.open_tab("https://fav.example/").unwrap();
    browser.move_tab_to(tab, TabSection::Favourite, 0).unwrap();
    browser.focus_space(work);
    assert_eq!(urls(&browser), ["https://fav.example/"]);
}

#[test]
fn closing_the_last_tab_of_a_space_shows_the_blank_page_not_another_space() {
    let (mut browser, work) = two_spaces();
    browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    let only = browser.open_tab("https://work.example/").unwrap();
    browser.close_tab(only);
    assert!(browser.active_tab().is_none());
    assert_eq!(browser.active_space(), work);
}

#[test]
fn activating_a_tab_of_another_space_brings_its_space_forward() {
    let (mut browser, work) = two_spaces();
    let home = browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    browser.activate_tab(home);
    assert_eq!(browser.active_space(), browser.spaces().first());
    assert_eq!(browser.active_tab().map(Tab::id), Some(home));
}

#[test]
fn tab_cycling_stays_in_the_space() {
    let (mut browser, work) = two_spaces();
    browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    let a = browser.open_tab("https://a.example/").unwrap();
    let b = browser.open_tab("https://b.example/").unwrap();
    assert_eq!(browser.tab_beside(a, 1), Some(b));
    assert_eq!(browser.tab_beside(b, 1), Some(a));
}

#[test]
fn moving_a_tab_to_another_space_leaves_its_old_one() {
    let (mut browser, work) = two_spaces();
    let a = browser.open_tab("https://a.example/").unwrap();
    let b = browser.open_tab("https://b.example/").unwrap();
    browser.activate_tab(a);
    assert!(browser.move_tab_to_space(a, work));
    assert_eq!(urls(&browser), ["https://b.example/"]);
    assert_eq!(browser.active_tab().map(Tab::id), Some(b));
    browser.focus_space(work);
    assert_eq!(urls(&browser), ["https://a.example/"]);
    assert!(!browser.move_tab_to_space(a, work));
}

#[test]
fn moving_the_active_split_pane_keeps_the_other_pane_on_screen() {
    let (mut browser, work) = two_spaces();
    let a = browser.open_tab("https://a.example/").unwrap();
    let b = browser.open_tab("https://b.example/").unwrap();
    browser.begin_split(a, 0);
    browser.place_split(b, 1);
    assert_eq!(browser.active_tab().map(Tab::id), Some(b));

    assert!(browser.move_tab_to_space(b, work));
    assert_eq!(browser.active_tab().map(Tab::id), Some(a));
    assert!(browser.displayed_split().is_none());
    assert_eq!(urls(&browser), ["https://a.example/"]);
    browser.focus_space(work);
    assert_eq!(urls(&browser), ["https://b.example/"]);
}

#[test]
fn deleting_a_space_moves_its_tabs_to_a_neighbour() {
    let (mut browser, work) = two_spaces();
    browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    browser.open_tab("https://work.example/").unwrap();
    let first = browser.spaces().first();
    assert_eq!(browser.delete_space(work), Some(first));
    assert_eq!(browser.active_space(), first);
    assert_eq!(
        urls(&browser),
        ["https://home.example/", "https://work.example/"]
    );
    assert_eq!(browser.delete_space(first), None);
}

#[test]
fn deleting_a_background_space_keeps_the_one_on_screen() {
    let (mut browser, work) = two_spaces();
    let home = browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    browser.open_tab("https://work.example/").unwrap();
    browser.focus_space(browser.spaces().first());
    browser.delete_space(work);
    assert_eq!(browser.active_tab().map(Tab::id), Some(home));
    assert_eq!(browser.tabs().len(), 2);
}

#[test]
fn folders_travel_with_their_space() {
    let (mut browser, work) = two_spaces();
    browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    let a = browser.open_tab("https://a.example/").unwrap();
    let b = browser.open_tab("https://b.example/").unwrap();
    browser.create_folder(&[a, b], "Pair").unwrap();
    assert_eq!(browser.section_root(TabSection::Regular).len(), 1);
    browser.focus_space(browser.spaces().first());
    assert_eq!(browser.section_root(TabSection::Regular).len(), 1);
    assert_eq!(urls(&browser), ["https://home.example/"]);
    browser.focus_space(work);
    assert_eq!(browser.section_root(TabSection::Regular).len(), 1);
    assert_eq!(browser.folders().len(), 1);
}

#[test]
fn reordering_spaces_keeps_every_tab() {
    let (mut browser, work) = two_spaces();
    browser.open_tab("https://home.example/").unwrap();
    browser.focus_space(work);
    browser.open_tab("https://work.example/").unwrap();
    browser.move_space(work, 0);
    assert_eq!(browser.spaces().first(), work);
    assert_eq!(browser.tabs().len(), 2);
    assert_eq!(urls(&browser), ["https://work.example/"]);
}

#[test]
fn private_windows_keep_one_space() {
    let mut browser = Browser {
        private: true,
        ..Browser::default()
    };
    assert!(browser.create_space("Nope", None, None).is_none());
}
