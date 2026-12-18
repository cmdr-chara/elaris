// SPDX-License-Identifier: GPL-3.0-only

//! Builds the native menu bar and its items, and installs it on the AppKit main thread.

use std::cell::Cell;

use objc2_05::rc::Retained;
use objc2_05::runtime::{AnyObject, ProtocolObject, Sel};
use objc2_05::{msg_send, msg_send_id, sel};
use objc2_app_kit_02::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuDelegate, NSMenuItem};
use objc2_foundation_02::{MainThreadMarker, NSString};

use super::items::{
    Action, EditAction, ItemSpec, action_from_id, action_id, edit, item, native, native_control,
    native_option, separator, shortcut_item,
};
use super::quit::quit_guard;
use super::target::menu_target_class;
use super::{FULL_SCREEN_ITEM, KEYS_PAUSED, MENU_ITEMS, MENU_TARGET, PAUSED_KEYS};
use crate::app::AppState;
use crate::shortcuts::Shortcut;

fn menu(
    title: &str,
    specs: &[ItemSpec],
    mtm: MainThreadMarker,
    target: &ProtocolObject<dyn NSMenuDelegate>,
    items: &mut Vec<Retained<NSMenuItem>>,
) -> Retained<NSMenu> {
    let menu = unsafe { NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &NSString::from_str(title)) };
    unsafe { menu.setAutoenablesItems(false) };
    // SAFETY: the target class declares NSMenuDelegate conformance and lives as long as menu items.
    unsafe { menu.setDelegate(Some(target)) };
    for spec in specs {
        if spec.title.is_empty() {
            let separator = NSMenuItem::separatorItem(mtm);
            menu.addItem(&separator);
            continue;
        }
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                &NSString::from_str(spec.title),
                Some(if spec.action.is_some() {
                    sel!(menuAction:)
                } else {
                    native_selector(spec.title)
                }),
                &NSString::from_str(spec.key),
            )
        };
        if let Some(action) = spec.action {
            unsafe {
                item.setTarget(Some(target_object(target)));
                item.setTag(action_id(action));
            }
            items.push(item.clone());
        } else if spec.title == "Enter Full Screen" {
            FULL_SCREEN_ITEM.with(|slot| *slot.borrow_mut() = Some(item.clone()));
        }
        if !spec.key.is_empty() {
            set_modifiers(&item, spec.shift, spec.option, spec.control);
        }
        menu.addItem(&item);
    }
    menu
}

/// Command plus the given modifiers, for an item that has a key equivalent.
fn set_modifiers(item: &NSMenuItem, shift: bool, option: bool, control: bool) {
    let flag = |on: bool, flag: NSEventModifierFlags| {
        if on { flag } else { NSEventModifierFlags(0) }
    };
    item.setKeyEquivalentModifierMask(
        NSEventModifierFlags::NSEventModifierFlagCommand
            | flag(shift, NSEventModifierFlags::NSEventModifierFlagShift)
            | flag(option, NSEventModifierFlags::NSEventModifierFlagOption)
            | flag(control, NSEventModifierFlags::NSEventModifierFlagControl),
    );
}

/// Takes every menu item's key away while `paused`, so AppKit lets a chord being recorded reach
/// the window instead of running a menu item (Quit and Minimize included), and gives them back
/// after.
pub(super) fn pause_key_equivalents(paused: bool) {
    if KEYS_PAUSED.with(|slot| slot.replace(paused)) == paused {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if paused {
        let mut keyed = Vec::new();
        if let Some(menu) = unsafe { NSApplication::sharedApplication(mtm).mainMenu() } {
            collect_keyed(&menu, &mut keyed);
        }
        for (item, _) in &keyed {
            unsafe { item.setKeyEquivalent(&NSString::from_str("")) };
        }
        PAUSED_KEYS.with(|slot| *slot.borrow_mut() = keyed);
    } else {
        for (item, key) in PAUSED_KEYS.with(|slot| slot.take()) {
            unsafe { item.setKeyEquivalent(&key) };
        }
        // The keymap may have changed while paused.
        apply_key_equivalents();
    }
}

/// Each item in `menu` and its submenus that has a key, with that key.
fn collect_keyed(menu: &NSMenu, keyed: &mut Vec<(Retained<NSMenuItem>, Retained<NSString>)>) {
    for index in 0..unsafe { menu.numberOfItems() } {
        let Some(item) = (unsafe { menu.itemAtIndex(index) }) else {
            continue;
        };
        let key = unsafe { item.keyEquivalent() };
        if key.length() > 0 {
            keyed.push((item.clone(), key));
        }
        if let Some(submenu) = unsafe { item.submenu() } {
            collect_keyed(&submenu, keyed);
        }
    }
}

/// Gives each shortcut item the chord the keymap has for it now, or none. AppKit answers menu
/// key equivalents before the window sees the key, so a stale one would keep an old chord alive.
pub(crate) fn apply_key_equivalents() {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let paused = KEYS_PAUSED.with(Cell::get);
    MENU_ITEMS.with(|slot| {
        for item in slot.borrow().iter() {
            let tag = unsafe { msg_send![&**item, tag] };
            let Some(Action::Shortcut(shortcut)) = action_from_id(tag) else {
                continue;
            };
            let chord = shortcut
                .binding()
                .map(|binding| binding.chord)
                .filter(|_| !paused);
            let key = chord.map_or(String::new(), |chord| chord.key.to_string());
            unsafe { item.setKeyEquivalent(&NSString::from_str(&key)) };
            if let Some(chord) = chord {
                set_modifiers(item, chord.shift, chord.option, false);
            }
        }
    });
}

fn target_object(target: &ProtocolObject<dyn NSMenuDelegate>) -> &AnyObject {
    // SAFETY: ProtocolObject is repr(C) over AnyObject, and this object is the registered target.
    unsafe { &*(std::ptr::from_ref(target).cast::<AnyObject>()) }
}

fn native_selector(title: &str) -> Sel {
    match title {
        "About Elaris" => sel!(orderFrontStandardAboutPanel:),
        "Hide Elaris" => sel!(hide:),
        "Hide Others" => sel!(hideOtherApplications:),
        "Show All" => sel!(unhideAllApplications:),
        "Quit Elaris" => sel!(terminate:),
        "Undo" => sel!(undo:),
        "Redo" => sel!(redo:),
        "Cut" => sel!(cut:),
        "Copy" => sel!(copy:),
        "Paste" => sel!(paste:),
        "Select All" => sel!(selectAll:),
        "Minimize" => sel!(performMiniaturize:),
        "Zoom" => sel!(performZoom:),
        "Enter Full Screen" | "Exit Full Screen" => sel!(toggleFullScreen:),
        "Bring All to Front" => sel!(arrangeInFront:),
        _ => sel!(doNothing:),
    }
}

/// Installs Elaris's native menu bar on the AppKit main thread.
pub(crate) fn install(app: elaris_ui::AppHandle<AppState>) {
    let _ = app;
    elaris_ui::set_quit_guard(quit_guard);
    let mtm = MainThreadMarker::new().expect("AppKit menus install on the main thread");
    let application = NSApplication::sharedApplication(mtm);
    let target: Retained<ProtocolObject<dyn NSMenuDelegate>> =
        unsafe { msg_send_id![menu_target_class(), new] };
    let mut items = Vec::new();
    let app_menu = menu(
        "Elaris",
        &[
            native("About Elaris", "", false),
            separator(),
            shortcut_item("Settings…", Shortcut::OpenSettings),
            separator(),
            native("Hide Elaris", "h", false),
            native_option("Hide Others", "h"),
            native("Show All", "", false),
            separator(),
            native("Quit Elaris", "q", false),
        ],
        mtm,
        &target,
        &mut items,
    );
    let file = menu(
        "File",
        &[
            shortcut_item("New Window", Shortcut::NewWindow),
            shortcut_item("New Private Window", Shortcut::NewPrivateWindow),
            shortcut_item("New Tab", Shortcut::NewTab),
            shortcut_item("Open File…", Shortcut::OpenFile),
            shortcut_item("Close Tab", Shortcut::Close),
            shortcut_item("Reopen Closed Tab", Shortcut::ReopenClosedTab),
        ],
        mtm,
        &target,
        &mut items,
    );
    let edit = menu(
        "Edit",
        &[
            edit("Undo", EditAction::Undo, "z", false),
            edit("Redo", EditAction::Redo, "z", true),
            separator(),
            edit("Cut", EditAction::Cut, "x", false),
            edit("Copy", EditAction::Copy, "c", false),
            shortcut_item("Copy Address", Shortcut::CopyAddress),
            edit("Paste", EditAction::Paste, "v", false),
            edit("Select All", EditAction::SelectAll, "a", false),
            separator(),
            shortcut_item("Find in Page", Shortcut::Find),
        ],
        mtm,
        &target,
        &mut items,
    );
    let view = menu(
        "View",
        &[
            shortcut_item("Reload", Shortcut::Reload),
            shortcut_item("Reload Without Cache", Shortcut::ReloadBypassingCache),
            separator(),
            shortcut_item("Zoom In", Shortcut::ZoomIn),
            shortcut_item("Zoom Out", Shortcut::ZoomOut),
            shortcut_item("Reset Page Zoom", Shortcut::ResetZoom),
            shortcut_item("View Page Source", Shortcut::ViewSource),
            shortcut_item("Toggle Sidebar", Shortcut::ToggleSidebar),
            separator(),
            item("Split Left", Action::SplitLeft, "", false),
            item("Split Right", Action::SplitRight, "", false),
            item("Exit Split View", Action::ExitSplit, "", false),
            separator(),
            item(
                "Capture Window with Panels…",
                Action::CaptureWindowWithPanels,
                "",
                false,
            ),
            separator(),
            native_control("Enter Full Screen", "f"),
        ],
        mtm,
        &target,
        &mut items,
    );
    let history = menu(
        "History",
        &[
            shortcut_item("Show History", Shortcut::OpenHistory),
            shortcut_item("Show Downloads", Shortcut::OpenDownloads),
            shortcut_item("Back", Shortcut::Back),
            shortcut_item("Forward", Shortcut::Forward),
            item(
                "Reopen Closed Tab",
                Action::Shortcut(Shortcut::ReopenClosedTab),
                "",
                false,
            ),
        ],
        mtm,
        &target,
        &mut items,
    );
    let bookmarks = menu(
        "Bookmarks",
        &[
            shortcut_item("Bookmark This Page", Shortcut::BookmarkPage),
            shortcut_item("Bookmark All Tabs…", Shortcut::BookmarkAllTabs),
            shortcut_item("Search Bookmarks…", Shortcut::SearchBookmarks),
            shortcut_item("Manage Bookmarks", Shortcut::OpenBookmarks),
        ],
        mtm,
        &target,
        &mut items,
    );
    let tabs = menu(
        "Tabs",
        &[
            shortcut_item("Next Tab", Shortcut::NextTab),
            shortcut_item("Previous Tab", Shortcut::PreviousTab),
            item("Move Tab to Favourites", Action::Favourite, "", false),
            item("Pin Tab", Action::Pin, "", false),
            item("Split Left", Action::SplitLeft, "", false),
            item("Split Right", Action::SplitRight, "", false),
            item("Exit Split View", Action::ExitSplit, "", false),
        ],
        mtm,
        &target,
        &mut items,
    );
    let window = menu(
        "Window",
        &[
            native("Minimize", "m", false),
            native("Zoom", "", false),
            separator(),
            shortcut_item("Task Manager", Shortcut::OpenTaskManager),
            separator(),
            native("Bring All to Front", "", false),
        ],
        mtm,
        &target,
        &mut items,
    );
    let developer = menu(
        "Developer",
        &[shortcut_item(
            "Performance Inspector",
            Shortcut::OpenPerformanceInspector,
        )],
        mtm,
        &target,
        &mut items,
    );
    let root_menu =
        unsafe { NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &NSString::from_str("")) };
    for (name, submenu) in [
        ("Elaris", app_menu),
        ("File", file),
        ("Edit", edit),
        ("View", view),
        ("History", history),
        ("Bookmarks", bookmarks),
        ("Tabs", tabs),
        ("Window", window),
        ("Developer", developer),
    ] {
        let root = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                &NSString::from_str(name),
                None,
                &NSString::from_str(""),
            )
        };
        root.setSubmenu(Some(&submenu));
        root_menu.addItem(&root);
    }
    application.setMainMenu(Some(&root_menu));
    MENU_ITEMS.with(|slot| *slot.borrow_mut() = items);
    MENU_TARGET.with(|slot| *slot.borrow_mut() = Some(target));
    apply_key_equivalents();
}
