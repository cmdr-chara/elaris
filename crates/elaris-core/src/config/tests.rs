// SPDX-License-Identifier: GPL-3.0-only

//! Unit tests for configuration parsing, validation and comment-preserving writes.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use crate::address::SearchEngine;
use crate::appearance::{AccentColor, BackgroundColor, GlassStyle};
use crate::keybindings::Chord;
use crate::permissions::{AutoplayPolicy, PermissionKind, PermissionState, PermissionStore};
use crate::settings::{
    AddressBarPosition, CompactToolbarStyle, ContentBlockList, DownloadDirectory, NewTabPosition,
    PageStyle, PinnedClose, ProfileSwitchMode, Settings, SettingsChange, SidebarSide,
    SiteForceDark, StartupMode, Toolbar, ToolbarArea, ToolbarItem, WindowDecorations,
};

use super::write::NEXT_TEMP_FILE;
use super::*;

#[test]
fn keys_of_the_removed_horizontal_layout_load_without_issues() {
    let parsed = parse(
        "[appearance]\ntab_layout = 'horizontal'\ncompact_tabs = true\nopen_tab_on_startup = true\n\
         show_tab_strip_when_empty = true\nhorizontal_address_bar_full_width = false\n\
         horizontal_full_pinned_tabs = true\nbookmarks_bar = false\naddress_bar = 'toolbar'\n\
         [keybindings]\ntoggle_bookmarks_bar = 'mod+shift+b'\n",
    )
    .unwrap();
    assert!(parsed.issues.is_empty(), "{:?}", parsed.issues);
    assert_eq!(parsed.settings.address_bar, AddressBarPosition::Toolbar);
}

#[test]
fn address_bar_defaults_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-address-bar-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    let defaults = parse("").unwrap().settings;
    assert_eq!(defaults.address_bar, AddressBarPosition::Sidebar);
    assert!(defaults.collapsed_toolbar);
    for position in AddressBarPosition::ALL {
        write_change(&path, &SettingsChange::AddressBar(position)).unwrap();
        let settings = parse(&fs::read_to_string(&path).unwrap()).unwrap().settings;
        assert_eq!(settings.address_bar, position);
    }
    assert_eq!(defaults.font, "Inter");
    for font in ["IBM Plex Sans, sans-serif", "Inter"] {
        write_change(&path, &SettingsChange::Font(font.to_owned())).unwrap();
        let settings = parse(&fs::read_to_string(&path).unwrap()).unwrap().settings;
        assert_eq!(settings.font, font);
    }
    for kept in [false, true] {
        write_change(&path, &SettingsChange::CollapsedToolbar(kept)).unwrap();
        let settings = parse(&fs::read_to_string(&path).unwrap()).unwrap().settings;
        assert_eq!(settings.collapsed_toolbar, kept);
    }
    let invalid = parse("[appearance]\naddress_bar = 'bottom'").unwrap();
    assert_eq!(invalid.settings.address_bar, AddressBarPosition::Sidebar);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn sidebar_side_defaults_to_left_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-sidebar-side-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert_eq!(parse("").unwrap().settings.sidebar_side, SidebarSide::Left);
    for side in [SidebarSide::Right, SidebarSide::Left] {
        write_change(&path, &SettingsChange::SidebarSide(side)).unwrap();
        assert_eq!(
            parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .settings
                .sidebar_side,
            side
        );
    }
    let invalid = parse("[appearance]\nsidebar_side = 'middle'").unwrap();
    assert_eq!(invalid.settings.sidebar_side, SidebarSide::Left);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn window_decorations_default_to_auto_and_round_trip() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-decorations-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert_eq!(
        parse("").unwrap().settings.window_decorations,
        WindowDecorations::Auto
    );
    for mode in WindowDecorations::ALL {
        write_change(&path, &SettingsChange::WindowDecorations(mode)).unwrap();
        assert_eq!(
            parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .settings
                .window_decorations,
            mode
        );
    }
    let invalid = parse("[linux]\ndecorations = 'fancy'").unwrap();
    assert_eq!(invalid.settings.window_decorations, WindowDecorations::Auto);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn rune_compositor_defaults_to_layered_pages_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-rune-compositor-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert!(!parse("").unwrap().settings.rune_compositor);
    for enabled in [true, false] {
        write_change(&path, &SettingsChange::RuneCompositor(enabled)).unwrap();
        assert_eq!(
            parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .settings
                .rune_compositor,
            enabled
        );
    }
    let invalid = parse("[linux]\nrune_compositor = 'yes'").unwrap();
    assert!(!invalid.settings.rune_compositor);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dock_tag_defaults_to_visible_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-dock-tag-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert!(parse("").unwrap().settings.show_dock_tag);
    for enabled in [false, true] {
        write_change(&path, &SettingsChange::ShowDockTag(enabled)).unwrap();
        assert_eq!(
            parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .settings
                .show_dock_tag,
            enabled
        );
    }
    let invalid = parse("[macos]\nshow_dock_tag = \"yes\"").unwrap();
    assert!(invalid.settings.show_dock_tag);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn compact_toolbar_style_defaults_to_docked_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-compact-toolbar-style-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    let style = |text: &str| parse(text).unwrap().settings.compact_toolbar_style;
    assert_eq!(style(""), CompactToolbarStyle::Docked);
    for expected in [CompactToolbarStyle::Floating, CompactToolbarStyle::Docked] {
        write_change(&path, &SettingsChange::CompactToolbarStyle(expected)).unwrap();
        assert_eq!(style(&fs::read_to_string(&path).unwrap()), expected);
    }
    let invalid = parse("[appearance]\ncompact_toolbar_style = 'glass'").unwrap();
    assert_eq!(
        invalid.settings.compact_toolbar_style,
        CompactToolbarStyle::Docked
    );
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn page_style_defaults_to_card_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-page-style-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert_eq!(parse("").unwrap().settings.page_style, PageStyle::Card);
    for style in [PageStyle::EdgeToEdge, PageStyle::Card] {
        write_change(&path, &SettingsChange::PageStyle(style)).unwrap();
        assert_eq!(
            parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .settings
                .page_style,
            style
        );
    }
    let invalid = parse("[appearance]\npage_style = 'floating'").unwrap();
    assert_eq!(invalid.settings.page_style, PageStyle::Card);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn memory_saver_defaults_to_balanced_and_round_trips() {
    use elaris_memory_saver::MemorySaver;
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-memory-saver-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert_eq!(
        parse("").unwrap().settings.memory_saver,
        MemorySaver::Balanced
    );
    for mode in MemorySaver::ALL {
        write_change(&path, &SettingsChange::MemorySaver(mode)).unwrap();
        assert_eq!(
            parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .settings
                .memory_saver,
            mode
        );
    }
    let invalid = parse("[performance]\nmemory_saver = 'eco'").unwrap();
    assert_eq!(invalid.settings.memory_saver, MemorySaver::Balanced);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn keep_awake_sites_round_trip_and_skip_what_names_no_site() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-keep-awake-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert!(parse("").unwrap().settings.keep_awake_sites.is_empty());
    let sites = vec!["mail.example.com".to_owned(), "example.org".to_owned()];
    write_change(&path, &SettingsChange::KeepAwakeSites(sites.clone())).unwrap();
    let contents = fs::read_to_string(&path).unwrap();
    assert_eq!(parse(&contents).unwrap().settings.keep_awake_sites, sites);
    assert!(
        contents.contains("reduce_motion"),
        "other settings are kept"
    );
    write_change(&path, &SettingsChange::KeepAwakeSites(Vec::new())).unwrap();
    assert!(
        parse(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .settings
            .keep_awake_sites
            .is_empty()
    );
    let mixed = parse(
        "[performance]\nnever_hibernate = ['https://www.Example.com/a', 'not a site', 'example.com']",
    )
    .unwrap();
    assert_eq!(mixed.settings.keep_awake_sites, ["example.com"]);
    assert_eq!(mixed.issues.len(), 1);

    // The older name still reads, and saving moves it to the new one.
    fs::write(&path, "[performance]\nkeep_awake = ['example.com']\n").unwrap();
    let old = parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(old.settings.keep_awake_sites, ["example.com"]);
    write_change(&path, &SettingsChange::KeepAwakeSites(sites.clone())).unwrap();
    let contents = fs::read_to_string(&path).unwrap();
    assert!(!contents.contains("keep_awake"), "{contents}");
    assert_eq!(parse(&contents).unwrap().settings.keep_awake_sites, sites);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn saving_one_toolbar_area_keeps_comments_in_the_other() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-toolbar-comments-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("config.toml");
    fs::write(
        &path,
        "[toolbar]\nstart = [\"back\"]\nend = [\n  # history first\n  \"history\",\n  \"settings\",\n]\n",
    )
    .unwrap();
    let toolbar = Toolbar {
        start: vec![ToolbarItem::Back, ToolbarItem::Forward],
        end: vec![ToolbarItem::History, ToolbarItem::Settings],
    };
    write_change(&path, &SettingsChange::Toolbar(toolbar.clone())).unwrap();
    let contents = fs::read_to_string(&path).unwrap();
    assert!(contents.contains("# history first"), "{contents}");
    assert_eq!(parse(&contents).unwrap().settings.toolbar, toolbar);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn toolbar_round_trips_and_skips_unknown_or_repeated_buttons() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-toolbar-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert_eq!(parse("").unwrap().settings.toolbar, Toolbar::default());
    let moved = Toolbar {
        start: vec![ToolbarItem::Reload, ToolbarItem::Downloads],
        end: Vec::new(),
    };
    for toolbar in [moved, Toolbar::default()] {
        write_change(&path, &SettingsChange::Toolbar(toolbar.clone())).unwrap();
        let contents = fs::read_to_string(&path).unwrap();
        assert_eq!(parse(&contents).unwrap().settings.toolbar, toolbar);
    }
    let mixed = parse(
        "[toolbar]\nstart = [\"reload\", \"home\", \"reload\", \"spacer\", \"spacer\", \"back\"]\nend = [\"back\", \"spacer\", \"settings\"]\n",
    )
    .unwrap();
    assert_eq!(
        mixed.settings.toolbar,
        Toolbar {
            start: vec![ToolbarItem::Reload, ToolbarItem::Spacer, ToolbarItem::Back],
            end: vec![ToolbarItem::Spacer, ToolbarItem::Settings],
        }
    );
    assert_eq!(mixed.issues.len(), 1);
    // An area the file lists takes its buttons from the other area's defaults.
    let moved = parse("[toolbar]\nend = [\"back\", \"settings\"]\n").unwrap();
    assert_eq!(
        moved.settings.toolbar,
        Toolbar {
            start: vec![
                ToolbarItem::SidebarToggle,
                ToolbarItem::Spacer,
                ToolbarItem::Forward,
                ToolbarItem::Reload
            ],
            end: vec![ToolbarItem::Back, ToolbarItem::Settings],
        }
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_button_moved_elsewhere_mid_drag_never_repeats() {
    use ToolbarArea::{End, Start};
    use ToolbarItem::{Back, Forward, Settings, Spacer};
    let changed = Toolbar {
        start: vec![Forward],
        end: vec![Settings, Back],
    };
    let stale = Some((Start, 0));
    let mut toolbar = changed.clone();
    toolbar.place(Back, stale, (Start, 1));
    assert_eq!(toolbar.start, [Forward, Back]);
    assert_eq!(toolbar.end, [Settings]);
    let mut toolbar = changed.clone();
    toolbar.remove(Back, stale);
    assert!(!toolbar.contains(Back));
    // A spacer that is gone from its place has nothing to move.
    let mut toolbar = changed.clone();
    toolbar.place(Spacer, stale, (End, 1));
    toolbar.remove(Spacer, stale);
    assert_eq!(toolbar, changed);
}

#[test]
fn placing_a_toolbar_button_moves_it_from_its_old_place() {
    use ToolbarArea::{End, Start};
    use ToolbarItem::{Back, Forward, History, Reload, Settings, Spacer};
    let mut toolbar = Toolbar {
        start: vec![Back, Forward, Reload],
        end: vec![Spacer, Settings],
    };
    // Back moves after Reload: index 3 counts Back's old place.
    toolbar.place(Back, Some((Start, 0)), (Start, 3));
    assert_eq!(toolbar.start, [Forward, Reload, Back]);
    toolbar.place(Settings, Some((End, 1)), (Start, 0));
    assert_eq!(toolbar.start[0], Settings);
    assert_eq!(toolbar.end, [Spacer]);
    // From the workbench, a button already placed moves from where it sits.
    toolbar.place(History, None, (End, usize::MAX));
    toolbar.place(History, None, (End, 0));
    assert_eq!(toolbar.end, [History, Spacer]);
    toolbar.remove(History, None);
    assert!(!toolbar.contains(History));
}

#[test]
fn spacers_repeat_but_merge_side_by_side() {
    use ToolbarArea::{End, Start};
    use ToolbarItem::{Back, Forward, Reload, Settings, Spacer};
    let mut toolbar = Toolbar {
        start: vec![Back, Forward, Reload],
        end: vec![Settings],
    };
    // Each spacer from the workbench is a new one.
    toolbar.place(Spacer, None, (Start, 1));
    toolbar.place(Spacer, None, (Start, 3));
    assert_eq!(toolbar.start, [Back, Spacer, Forward, Spacer, Reload]);
    // One dropped beside another merges into it.
    toolbar.place(Spacer, None, (Start, 2));
    assert_eq!(toolbar.start, [Back, Spacer, Forward, Spacer, Reload]);
    // A dragged spacer moves by its place, and only that one moves.
    toolbar.place(Spacer, Some((Start, 3)), (End, 0));
    assert_eq!(toolbar.start, [Back, Spacer, Forward, Reload]);
    assert_eq!(toolbar.end, [Spacer, Settings]);
    // Taking away what sat between two spacers merges them.
    toolbar.place(Spacer, None, (Start, 3));
    assert_eq!(toolbar.start, [Back, Spacer, Forward, Spacer, Reload]);
    toolbar.remove(Forward, None);
    assert_eq!(toolbar.start, [Back, Spacer, Reload]);
    toolbar.remove(Spacer, Some((Start, 1)));
    assert_eq!(toolbar.start, [Back, Reload]);
}

#[test]
fn sidebar_width_and_collapsed_round_trip() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-sidebar-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    let defaults = parse("").unwrap().settings;
    assert_eq!(defaults.sidebar_width, None);
    assert!(!defaults.sidebar_collapsed);
    assert!(defaults.show_feedback_bar);
    write_change(&path, &SettingsChange::SidebarWidth(312)).unwrap();
    write_change(&path, &SettingsChange::SidebarCollapsed(true)).unwrap();
    write_change(&path, &SettingsChange::ShowFeedbackBar(false)).unwrap();
    let settings = parse(&fs::read_to_string(&path).unwrap()).unwrap().settings;
    assert_eq!(settings.sidebar_width, Some(312));
    assert!(settings.sidebar_collapsed);
    assert!(!settings.show_feedback_bar);
    let legacy = parse("[appearance]\nfeedback_bar_dismissed = true").unwrap();
    assert!(legacy.settings.show_feedback_bar);
    let invalid = parse("[appearance]\nsidebar_width = -4").unwrap();
    assert_eq!(invalid.settings.sidebar_width, None);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn archive_interval_and_ordered_link_rules_round_trip() {
    let directory = std::env::temp_dir().join(format!("elaris-routes-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("config.toml");
    let routes = vec![
        ("github.com".into(), "Work".into()),
        ("*".into(), String::new()),
    ];
    write_change(&path, &SettingsChange::ArchiveHours(72)).unwrap();
    write_change(&path, &SettingsChange::LinkRoutes(routes.clone())).unwrap();
    let result = parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(result.issues.is_empty(), "{:?}", result.issues);
    assert_eq!(result.settings.archive_hours, 72);
    assert_eq!(result.settings.link_routes, routes);
    assert_eq!(
        parse("[tabs]\narchive_hours = -1")
            .unwrap()
            .settings
            .archive_hours,
        0
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn pinned_tab_settings_default_like_zen_and_round_trip() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-pinned-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    let defaults = parse(DEFAULT_CONFIG).unwrap();
    assert!(defaults.issues.is_empty(), "{:?}", defaults.issues);
    assert_eq!(defaults.settings, Settings::default());
    assert_eq!(
        defaults.settings.pinned_close,
        PinnedClose::ResetSleepSwitch
    );
    assert!(!defaults.settings.pinned_restore_home);
    assert!(defaults.settings.pinned_other_sites_in_new_tab);
    for close in PinnedClose::ALL {
        write_change(&path, &SettingsChange::PinnedClose(close)).unwrap();
        let settings = parse(&fs::read_to_string(&path).unwrap()).unwrap().settings;
        assert_eq!(settings.pinned_close, close);
    }
    write_change(&path, &SettingsChange::PinnedRestoreHome(true)).unwrap();
    write_change(&path, &SettingsChange::PinnedOtherSitesInNewTab(false)).unwrap();
    let settings = parse(&fs::read_to_string(&path).unwrap()).unwrap().settings;
    assert!(settings.pinned_restore_home);
    assert!(!settings.pinned_other_sites_in_new_tab);
    let invalid = parse("[pinned_tabs]\nclose = 'archive'").unwrap();
    assert_eq!(invalid.settings.pinned_close, PinnedClose::ResetSleepSwitch);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn profile_switching_defaults_to_same_window_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-profile-switch-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert!(!parse("").unwrap().settings.close_previous_window);
    assert!(
        !parse(DEFAULT_CONFIG)
            .unwrap()
            .settings
            .close_previous_window
    );
    for close in [true, false] {
        write_change(&path, &SettingsChange::ClosePreviousWindow(close)).unwrap();
        let parsed = parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(parsed.issues.is_empty());
        assert_eq!(parsed.settings.close_previous_window, close);
    }
    assert_eq!(
        parse(DEFAULT_CONFIG).unwrap().settings.profile_switch_mode,
        ProfileSwitchMode::SameWindow
    );
    write_change(
        &path,
        &SettingsChange::ProfileSwitchMode(ProfileSwitchMode::NewWindow),
    )
    .unwrap();
    assert_eq!(
        parse(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .settings
            .profile_switch_mode,
        ProfileSwitchMode::NewWindow
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn new_tab_position_defaults_to_bottom_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-new-tab-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert_eq!(
        parse("").unwrap().settings.new_tab_position,
        NewTabPosition::Bottom
    );
    for position in [
        NewTabPosition::Bottom,
        NewTabPosition::Top,
        NewTabPosition::None,
    ] {
        write_change(&path, &SettingsChange::NewTabPosition(position)).unwrap();
        assert_eq!(
            parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .settings
                .new_tab_position,
            position
        );
    }
    let invalid = parse("[appearance]\nnew_tab_position = 'middle'").unwrap();
    assert_eq!(invalid.settings.new_tab_position, NewTabPosition::Bottom);
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn split_all_titles_default_to_on_and_round_trip() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-split-titles-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert!(parse("").unwrap().settings.split_all_titles);
    for enabled in [false, true] {
        write_change(&path, &SettingsChange::SplitAllTitles(enabled)).unwrap();
        let loaded = parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.settings.split_all_titles, enabled);
        assert!(loaded.issues.is_empty());
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn split_view_limit_defaults_to_two_and_config_allows_higher_values() {
    assert_eq!(parse("").unwrap().settings.split_view_limit, 2);
    let loaded = parse("[split_view]\nmax_panes = 8").unwrap();
    assert_eq!(loaded.settings.split_view_limit, 8);
    assert!(loaded.issues.is_empty());

    let invalid = parse("[split_view]\nmax_panes = 1").unwrap();
    assert_eq!(invalid.settings.split_view_limit, 2);
    assert_eq!(invalid.issues.len(), 1);
}

#[test]
fn parses_defaults_and_known_settings() {
    let defaults = parse("").expect("empty TOML uses defaults");
    assert_eq!(defaults.settings, Settings::default());
    assert!(defaults.issues.is_empty());

    let config = parse(
        "[appearance]\ntheme = \"dark\"\n[search]\nengine = \"brave\"\n[downloads]\ndirectory = \"/tmp/files\"\n[startup]\nmode = \"blank\"\n",
    )
    .expect("valid config parses");
    assert!(config.issues.is_empty());
    assert_eq!(config.settings.search_engine, SearchEngine::Brave);
    assert_eq!(
        config.settings.download_directory,
        DownloadDirectory::Custom(PathBuf::from("/tmp/files"))
    );
    assert_eq!(config.settings.startup, StartupMode::BlankWindow);
}

#[test]
fn custom_search_engines_load_in_order_and_can_be_selected() {
    let config = parse(
        "[search]\nengine = \"kagi\"\n\n[search.engines.kagi]\nname = \"Kagi\"\nurl = \"https://kagi.com/search?q=%s\"\n\n[search.engines.docs]\nurl = \"https://docs.rs/releases/search?query=%s\"\n\n[search.engines.bad]\nurl = \"https://example.com/\"\n",
    )
    .expect("valid config parses");
    let settings = &config.settings;
    assert_eq!(settings.search_engine, SearchEngine::Custom(0));
    assert_eq!(
        settings.search_engine_label(SearchEngine::Custom(1)),
        "docs"
    );
    assert_eq!(settings.custom_search_engines.len(), 2);
    assert_eq!(
        settings.search_url("x y"),
        "https://kagi.com/search?q=x%20y"
    );
    assert_eq!(config.issues.len(), 1);
    assert!(config.issues[0].contains("\"bad\""));
}

#[test]
fn search_keywords_load_and_report_conflicts() {
    let plain = parse("[search.engines.kagi]\nurl = \"https://kagi.com/?q=%s\"\n").unwrap();
    assert!(plain.issues.is_empty(), "{:?}", plain.issues);
    assert_eq!(plain.settings.custom_search_engines[0].keyword(), None);
    assert_eq!(
        plain.settings.engine_for_keyword("@ddg"),
        Some(SearchEngine::DuckDuckGo)
    );

    let config = parse(
        "[search.engines.kagi]\nurl = \"https://kagi.com/?q=%s\"\nkeyword = \"@G\"\n\
         [search.engines.docs]\nurl = \"https://docs.rs/?q=%s\"\nkeyword = \"@g\"\n\
         [search.engines.wiki]\nurl = \"https://en.wikipedia.org/?search=%s\"\nkeyword = \"w k\"\n\
         [search.engines.maps]\nurl = \"https://maps.example/?q=%s\"\nkeyword = 3\n\
         [search.keywords]\nbing = \"\"\nbrave = \"brave\"\nkagi = \"k\"\n",
    )
    .expect("valid TOML with invalid keywords is recoverable");
    let settings = &config.settings;
    // The file may take a default keyword, and the first of two equal ones wins.
    assert_eq!(
        settings.engine_for_keyword("@g"),
        Some(SearchEngine::Custom(0))
    );
    assert_eq!(settings.search_keyword(SearchEngine::Google), None);
    assert_eq!(settings.search_keyword(SearchEngine::Bing), None);
    assert_eq!(
        settings.engine_for_keyword("brave"),
        Some(SearchEngine::Brave)
    );
    assert_eq!(settings.custom_search_engines.len(), 4);
    assert_eq!(config.issues.len(), 4, "{:?}", config.issues);
    let reported = |text: &str| config.issues.iter().any(|issue| issue.contains(text));
    assert!(reported(
        "[search.engines.docs].keyword: the keyword @g is already used by kagi"
    ));
    assert!(reported("[search.engines.wiki].keyword: the keyword can't"));
    assert!(reported("[search.engines.maps].keyword must be a string"));
    assert!(reported("[search.keywords].kagi"));
}

#[test]
fn unknown_search_engine_names_the_custom_keys_it_expected() {
    let config = parse(
        "[search]\nengine = \"kagy\"\n[search.engines.kagi]\nurl = \"https://kagi.com/?q=%s\"\n",
    )
    .expect("valid TOML with an invalid value is recoverable");
    assert_eq!(config.settings.search_engine, SearchEngine::Google);
    assert!(config.issues[0].ends_with("brave, kagi"));
}

#[test]
fn keybindings_accept_one_chord_a_list_or_nothing() {
    let config = parse(
        "[keybindings]\nnew_tab = \"mod+y\"\nzoom_in = [\"mod+=\", \"mod+plus\"]\ncopy_address = \"\"\nreload = \"cmd+r\"\nfind = 3\n",
    )
    .expect("valid TOML with invalid chords is recoverable");
    let bindings = &config.settings.keybindings;
    assert_eq!(bindings["new_tab"], [Chord::new('y', false, false)]);
    assert_eq!(bindings["zoom_in"].len(), 2);
    assert!(bindings["copy_address"].is_empty());
    assert!(!bindings.contains_key("reload"));
    assert!(!bindings.contains_key("find"));
    assert_eq!(config.issues.len(), 2);

    let old = parse("[keybindings]\nsleep_tab = \"mod+y\"\n").unwrap();
    assert_eq!(
        old.settings.keybindings["hibernate_tab"],
        [Chord::new('y', false, false)],
        "the older name still binds the action"
    );
    let both = parse("[keybindings]\nsleep_tab = \"mod+y\"\nhibernate_tab = \"mod+u\"\n").unwrap();
    assert_eq!(
        both.settings.keybindings["hibernate_tab"],
        [Chord::new('u', false, false)]
    );
    assert!(!both.settings.keybindings.contains_key("sleep_tab"));
}

#[test]
fn search_engines_and_keybindings_tables_round_trip() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-tables-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, "# mine\n[keybindings]\nfind = \"mod+j\"\n").unwrap();
    let mut settings = Settings::default();
    settings
        .add_custom_search_engine("Kagi Search", "https://kagi.com/search?q=%s", "k\"1")
        .unwrap();
    for (engine, keyword) in [(SearchEngine::Google, "@goo"), (SearchEngine::Bing, "")] {
        settings.set_search_keyword(engine, keyword).unwrap();
    }
    let mut bindings = crate::keybindings::KeyBindings::new();
    bindings.insert("new_tab".to_owned(), vec![Chord::new('k', true, false)]);
    bindings.insert("copy_address".to_owned(), Vec::new());
    bindings.insert(
        "zoom_in".to_owned(),
        vec![Chord::new('=', false, false), Chord::new('=', true, false)],
    );
    for change in [
        SettingsChange::SearchEngines(settings.custom_search_engines.clone()),
        SettingsChange::SearchKeyword("google".to_owned(), Some("@goo".to_owned())),
        SettingsChange::SearchKeyword("bing".to_owned(), None),
        SettingsChange::KeyBindings(bindings.clone()),
    ] {
        write_change(&path, &change).unwrap();
    }
    let contents = fs::read_to_string(&path).unwrap();
    assert!(contents.starts_with("# mine\n"), "{contents}");
    assert!(
        contents.contains("[search.engines.kagi-search]"),
        "{contents}"
    );
    assert!(!contents.contains("[search.engines]\n"), "{contents}");
    let loaded = parse(&contents).unwrap();
    assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
    assert_eq!(
        loaded.settings.custom_search_engines,
        settings.custom_search_engines
    );
    assert_eq!(
        loaded.settings.built_in_keywords,
        settings.built_in_keywords
    );
    assert_eq!(loaded.settings.keybindings, bindings);

    write_change(&path, &SettingsChange::SearchEngines(Vec::new())).unwrap();
    write_change(&path, &SettingsChange::KeyBindings(Default::default())).unwrap();
    let contents = fs::read_to_string(&path).unwrap();
    assert!(
        !contents.contains("engines") && !contents.contains("keybindings"),
        "{contents}"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn saving_a_search_keyword_changes_nothing_else() {
    let path = std::env::temp_dir().join(format!(
        "elaris-keywords-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let original = "[search.engines.github]\n\
        url = \"https://github.com/search?q=%s\" # code\n\
        keyword = \"gh\" # short\n\
        icon = \"cat\" # unknown\n\
        \n\
        [search.engines.docs]\n\
        url = \"https://docs.rs/?q=%s\" # crates\n\
        \n\
        # Built in\n\
        [search.keywords]\n\
        google = \"goo\" # mine\n\
        # off\n\
        bing = \"\"\n\
        later = \"x\" # unknown\n\
        \n\
        [elaris_schema]\n\
        config_version = 1\n";
    fs::write(&path, original).unwrap();
    let save = |engine: &str, keyword: Option<&str>| {
        let change = SettingsChange::SearchKeyword(engine.to_owned(), keyword.map(str::to_owned));
        write_change(&path, &change)
    };
    let contents = || fs::read_to_string(&path).unwrap();

    save("github", Some("hub")).unwrap();
    save("google", Some("g")).unwrap();
    let mut expected = original
        .replace("\"gh\"", "\"hub\"")
        .replace("\"goo\"", "\"g\"");
    assert_eq!(contents(), expected);

    save("github", None).unwrap();
    save("google", None).unwrap();
    expected = expected
        .replace("keyword = \"hub\" # short\n", "")
        .replace("\"g\"", "\"\"");
    assert_eq!(contents(), expected);

    // An engine removed from the file meanwhile does not come back as half a table.
    assert!(save("gone", Some("x")).is_err());
    assert_eq!(contents(), expected);
    fs::remove_file(path).unwrap();
}

#[test]
fn invalid_values_fall_back_with_key_specific_messages() {
    let config = parse(
        "[appearance]\ntheme = \"sepia\"\n[search]\nengine = 5\n[downloads]\ndirectory = \"relative\"\n[startup]\nmode = \"later\"\n",
    )
    .expect("valid TOML with invalid values is recoverable");
    assert_eq!(config.settings, Settings::default());
    assert_eq!(config.issues.len(), 3);
    assert!(
        config
            .issues
            .iter()
            .any(|issue| issue.contains("[search].engine"))
    );
    assert!(
        config
            .issues
            .iter()
            .any(|issue| issue.contains("[downloads].directory"))
    );
}

#[test]
fn malformed_toml_is_an_error_and_not_a_default_file() {
    assert!(parse("[appearance\ntheme = \"dark\"").is_err());
}

#[test]
fn autoplay_default_and_site_exceptions_round_trip() {
    let path = std::env::temp_dir().join(format!(
        "elaris-autoplay-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    write_change(&path, &SettingsChange::Autoplay(AutoplayPolicy::Block))
        .expect("save the autoplay default");
    write_autoplay(&path, "https://Example.com/", Some(AutoplayPolicy::Allow))
        .expect("save a site autoplay exception");
    let loaded = load_or_create(&path).expect("load autoplay settings");
    assert_eq!(loaded.settings.autoplay, AutoplayPolicy::Block);
    assert_eq!(
        loaded.permissions.autoplay("https://example.com"),
        Some(AutoplayPolicy::Allow)
    );
    assert!(loaded.issues.is_empty());
    write_autoplay(&path, "https://example.com", None).expect("remove the exception");
    let loaded = load_or_create(&path).expect("load cleared autoplay exception");
    assert_eq!(loaded.permissions, PermissionStore::default());
    fs::remove_file(path).expect("remove autoplay test config");
}

#[test]
fn content_blocking_defaults_to_on_and_round_trips_its_lists() {
    let path = std::env::temp_dir().join(format!(
        "elaris-content-blocking-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let loaded = load_or_create(&path).expect("create the default configuration");
    assert_eq!(
        loaded.settings.content_blocking,
        crate::settings::ContentBlocking::default()
    );
    assert!(loaded.settings.content_blocking.enabled);

    write_change(&path, &SettingsChange::ContentBlocking(false)).expect("turn blocking off");
    write_change(
        &path,
        &SettingsChange::ContentBlockingList(ContentBlockList::EasyPrivacy, false),
    )
    .expect("turn EasyPrivacy off");
    write_change(
        &path,
        &SettingsChange::ContentBlockingList(ContentBlockList::Annoyances, true),
    )
    .expect("turn Annoyances on");
    let custom_filters = "||ads.example^\n@@||sponsor.example##.ad";
    write_change(
        &path,
        &SettingsChange::ContentBlockingCustomFilters(custom_filters.to_owned()),
    )
    .expect("save custom filters");
    let loaded = load_or_create(&path).expect("load content blocking settings");
    assert!(!loaded.settings.content_blocking.enabled);
    assert_eq!(
        loaded.settings.content_blocking.lists,
        std::collections::BTreeSet::from([
            ContentBlockList::EasyList,
            ContentBlockList::Annoyances
        ])
    );
    assert_eq!(
        loaded.settings.content_blocking.custom_filters,
        custom_filters
    );
    assert!(loaded.issues.is_empty());
    fs::remove_file(path).expect("remove content blocking test config");
}

#[test]
fn site_permissions_round_trip_and_ask_removes_the_last_site_entry() {
    let path = std::env::temp_dir().join(format!(
        "elaris-permissions-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    write_permission(
        &path,
        "HTTPS://Example.com:443/path",
        PermissionKind::Camera,
        PermissionState::Allow,
    )
    .expect("save an HTTPS permission override");
    let loaded = load_or_create(&path).expect("load saved permission override");
    assert_eq!(
        loaded
            .permissions
            .state("https://example.com", PermissionKind::Camera),
        PermissionState::Allow
    );
    write_permission(
        &path,
        "https://example.com",
        PermissionKind::Camera,
        PermissionState::Ask,
    )
    .expect("remove the permission override");
    let loaded = load_or_create(&path).expect("load cleared permission overrides");
    assert_eq!(loaded.permissions, PermissionStore::default());
    fs::remove_file(path).expect("remove permission test config");
}

#[test]
fn permission_defaults_block_kinds_and_keep_site_exceptions() {
    let load = parse(
        "[permission_defaults]\nlocation = \"ask\"\nnotifications = \"block\"\ncamera = \"block\"\n\
         [permissions.\"https://example.com\"]\nnotifications = \"allow\"\n",
    )
    .expect("parse permission defaults");
    assert!(
        load.permissions
            .default_blocked(PermissionKind::Notifications)
    );
    assert!(!load.permissions.default_blocked(PermissionKind::Location));
    assert!(!load.permissions.default_blocked(PermissionKind::Camera));
    assert_eq!(
        load.permissions
            .state("https://example.com", PermissionKind::Notifications),
        PermissionState::Allow
    );
    assert_eq!(load.issues.len(), 1);
}

#[test]
fn internal_pages_cannot_be_persisted_as_site_permissions() {
    let path = std::env::temp_dir().join(format!(
        "elaris-internal-permissions-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    assert!(
        write_permission(
            &path,
            "elaris://settings",
            PermissionKind::Camera,
            PermissionState::Allow,
        )
        .is_err()
    );
    assert!(!path.exists());
}

#[test]
fn loading_a_missing_file_creates_the_readable_default_configuration() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-default-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let config = load_or_create(&path).expect("generate a default config");
    assert_eq!(config.settings, Settings::default());
    assert!(path.exists());
    assert!(
        fs::read_to_string(&path)
            .expect("read generated config")
            .contains("engine = \"google\"")
    );
    fs::remove_file(path).expect("remove generated config");
}

#[test]
fn one_setting_write_preserves_comments_and_unknown_keys() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-preserve-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(
        &path,
        "# keep this note\n[appearance]\n# keep this theme comment\ntheme = \"system\" # inline note\ncustom = \"kept\"\n",
    )
    .expect("write test config");
    write_change(&path, &SettingsChange::AccentColor(AccentColor::Purple))
        .expect("update a single setting");
    let contents = fs::read_to_string(&path).expect("read updated config");
    assert!(contents.contains("# keep this note"));
    assert!(contents.contains("# keep this theme comment"));
    assert!(contents.contains("# inline note"));
    assert!(contents.contains("custom = \"kept\""));
    assert!(contents.contains("theme = \"system\""));
    fs::remove_file(path).expect("remove test config");
}

#[test]
fn every_setting_change_round_trips_through_the_shared_model() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-round-trip-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, DEFAULT_CONFIG).expect("write initial config");
    for change in [
        SettingsChange::PageZoom(125),
        SettingsChange::AccentColor(AccentColor::Pink),
        SettingsChange::SearchEngine("brave".to_owned()),
        SettingsChange::DownloadDirectory(DownloadDirectory::Custom(PathBuf::from(
            "/tmp/elaris-downloads",
        ))),
        SettingsChange::HideIdleDownloadsButton(true),
        SettingsChange::Startup(StartupMode::BlankWindow),
    ] {
        write_change(&path, &change).expect("persist one setting");
    }

    let loaded = load_or_create(&path).expect("reload changed config");
    assert_eq!(loaded.settings.page_zoom, 125);
    assert_eq!(loaded.settings.accent_color, AccentColor::Pink);
    assert_eq!(loaded.settings.search_engine, SearchEngine::Brave);
    assert_eq!(
        loaded.settings.download_directory,
        DownloadDirectory::Custom(PathBuf::from("/tmp/elaris-downloads"))
    );
    assert!(loaded.settings.hide_idle_downloads_button);
    assert_eq!(loaded.settings.startup, StartupMode::BlankWindow);
    fs::remove_file(path).expect("remove round-trip config");
}

#[test]
fn site_zoom_round_trips_and_reset_leaves_other_entries_intact() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-site-zoom-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(
        &path,
        "[pages]\nzoom = 125\n[site_zoom]\n'http://other.test' = 90 # keep\n",
    )
    .unwrap();
    let origin = "https://example.test".to_owned();
    write_change(&path, &SettingsChange::SiteZoom(origin.clone(), Some(140))).unwrap();
    let loaded = load_or_create(&path).unwrap();
    assert!(loaded.issues.is_empty());
    assert_eq!(loaded.settings.page_zoom, 125);
    assert_eq!(loaded.settings.site_zoom[&origin], 140);

    write_change(&path, &SettingsChange::SiteZoom(origin.clone(), None)).unwrap();
    let contents = fs::read_to_string(&path).unwrap();
    assert!(contents.contains("# keep"));
    let loaded = parse(&contents).unwrap();
    assert!(!loaded.settings.site_zoom.contains_key(&origin));
    assert_eq!(loaded.settings.site_zoom["http://other.test"], 90);
    fs::remove_file(path).unwrap();
}

#[test]
fn site_zoom_rejects_invalid_entries_without_discarding_valid_ones() {
    let loaded = parse(
        "[site_zoom]\n'https://example.test' = 120\n'https://example.test/path' = 75\n'http://other.test' = 501\n",
    )
    .unwrap();
    assert_eq!(loaded.settings.site_zoom.len(), 1);
    assert_eq!(loaded.settings.site_zoom["https://example.test"], 120);
    assert_eq!(loaded.issues.len(), 2);
}

#[test]
fn site_force_dark_round_trips_and_follow_global_removes_only_that_host() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-site-force-dark-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, "[site_force_dark]\n'other.test' = \"off\" # keep\n").unwrap();

    write_change(
        &path,
        &SettingsChange::SiteForceDark("example.test".to_owned(), SiteForceDark::ForceOn),
    )
    .unwrap();
    let loaded = load_or_create(&path).unwrap();
    assert!(loaded.issues.is_empty());
    assert_eq!(
        loaded.settings.site_force_dark["example.test"],
        SiteForceDark::ForceOn
    );
    assert_eq!(
        loaded.settings.site_force_dark["other.test"],
        SiteForceDark::ForceOff
    );

    write_change(
        &path,
        &SettingsChange::SiteForceDark("example.test".to_owned(), SiteForceDark::FollowGlobal),
    )
    .unwrap();
    let contents = fs::read_to_string(&path).unwrap();
    assert!(contents.contains("# keep"));
    let loaded = parse(&contents).unwrap();
    assert!(!loaded.settings.site_force_dark.contains_key("example.test"));
    assert_eq!(
        loaded.settings.site_force_dark["other.test"],
        SiteForceDark::ForceOff
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn site_force_dark_rejects_noncanonical_hosts_and_values() {
    let loaded = parse(
        "[site_force_dark]\n'Example.test' = \"on\"\n'example.test/path' = \"off\"\n'other.test' = true\n",
    )
    .unwrap();
    assert!(loaded.settings.site_force_dark.is_empty());
    assert_eq!(loaded.issues.len(), 3);
}

#[test]
fn glass_style_and_grain_default_round_trip_and_reject_bad_values() {
    let defaults = parse("").unwrap().settings;
    assert_eq!(defaults.glass_style, GlassStyle::Frosted);
    assert_eq!(defaults.tint_opacity, 20);
    assert!(!defaults.grain_enabled);
    assert_eq!(defaults.grain, 40);

    let path = std::env::temp_dir().join(format!(
        "elaris-config-glass-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, DEFAULT_CONFIG).expect("write initial config");
    write_change(&path, &SettingsChange::GlassStyle(GlassStyle::Liquid)).unwrap();
    write_change(&path, &SettingsChange::GrainEnabled(true)).unwrap();
    write_change(&path, &SettingsChange::Grain(60)).unwrap();
    let loaded = load_or_create(&path).expect("reload changed config");
    assert_eq!(loaded.settings.glass_style, GlassStyle::Liquid);
    assert!(loaded.settings.grain_enabled);
    assert_eq!(loaded.settings.grain, 60);
    fs::remove_file(path).expect("remove glass config");

    let invalid = parse("[appearance]\nglass_style = 'clear'\ngrain = 101").unwrap();
    assert_eq!(invalid.settings.glass_style, GlassStyle::Frosted);
    assert_eq!(invalid.settings.grain, 40);
    assert_eq!(invalid.issues.len(), 2);
}

#[test]
fn background_color_round_trips_and_rejects_bad_values() {
    let defaults = parse("").unwrap().settings;
    assert_eq!(defaults.background_color, None);
    assert_eq!(defaults.background_opacity, 85);

    let path = std::env::temp_dir().join(format!(
        "elaris-config-background-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, DEFAULT_CONFIG).expect("write initial config");
    let color = BackgroundColor::from_hex("#3355cc");
    write_change(&path, &SettingsChange::BackgroundColor(color)).unwrap();
    write_change(&path, &SettingsChange::BackgroundOpacity(40)).unwrap();
    let loaded = load_or_create(&path).expect("reload changed config");
    assert_eq!(loaded.settings.background_color, color);
    assert_eq!(loaded.settings.background_opacity, 40);
    write_change(&path, &SettingsChange::BackgroundColor(None)).unwrap();
    let reset = load_or_create(&path).expect("reload reset config");
    assert_eq!(reset.settings.background_color, None);
    fs::remove_file(path).expect("remove background config");

    let invalid =
        parse("[appearance]\nbackground_color = 'blue'\nbackground_opacity = 101").unwrap();
    assert_eq!(invalid.settings.background_color, None);
    assert_eq!(invalid.settings.background_opacity, 85);
    assert_eq!(invalid.issues.len(), 2);
}

#[test]
fn a_malformed_file_is_never_overwritten() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-malformed-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, "[appearance\nthis is broken").expect("write malformed config");
    assert!(write_change(&path, &SettingsChange::AccentColor(AccentColor::Pink)).is_err());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[appearance\nthis is broken"
    );
    fs::remove_file(path).expect("remove malformed config");
}

#[test]
fn atomic_config_replacement_leaves_no_temporary_files() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-atomic-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    fs::create_dir_all(&directory).expect("create temporary config directory");
    fs::write(&path, DEFAULT_CONFIG).expect("write initial config");
    write_change(&path, &SettingsChange::Startup(StartupMode::BlankWindow))
        .expect("atomically replace config");
    assert!(
        fs::read_to_string(path)
            .expect("read replaced config")
            .contains("mode = \"blank\"")
    );
    assert_eq!(
        fs::read_dir(&directory)
            .expect("list config directory")
            .count(),
        1
    );
    fs::remove_dir_all(directory).expect("remove temporary config directory");
}

#[test]
fn force_dark_defaults_to_off_and_round_trips() {
    let path = std::env::temp_dir().join(format!(
        "elaris-force-dark-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let loaded = load_or_create(&path).expect("create the default configuration");
    assert!(!loaded.settings.force_dark);

    write_change(&path, &SettingsChange::ForceDark(true)).expect("turn force dark on");
    let loaded = load_or_create(&path).expect("load force dark");
    assert!(loaded.settings.force_dark);
    assert!(loaded.issues.is_empty());
    let _ = std::fs::remove_file(path);
}

#[test]
fn reset_restores_defaults_but_keeps_permissions_engines_and_custom_filters() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-reset-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(
        &path,
        "[appearance]\nglass_style = \"liquid\"\n[search]\nengine = \"kagi\"\n\
         [search.engines.kagi]\nname = \"Kagi\"\nurl = \"https://kagi.com/?q=%s\"\nkeyword = \"k\"\n\
         [search.keywords]\ngoogle = \"\"\n\
         [content_blocking]\ncustom_filters = \"||ads.example^\"\n\
         [permissions.\"https://example.com\"]\ncamera = \"allow\"\n",
    )
    .expect("write customised config");
    reset_settings(&path).expect("reset settings");
    let loaded = load_or_create(&path).expect("load reset config");
    assert_eq!(loaded.settings.glass_style, GlassStyle::Frosted);
    assert_eq!(loaded.settings.search_engine, SearchEngine::Google);
    assert_eq!(loaded.settings.custom_search_engines.len(), 1);
    assert_eq!(
        loaded.settings.custom_search_engines[0].keyword(),
        Some("k")
    );
    assert!(loaded.settings.built_in_keywords.is_empty());
    assert_eq!(
        loaded.settings.content_blocking.custom_filters,
        "||ads.example^"
    );
    assert_eq!(
        loaded
            .permissions
            .state("https://example.com", PermissionKind::Camera),
        PermissionState::Allow
    );
    fs::remove_file(path).expect("remove reset config");
}

#[test]
fn quit_cleanup_is_opt_in_and_categories_round_trip() {
    use crate::settings::BrowsingDataKind;

    let path = std::env::temp_dir().join(format!(
        "elaris-config-quit-cleanup-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    assert!(parse("").unwrap().settings.clear_on_quit.is_empty());
    let kinds = [BrowsingDataKind::History, BrowsingDataKind::SiteData].into();
    write_change(&path, &SettingsChange::ClearOnQuit(kinds)).unwrap();
    assert_eq!(
        load_or_create(&path).unwrap().settings.clear_on_quit,
        [BrowsingDataKind::History, BrowsingDataKind::SiteData].into()
    );
    let invalid = parse("[privacy]\nclear_on_quit = ['cache', 'unknown']").unwrap();
    assert!(invalid.settings.clear_on_quit.is_empty());
    assert_eq!(invalid.issues.len(), 1);
    fs::remove_file(path).unwrap();
}

#[test]
fn update_preferences_have_independent_defaults_and_round_trip() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-updates-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    write_change(
        &path,
        &SettingsChange::AutomaticUpdate {
            checks: true,
            enabled: false,
        },
    )
    .unwrap();
    let first = load_or_create(&path).unwrap().settings;
    assert!(!first.automatic_update_checks);
    assert!(first.automatic_update_downloads);
    write_change(
        &path,
        &SettingsChange::AutomaticUpdate {
            checks: false,
            enabled: false,
        },
    )
    .unwrap();
    let second = load_or_create(&path).unwrap().settings;
    assert!(!second.automatic_update_checks);
    assert!(!second.automatic_update_downloads);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn asking_before_deleting_a_folder_defaults_on_and_round_trips() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-folder-delete-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert!(
        load_or_create(&path)
            .unwrap()
            .settings
            .confirm_folder_delete
    );
    write_change(&path, &SettingsChange::ConfirmFolderDelete(false)).unwrap();
    assert!(
        !load_or_create(&path)
            .unwrap()
            .settings
            .confirm_folder_delete
    );
    write_change(&path, &SettingsChange::ConfirmFolderDelete(true)).unwrap();
    assert!(
        load_or_create(&path)
            .unwrap()
            .settings
            .confirm_folder_delete
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn legacy_config_is_only_upgraded_when_saved() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-migrate-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("config.toml");
    let original =
        "# my settings\n[general]\nconfirm_quit = false # my choice\n[extra]\ncustom = 'keep'\n";
    fs::write(&path, original).unwrap();
    let before = load_or_create(&path).unwrap();
    assert!(!before.settings.confirm_quit);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    write_change(&path, &SettingsChange::ConfirmFolderDelete(false)).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("[elaris_schema]\nconfig_version = 1"));
    for line in original.lines() {
        assert!(saved.contains(line), "missing {line:?}");
    }
    let after = load_or_create(&path).unwrap();
    assert!(!after.settings.confirm_quit);
    assert!(!after.settings.confirm_folder_delete);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn malformed_and_future_config_are_not_overwritten_even_on_reset() {
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-protect-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("config.toml");
    for original in [
        "[malformed",
        "[elaris_schema]\nconfig_version = 99\n[custom]\nkeep = true\n",
    ] {
        fs::write(&path, original).unwrap();
        assert!(load_or_create(&path).is_err());
        assert!(write_change(&path, &SettingsChange::ConfirmQuit(false)).is_err());
        assert!(
            write_autoplay(&path, "https://example.test", Some(AutoplayPolicy::Allow)).is_err()
        );
        assert!(reset_settings(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn space_heading_defaults_on_and_can_be_hidden_across_launches() {
    let path = std::env::temp_dir().join(format!(
        "elaris-config-space-heading-{}-{}.toml",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, "[appearance]\n").unwrap();
    assert!(load_or_create(&path).unwrap().settings.show_space_name);
    for visible in [false, true] {
        write_change(&path, &SettingsChange::ShowSpaceName(visible)).unwrap();
        assert_eq!(
            load_or_create(&path).unwrap().settings.show_space_name,
            visible
        );
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn pinned_extensions_round_trip_in_order_and_skip_invalid_pins() {
    use crate::pinned_extensions::{PinnedExtension, PinnedExtensions};
    let directory = std::env::temp_dir().join(format!(
        "elaris-config-pinned-extensions-{}-{}",
        std::process::id(),
        NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let path = directory.join("config.toml");
    assert!(parse("").unwrap().settings.pinned_extensions.is_empty());
    let pin = |id: &str, name: &str| PinnedExtension {
        id: id.into(),
        name: name.into(),
        address_bar: false,
    };
    for pinned in [
        PinnedExtensions::new([PinnedExtension {
            address_bar: true,
            ..pin("a", "Alpha")
        }]),
        PinnedExtensions::new([pin("b@x", "Bravo"), pin("a@x", "Alpha")]),
        PinnedExtensions::default(),
    ] {
        write_change(&path, &SettingsChange::PinnedExtensions(pinned.clone())).unwrap();
        let contents = fs::read_to_string(&path).unwrap();
        assert_eq!(parse(&contents).unwrap().settings.pinned_extensions, pinned);
    }
    let mixed = parse(
        "[extensions]\npinned = [{ id = \"a\", name = \"A\" }, { id = \"a\", name = \"Again\" }, { id = \"\", name = \"No id\" }, \"b\"]\n",
    )
    .unwrap();
    assert_eq!(
        mixed.settings.pinned_extensions,
        PinnedExtensions::new([pin("a", "A")])
    );
    assert_eq!(mixed.issues.len(), 2);
    assert_eq!(parse("[extensions]\npinned = 3\n").unwrap().issues.len(), 1);
    fs::remove_dir_all(directory).unwrap();
}
