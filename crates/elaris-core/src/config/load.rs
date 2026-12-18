// SPDX-License-Identifier: GPL-3.0-only

//! Loads `config.toml` into typed settings, collecting recoverable validation issues.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, Item};

use crate::address::{CustomSearchEngine, SearchEngine};
use crate::appearance::{AccentColor, BackgroundColor, GlassStyle};
use crate::keybindings::{Chord, KeyBindings};
use crate::permissions::{AutoplayPolicy, PermissionKind, PermissionState, PermissionStore};
use crate::settings::{
    AddressBarPosition, BrowsingDataKind, CompactToolbarStyle, ContentBlockList, DownloadDirectory,
    MAX_CUSTOM_CONTENT_BLOCKER_FILTERS_BYTES, NewTabPosition, PageStyle, PinnedClose, Settings,
    SidebarSide, SiteForceDark, StartupMode, Toolbar, ToolbarArea, ToolbarItem, WindowDecorations,
};
use elaris_memory_saver::MemorySaver;

use super::write::write_atomic;
use super::{AUTOPLAY_KEY, DEFAULT_CONFIG, editable_document};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigLoad {
    pub settings: Settings,
    pub permissions: PermissionStore,
    pub issues: Vec<String>,
}

/// Loads `config.toml`, and the `theme.toml` beside it, creating a default of either only when
/// it does not yet exist.
pub fn load_or_create(path: &Path) -> Result<ConfigLoad, String> {
    let mut load = load_config(path)?;
    let (themes, theme_issues) =
        crate::theme::file::load_or_create(&crate::theme::file::path_beside(path));
    load.settings.themes = themes;
    load.issues.extend(
        theme_issues
            .into_iter()
            .map(|issue| format!("{}: {issue}", crate::theme::file::FILE_NAME)),
    );
    Ok(load)
}

fn load_config(path: &Path) -> Result<ConfigLoad, String> {
    match fs::read_to_string(path) {
        Ok(contents) => parse(&contents),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let contents = editable_document(DEFAULT_CONFIG)?.to_string();
            write_atomic(path, contents.as_bytes()).map_err(|error| {
                format!(
                    "cannot create configuration {}: {error}",
                    crate::paths::display_path(path)
                )
            })?;
            parse(&contents)
        }
        Err(error) => Err(format!(
            "cannot read configuration {}: {error}",
            crate::paths::display_path(path)
        )),
    }
}

/// Parses valid settings independently so one invalid value does not discard other preferences.
pub fn parse(contents: &str) -> Result<ConfigLoad, String> {
    let document = editable_document(contents)?;
    let defaults = Settings::default();
    let mut settings = defaults.clone();
    let mut issues = Vec::new();

    if let Some(value) = bool_value(&document, "updates", "automatic_checks", &mut issues) {
        settings.automatic_update_checks = value;
    }
    if let Some(value) = bool_value(&document, "updates", "automatic_downloads", &mut issues) {
        settings.automatic_update_downloads = value;
    }
    if let Some(value) = bool_value(&document, "general", "confirm_quit", &mut issues) {
        settings.confirm_quit = value;
    }
    if let Some(value) = bool_value(&document, "general", "confirm_folder_delete", &mut issues) {
        settings.confirm_folder_delete = value;
    }
    if let Some(value) = bool_value(&document, "appearance", "show_space_name", &mut issues) {
        settings.show_space_name = value;
    }
    if let Some(value) = string_value(&document, "appearance", "address_bar", &mut issues) {
        if let Some(position) = AddressBarPosition::ALL
            .into_iter()
            .find(|position| position.config_key() == value)
        {
            settings.address_bar = position;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].address_bar: {value:?}; expected sidebar or toolbar"
            ));
        }
    }
    if let Some(value) = string_value(&document, "appearance", "font", &mut issues) {
        let value = value.trim();
        if !value.is_empty() {
            settings.font = value.to_owned();
        }
    }
    if let Some(value) = bool_value(&document, "appearance", "collapsed_toolbar", &mut issues) {
        settings.collapsed_toolbar = value;
    }
    if let Some(value) = string_value(&document, "appearance", "sidebar_side", &mut issues) {
        if let Some(side) = SidebarSide::ALL
            .into_iter()
            .find(|side| side.config_key() == value)
        {
            settings.sidebar_side = side;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].sidebar_side: {value:?}; expected left or right"
            ));
        }
    }
    if let Some(value) = string_value(&document, "appearance", "new_tab_position", &mut issues) {
        if let Some(position) = NewTabPosition::ALL
            .into_iter()
            .find(|position| position.config_key() == value)
        {
            settings.new_tab_position = position;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].new_tab_position: {value:?}; expected top, bottom, or none"
            ));
        }
    }
    if let Some(value) = string_value(&document, "pinned_tabs", "close", &mut issues) {
        if let Some(close) = PinnedClose::ALL
            .into_iter()
            .find(|close| close.config_key() == value)
        {
            settings.pinned_close = close;
        } else {
            issues.push(format!(
                "Invalid value for [pinned_tabs].close: {value:?}; expected reset-hibernate-switch, hibernate-switch, reset-switch, switch, reset or close"
            ));
        }
    }
    if let Some(value) = bool_value(&document, "pinned_tabs", "restore_pinned_page", &mut issues) {
        settings.pinned_restore_home = value;
    }
    if let Some(value) = bool_value(
        &document,
        "pinned_tabs",
        "other_sites_in_new_tab",
        &mut issues,
    ) {
        settings.pinned_other_sites_in_new_tab = value;
    }
    let mut start_listed = false;
    for area in [ToolbarArea::Start, ToolbarArea::End] {
        let key = area.config_key();
        let Some(item) = scalar_item(&document, "toolbar", key, &mut issues) else {
            continue;
        };
        let Some(keys) = item.as_array() else {
            issues.push(format!("[toolbar].{key} must be a list of buttons"));
            continue;
        };
        let mut items = Vec::new();
        for value in keys {
            match value.as_str().and_then(ToolbarItem::from_key) {
                Some(item) if item == ToolbarItem::Spacer || !items.contains(&item) => {
                    items.push(item);
                }
                Some(_) => {}
                None => issues.push(format!("Unknown button in [toolbar].{key}: {value}")),
            }
        }
        match area {
            ToolbarArea::Start => {
                settings.toolbar.start = items;
                start_listed = true;
            }
            ToolbarArea::End => settings.toolbar.end = items,
        }
    }
    // A button listed in both areas keeps its first place, and a listed area wins over the other
    // one's defaults. Spacers repeat, but not side by side.
    let Toolbar { start, end } = &mut settings.toolbar;
    let (kept, other) = if start_listed {
        (start, end)
    } else {
        (end, start)
    };
    other.retain(|item| *item == ToolbarItem::Spacer || !kept.contains(item));
    settings.toolbar.tidy();
    if let Some(value) = integer_value(&document, "appearance", "sidebar_width", &mut issues) {
        if let Ok(width) = u16::try_from(value) {
            settings.sidebar_width = Some(width);
        } else {
            issues.push(format!(
                "Invalid value for [appearance].sidebar_width: {value}; expected a width in points"
            ));
        }
    }
    if let Some(value) = bool_value(&document, "appearance", "sidebar_collapsed", &mut issues) {
        settings.sidebar_collapsed = value;
    }
    if let Some(value) = bool_value(
        &document,
        "appearance",
        "feedback_bar_dismissed",
        &mut issues,
    ) {
        settings.feedback_bar_dismissed = value;
    }
    if let Some(value) = string_value(&document, "appearance", "page_style", &mut issues) {
        if let Some(style) = PageStyle::ALL
            .into_iter()
            .find(|style| style.config_key() == value)
        {
            settings.page_style = style;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].page_style: {value:?}; expected card or edge_to_edge"
            ));
        }
    }
    if let Some(value) = string_value(
        &document,
        "appearance",
        "compact_toolbar_style",
        &mut issues,
    ) {
        if let Some(style) = CompactToolbarStyle::ALL
            .into_iter()
            .find(|style| style.config_key() == value)
        {
            settings.compact_toolbar_style = style;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].compact_toolbar_style: {value:?}; expected docked or floating"
            ));
        }
    }
    if let Some(value) = string_value(&document, "linux", "decorations", &mut issues) {
        if let Some(mode) = WindowDecorations::from_config_key(&value) {
            settings.window_decorations = mode;
        } else {
            issues.push(format!(
                "Invalid value for [linux].decorations: {value:?}; expected auto, system or elaris"
            ));
        }
    }
    if let Some(value) = bool_value(&document, "linux", "rune_compositor", &mut issues) {
        settings.rune_compositor = value;
    }
    if let Some(value) = bool_value(&document, "macos", "show_dock_tag", &mut issues) {
        settings.show_dock_tag = value;
    }
    if let Some(value) = bool_value(&document, "split_view", "all_titles", &mut issues) {
        settings.split_all_titles = value;
    }
    if let Some(value) = integer_value(&document, "split_view", "max_panes", &mut issues) {
        if (2..=64).contains(&value) {
            settings.split_view_limit = value as usize;
        } else {
            issues.push(format!(
                "Invalid value for [split_view].max_panes: {value}; expected 2 through 64"
            ));
        }
    }
    if let Some(value) = string_value(&document, "appearance", "accent", &mut issues) {
        settings.accent_color = AccentColor::from_config_key(&value).unwrap_or_else(|| {
            issues.push(format!(
                "Invalid value for [appearance].accent: {value:?}; expected blue, purple, pink, orange, green or gray"
            ));
            defaults.accent_color
        });
    }
    if let Some(value) = bool_value(&document, "appearance", "glass", &mut issues) {
        settings.glass_enabled = value;
    }
    if let Some(value) = integer_value(&document, "appearance", "tint_opacity", &mut issues) {
        if (0..=100).contains(&value) {
            settings.tint_opacity = value as u8;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].tint_opacity: {value}; expected 0 through 100"
            ));
        }
    }
    if let Some(value) = string_value(&document, "appearance", "background_color", &mut issues) {
        settings.background_color = if value == "default" {
            None
        } else {
            BackgroundColor::from_hex(&value).or_else(|| {
                issues.push(format!(
                    "Invalid value for [appearance].background_color: {value:?}; expected default or #rrggbb"
                ));
                defaults.background_color
            })
        };
    }
    if let Some(value) = integer_value(&document, "appearance", "background_opacity", &mut issues) {
        if (0..=100).contains(&value) {
            settings.background_opacity = value as u8;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].background_opacity: {value}; expected 0 through 100"
            ));
        }
    }
    if let Some(value) = string_value(&document, "appearance", "glass_style", &mut issues) {
        settings.glass_style = GlassStyle::from_config_key(&value).unwrap_or_else(|| {
            issues.push(format!(
                "Invalid value for [appearance].glass_style: {value:?}; expected frosted or liquid"
            ));
            defaults.glass_style
        });
    }
    if let Some(value) = bool_value(&document, "appearance", "grain_enabled", &mut issues) {
        settings.grain_enabled = value;
    }
    if let Some(value) = integer_value(&document, "appearance", "grain", &mut issues) {
        if (0..=100).contains(&value) {
            settings.grain = value as u8;
        } else {
            issues.push(format!(
                "Invalid value for [appearance].grain: {value}; expected 0 through 100"
            ));
        }
    }
    if let Some(value) = integer_value(&document, "pages", "zoom", &mut issues) {
        if (30..=500).contains(&value) {
            settings.page_zoom = value as u16;
        } else {
            issues.push(format!(
                "Invalid value for [pages].zoom: {value}; expected 30 through 500"
            ));
        }
    }
    if let Some(item) = document.get("site_zoom") {
        if let Some(table) = item.as_table() {
            for (origin, value) in table.iter() {
                match (PermissionStore::origin(origin), value.as_integer()) {
                    (Some(canonical), Some(value))
                        if canonical == origin && (30..=500).contains(&value) =>
                    {
                        settings.site_zoom.insert(canonical, value as u16);
                    }
                    _ => issues.push(format!(
                        "Invalid [site_zoom] entry {origin:?}; expected a canonical HTTP(S) origin and a percentage from 30 to 500"
                    )),
                }
            }
        } else {
            issues.push("[site_zoom] must be a TOML table".to_owned());
        }
    }
    if let Some(item) = document.get("site_force_dark") {
        if let Some(table) = item.as_table() {
            for (host, value) in table.iter() {
                let candidate = format!("https://{host}");
                match (
                    PermissionStore::host(&candidate),
                    value.as_str().and_then(SiteForceDark::from_key),
                ) {
                    (Some(canonical), Some(choice)) if canonical == host => {
                        settings.site_force_dark.insert(host.to_owned(), choice);
                    }
                    _ => issues.push(format!(
                        "Invalid [site_force_dark] entry {host:?}; expected a canonical host and on or off"
                    )),
                }
            }
        } else {
            issues.push("[site_force_dark] must be a TOML table".to_owned());
        }
    }
    if let Some(value) = string_value(&document, "pages", "autoplay", &mut issues) {
        settings.autoplay = AutoplayPolicy::from_key(&value).unwrap_or_else(|| {
            issues.push(format!(
                "Invalid value for [pages].autoplay: {value:?}; expected allow, block-audio or block"
            ));
            defaults.autoplay
        });
    }
    if let Some(value) = bool_value(&document, "pages", "force_dark", &mut issues) {
        settings.force_dark = value;
    }
    if let Some(value) = bool_value(&document, "performance", "reduce_motion", &mut issues) {
        settings.reduce_motion = value;
    }
    if let Some(item) = scalar_item(&document, "privacy", "clear_on_quit", &mut issues) {
        if let Some(kinds) = item.as_array() {
            // An unrecognized category in a destructive preference disables it until corrected.
            let parsed = kinds
                .iter()
                .map(|kind| kind.as_str().and_then(BrowsingDataKind::from_key))
                .collect::<Option<_>>();
            if let Some(kinds) = parsed {
                settings.clear_on_quit = kinds;
            } else {
                issues.push("[privacy].clear_on_quit contains an unknown category".to_owned());
            }
        } else {
            issues.push("[privacy].clear_on_quit must be a list of categories".to_owned());
        }
    }
    // `keep_awake` is the older name for `never_hibernate`.
    let never_hibernate = ["never_hibernate", "keep_awake"]
        .into_iter()
        .find(|key| {
            document
                .get("performance")
                .and_then(|table| table.get(key))
                .is_some()
        })
        .unwrap_or("never_hibernate");
    if let Some(item) = scalar_item(&document, "performance", never_hibernate, &mut issues) {
        match item.as_array() {
            Some(sites) => {
                for site in sites {
                    match site.as_str().and_then(elaris_memory_saver::site_of) {
                        Some(site) if !settings.keep_awake_sites.contains(&site) => {
                            settings.keep_awake_sites.push(site);
                        }
                        Some(_) => {}
                        None => issues.push(format!(
                            "Invalid site in [performance].{never_hibernate}: {site}"
                        )),
                    }
                }
            }
            None => issues.push(format!(
                "[performance].{never_hibernate} must be a list of sites"
            )),
        }
    }
    if let Some(value) = string_value(&document, "performance", "memory_saver", &mut issues) {
        if let Some(mode) = MemorySaver::from_config_key(&value) {
            settings.memory_saver = mode;
        } else {
            issues.push(format!(
                "Invalid value for [performance].memory_saver: {value:?}; expected off, balanced or maximum"
            ));
        }
    }
    if let Some(value) = bool_value(&document, "content_blocking", "enabled", &mut issues) {
        settings.content_blocking.enabled = value;
    }
    for list in ContentBlockList::ALL {
        if let Some(value) = bool_value(
            &document,
            "content_blocking",
            list.config_key(),
            &mut issues,
        ) {
            if value {
                settings.content_blocking.lists.insert(list);
            } else {
                settings.content_blocking.lists.remove(&list);
            }
        }
    }
    if let Some(filters) =
        string_value(&document, "content_blocking", "custom_filters", &mut issues)
    {
        if filters.len() <= MAX_CUSTOM_CONTENT_BLOCKER_FILTERS_BYTES {
            settings.content_blocking.custom_filters = filters;
        } else {
            issues.push("[content_blocking].custom_filters must not exceed 4 MiB".to_owned());
        }
    }
    settings.custom_search_engines = parse_search_engines(&document, &mut issues);
    load_search_keywords(&document, &mut settings, &mut issues);
    if let Some(value) = string_value(&document, "search", "engine", &mut issues) {
        let custom = &settings.custom_search_engines;
        settings.search_engine =
            SearchEngine::from_config_key(&value, custom).unwrap_or_else(|| {
                let mut expected = String::from("duckduckgo, google, bing, brave");
                for engine in custom {
                    expected.push_str(", ");
                    expected.push_str(engine.key());
                }
                issues.push(format!(
                    "Invalid value for [search].engine: {value:?}; expected one of {expected}"
                ));
                defaults.search_engine
            });
    }
    if let Some(value) = string_value(&document, "downloads", "directory", &mut issues) {
        settings.download_directory = if value == "default" {
            DownloadDirectory::Default
        } else {
            match DownloadDirectory::custom(PathBuf::from(&value)) {
                Ok(directory) => directory,
                Err(error) => {
                    issues.push(format!(
                        "Invalid value for [downloads].directory: {value:?}; {error}"
                    ));
                    defaults.download_directory
                }
            }
        };
    }
    if let Some(value) = bool_value(&document, "downloads", "hide_idle_button", &mut issues) {
        settings.hide_idle_downloads_button = value;
    }
    if let Some(value) = string_value(&document, "startup", "mode", &mut issues) {
        settings.startup = match value.as_str() {
            "restore" => StartupMode::RestoreSession,
            "blank" => StartupMode::BlankWindow,
            _ => {
                issues.push(format!(
                    "Invalid value for [startup].mode: {value:?}; expected restore or blank"
                ));
                defaults.startup
            }
        };
    }

    settings.keybindings = parse_keybindings(&document, &mut issues);
    let permissions = parse_permissions(&document, &mut issues);
    Ok(ConfigLoad {
        settings,
        permissions,
        issues,
    })
}

/// Reads `[search.engines.<key>]` tables, each with a `url` holding `%s` and an optional `name`.
fn parse_search_engines(
    document: &DocumentMut,
    issues: &mut Vec<String>,
) -> Vec<CustomSearchEngine> {
    let Some(item) = document
        .get("search")
        .and_then(|search| search.get("engines"))
    else {
        return Vec::new();
    };
    let Some(engines) = item.as_table() else {
        issues.push("[search.engines] must be a TOML table".to_owned());
        return Vec::new();
    };
    let mut parsed = Vec::new();
    for (key, item) in engines {
        let Some(table) = item.as_table() else {
            issues.push(format!("[search.engines.{key}] must be a TOML table"));
            continue;
        };
        let Some(url) = table.get("url").and_then(Item::as_str) else {
            issues.push(format!("[search.engines.{key}].url must be a string"));
            continue;
        };
        let name = match table.get("name") {
            None => "",
            Some(name) => match name.as_str() {
                Some(name) => name,
                None => {
                    issues.push(format!("[search.engines.{key}].name must be a string"));
                    ""
                }
            },
        };
        match CustomSearchEngine::new(key, name, url) {
            Ok(engine) => parsed.push(engine),
            Err(error) => issues.push(format!("Ignoring search engine {key:?}: {error}")),
        }
    }
    parsed
}

/// Reads the `keyword` of each custom engine, then `[search.keywords]` for the built-in ones, where
/// `""` turns a default off. A keyword that is invalid or already taken is left out.
fn load_search_keywords(document: &DocumentMut, settings: &mut Settings, issues: &mut Vec<String>) {
    let Some(search) = document.get("search") else {
        return;
    };
    let mut found = Vec::new();
    for (index, engine) in settings.custom_search_engines.iter().enumerate() {
        let key = engine.key();
        if let Some(keyword) = search["engines"][key].get("keyword") {
            let place = format!("[search.engines.{key}].keyword");
            found.push((SearchEngine::Custom(index), place, keyword));
        }
    }
    if let Some(item) = search.get("keywords") {
        if !item.is_table() {
            issues.push("[search.keywords] must be a TOML table".to_owned());
        }
        for (key, keyword) in item.as_table().into_iter().flatten() {
            let place = format!("[search.keywords].{key}");
            match SearchEngine::from_config_key(key, &[]) {
                Some(engine) => found.push((engine, place, keyword)),
                None => issues.push(format!(
                    "Ignoring {place}: expected duckduckgo, google, bing or brave; a custom engine's keyword goes in its own table"
                )),
            }
        }
    }
    for (engine, place, keyword) in found {
        match keyword.as_str() {
            None => issues.push(format!("{place} must be a string")),
            Some(keyword) => {
                if let Err(error) = settings.load_search_keyword(engine, keyword) {
                    issues.push(format!("Ignoring {place}: {error}"));
                }
            }
        }
    }
}

/// Reads `[keybindings]`: each action takes one chord, a list of them, or `""` to remove its keys.
/// An action with any invalid chord keeps its default keys.
fn parse_keybindings(document: &DocumentMut, issues: &mut Vec<String>) -> KeyBindings {
    let mut bindings = KeyBindings::new();
    let Some(item) = document.get("keybindings") else {
        return bindings;
    };
    let Some(table) = item.as_table() else {
        issues.push("[keybindings] must be a TOML table".to_owned());
        return bindings;
    };
    for (action, value) in table {
        // `sleep_tab` is the older name for `hibernate_tab`, which wins when both are set.
        let action = match action {
            "sleep_tab" if table.contains_key("hibernate_tab") => continue,
            "sleep_tab" => "hibernate_tab",
            action => action,
        };
        let texts: Option<Vec<&str>> = match value.as_value() {
            Some(toml_edit::Value::String(text)) => Some(vec![text.value().as_str()]),
            Some(toml_edit::Value::Array(list)) => list.iter().map(|item| item.as_str()).collect(),
            _ => None,
        };
        let Some(texts) = texts else {
            issues.push(format!(
                "[keybindings].{action} must be a chord such as \"mod+t\", or a list of them"
            ));
            continue;
        };
        let chords: Result<Vec<Chord>, String> = texts
            .into_iter()
            .filter(|text| !text.trim().is_empty())
            .map(Chord::parse)
            .collect();
        match chords {
            Ok(chords) => {
                bindings.insert(action.to_owned(), chords);
            }
            Err(error) => issues.push(format!("Invalid chord for [keybindings].{action}: {error}")),
        }
    }
    bindings
}

fn parse_permissions(document: &DocumentMut, issues: &mut Vec<String>) -> PermissionStore {
    let mut store = PermissionStore::default();
    if let Some(item) = document.get("permission_defaults") {
        if let Some(table) = item.as_table() {
            for (key, value) in table {
                match (PermissionKind::from_key(key), value.as_str()) {
                    (Some(kind), Some("block")) if kind != PermissionKind::Camera => {
                        store.block_by_default(kind)
                    }
                    (Some(kind), Some("ask")) if kind != PermissionKind::Camera => {}
                    _ => issues.push(format!("Ignoring invalid permission default {key}")),
                }
            }
        } else {
            issues.push("[permission_defaults] must be a TOML table".to_owned());
        }
    }
    let Some(item) = document.get("permissions") else {
        return store;
    };
    let Some(sites) = item.as_table() else {
        issues.push("[permissions] must be a TOML table".to_owned());
        return store;
    };
    for (origin, item) in sites {
        let Some(normalized) = PermissionStore::origin(origin) else {
            issues.push(format!("Ignoring invalid permission origin {origin:?}"));
            continue;
        };
        let Some(values) = item.as_table() else {
            issues.push(format!("[permissions.{origin:?}] must be a TOML table"));
            continue;
        };
        for (name, value) in values {
            if name == AUTOPLAY_KEY {
                match value.as_str().and_then(AutoplayPolicy::from_key) {
                    Some(policy) => store.set_autoplay(&normalized, Some(policy)),
                    None => issues.push(format!(
                        "[permissions.{origin:?}].autoplay must be allow, block-audio or block"
                    )),
                }
                continue;
            }
            let Some(kind) = PermissionKind::from_key(name) else {
                issues.push(format!("Ignoring unknown permission {name:?} for {origin}"));
                continue;
            };
            match value.as_str().and_then(PermissionState::from_key) {
                Some(PermissionState::Ask) => {}
                Some(state) => store.set(&normalized, kind, state),
                None => issues.push(format!(
                    "[permissions.{origin:?}].{name} must be allow, block or ask"
                )),
            }
        }
    }
    store
}

fn string_value(
    document: &DocumentMut,
    section: &str,
    key: &str,
    issues: &mut Vec<String>,
) -> Option<String> {
    let section_item = document.get(section)?;
    let Some(table) = section_item.as_table() else {
        issues.push(format!("[{section}] must be a TOML table"));
        return None;
    };
    let item = table.get(key)?;
    match item.as_str() {
        Some(value) => Some(value.to_owned()),
        None => {
            issues.push(format!("[{section}].{key} must be a string"));
            None
        }
    }
}

fn scalar_item<'a>(
    document: &'a DocumentMut,
    section: &str,
    key: &str,
    issues: &mut Vec<String>,
) -> Option<&'a Item> {
    let section_item = document.get(section)?;
    let Some(table) = section_item.as_table() else {
        issues.push(format!("[{section}] must be a TOML table"));
        return None;
    };
    table.get(key)
}

fn bool_value(
    document: &DocumentMut,
    section: &str,
    key: &str,
    issues: &mut Vec<String>,
) -> Option<bool> {
    let item = scalar_item(document, section, key, issues)?;
    match item.as_bool() {
        Some(value) => Some(value),
        None => {
            issues.push(format!("[{section}].{key} must be a boolean"));
            None
        }
    }
}

fn integer_value(
    document: &DocumentMut,
    section: &str,
    key: &str,
    issues: &mut Vec<String>,
) -> Option<i64> {
    let item = scalar_item(document, section, key, issues)?;
    match item.as_integer() {
        Some(value) => Some(value),
        None => {
            issues.push(format!("[{section}].{key} must be an integer"));
            None
        }
    }
}
