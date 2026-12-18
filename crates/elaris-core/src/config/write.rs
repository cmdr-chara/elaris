// SPDX-License-Identifier: GPL-3.0-only

//! Saves single settings and site permissions without losing comments, then replaces the file atomically.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use toml_edit::{DocumentMut, Item, Table, Value};

use crate::address::{CustomSearchEngine, SearchEngine};
use crate::appearance::BackgroundColor;
use crate::keybindings::KeyBindings;
use crate::permissions::{AutoplayPolicy, PermissionKind, PermissionState, PermissionStore};
use crate::settings::{
    DownloadDirectory, MAX_CUSTOM_CONTENT_BLOCKER_FILTERS_BYTES, SettingsChange, StartupMode,
    ToolbarArea, ToolbarItem,
};

use super::{AUTOPLAY_KEY, DEFAULT_CONFIG, editable_document};

pub(super) static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(1);

/// Saves or removes one site's permission override while preserving other config values.
pub fn write_permission(
    path: &Path,
    origin: &str,
    kind: PermissionKind,
    state: PermissionState,
) -> Result<(), String> {
    let value = (state != PermissionState::Ask).then(|| state.key());
    write_site_setting(path, origin, kind.key(), value)
}

/// Saves or removes one site's autoplay exception while preserving other config values.
pub fn write_autoplay(
    path: &Path,
    origin: &str,
    policy: Option<AutoplayPolicy>,
) -> Result<(), String> {
    write_site_setting(path, origin, AUTOPLAY_KEY, policy.map(AutoplayPolicy::key))
}

/// Restores preferences to their defaults, keeping the user's permissions, custom search
/// providers and custom content filters, which are data rather than preferences.
pub fn reset_settings(path: &Path) -> Result<(), String> {
    let mut document = editable_document(DEFAULT_CONFIG)?;
    if let Some(previous) = read_document(path)? {
        if let Some(permissions) = previous.get("permissions") {
            document["permissions"] = permissions.clone();
        }
        if let Some(engines) = previous
            .get("search")
            .and_then(|search| search.get("engines"))
            && let Some(search) = document["search"].as_table_mut()
        {
            search.insert("engines", engines.clone());
        }
        if let Some(filters) = previous
            .get("content_blocking")
            .and_then(|blocking| blocking.get("custom_filters"))
        {
            if document.get("content_blocking").is_none() {
                document["content_blocking"] = Item::Table(Table::new());
            }
            if let Some(blocking) = document["content_blocking"].as_table_mut() {
                blocking.insert("custom_filters", filters.clone());
            }
        }
    }
    save(path, &document)
}

fn read_document(path: &Path) -> Result<Option<DocumentMut>, String> {
    match fs::read_to_string(path) {
        Ok(contents) => editable_document(&contents).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read configuration: {error}")),
    }
}

fn read_or_default_document(path: &Path) -> Result<DocumentMut, String> {
    match read_document(path)? {
        Some(document) => Ok(document),
        None => editable_document(DEFAULT_CONFIG),
    }
}

fn write_site_setting(
    path: &Path,
    origin: &str,
    key: &str,
    value: Option<&str>,
) -> Result<(), String> {
    let origin = PermissionStore::origin(origin)
        .ok_or_else(|| "website permissions require an HTTP or HTTPS origin".to_owned())?;
    let mut document = read_or_default_document(path)?;
    if document.get("permissions").is_none() {
        document["permissions"] = Item::Table(Table::new());
    }
    let sites = document["permissions"]
        .as_table_mut()
        .ok_or_else(|| "[permissions] must be a TOML table".to_owned())?;
    if let Some(value) = value {
        if sites.get(&origin).is_none() {
            sites.insert(&origin, Item::Table(Table::new()));
        }
        let site = sites
            .get_mut(&origin)
            .and_then(Item::as_table_mut)
            .ok_or_else(|| format!("[permissions.{origin:?}] must be a TOML table"))?;
        site.insert(key, Value::from(value).into());
    } else {
        if let Some(site) = sites.get_mut(&origin).and_then(Item::as_table_mut) {
            site.remove(key);
            if site.is_empty() {
                sites.remove(&origin);
            }
        }
    }
    if sites.is_empty() {
        document.as_table_mut().remove("permissions");
    }
    write_atomic(path, document.to_string().as_bytes()).map_err(|error| {
        format!(
            "cannot save configuration {}: {error}",
            crate::paths::display_path(path)
        )
    })
}

/// Updates one known setting while preserving unrelated keys, comments and formatting.
pub fn write_change(path: &Path, change: &SettingsChange) -> Result<(), String> {
    let mut document = read_or_default_document(path)?;
    if let SettingsChange::SiteForceDark(host, choice) = change {
        let candidate = format!("https://{host}");
        if PermissionStore::host(&candidate).as_deref() != Some(host.as_str()) {
            return Err("invalid site force-dark host".to_owned());
        }
        if let Some(key) = choice.key() {
            return put(path, document, "site_force_dark", host, Value::from(key));
        }
        let Some(item) = document.get_mut("site_force_dark") else {
            return Ok(());
        };
        let table = item
            .as_table_mut()
            .ok_or_else(|| "[site_force_dark] must be a TOML table".to_owned())?;
        table.remove(host);
        if table.is_empty() {
            document.as_table_mut().remove("site_force_dark");
        }
        return write_atomic(path, document.to_string().as_bytes())
            .map_err(|error| format!("cannot save site force-dark setting: {error}"));
    }
    if let SettingsChange::SiteZoom(origin, zoom) = change {
        if PermissionStore::origin(origin).as_deref() != Some(origin.as_str())
            || zoom.is_some_and(|zoom| !(30..=500).contains(&zoom))
        {
            return Err("invalid site zoom entry".to_owned());
        }
        if let Some(zoom) = zoom {
            return put(
                path,
                document,
                "site_zoom",
                origin,
                Value::from(i64::from(*zoom)),
            );
        }
        let Some(item) = document.get_mut("site_zoom") else {
            return Ok(());
        };
        let table = item
            .as_table_mut()
            .ok_or_else(|| "[site_zoom] must be a TOML table".to_owned())?;
        table.remove(origin);
        return write_atomic(path, document.to_string().as_bytes())
            .map_err(|error| format!("cannot save site zoom: {error}"));
    }
    if let SettingsChange::SearchEngines(engines) = change {
        return write_search_engines(path, document, engines);
    }
    if let SettingsChange::SearchKeyword(engine, keyword) = change {
        return write_search_keyword(path, document, engine, keyword.as_deref());
    }
    if let SettingsChange::KeyBindings(bindings) = change {
        return write_keybindings(path, document, bindings);
    }
    if let SettingsChange::AutomaticUpdate { checks, enabled } = change {
        let key = if *checks {
            "automatic_checks"
        } else {
            "automatic_downloads"
        };
        return put(path, document, "updates", key, Value::from(*enabled));
    }
    if let SettingsChange::ConfirmQuit(enabled) = change {
        return put(
            path,
            document,
            "general",
            "confirm_quit",
            Value::from(*enabled),
        );
    }
    if let SettingsChange::ClearOnQuit(kinds) = change {
        let kinds: toml_edit::Array = kinds.iter().map(|kind| kind.key()).collect();
        return put(
            path,
            document,
            "privacy",
            "clear_on_quit",
            Value::Array(kinds),
        );
    }
    if let SettingsChange::KeepAwakeSites(sites) = change {
        let sites: toml_edit::Array = sites.iter().map(String::as_str).collect();
        if let Some(table) = document.get_mut("performance").and_then(Item::as_table_mut) {
            table.remove("keep_awake");
        }
        return put(
            path,
            document,
            "performance",
            "never_hibernate",
            Value::Array(sites),
        );
    }
    if let SettingsChange::Toolbar(toolbar) = change {
        let mut document = document;
        for (key, area) in [("start", ToolbarArea::Start), ("end", ToolbarArea::End)] {
            let keys = toolbar
                .area(area)
                .iter()
                .copied()
                .map(ToolbarItem::config_key);
            // An unchanged list stays as written, comments and all.
            let unchanged = document
                .get("toolbar")
                .and_then(|table| table.get(key))
                .and_then(Item::as_array)
                .is_some_and(|saved| {
                    saved.len() == keys.len()
                        && saved
                            .iter()
                            .zip(keys.clone())
                            .all(|(old, key)| old.as_str() == Some(key))
                });
            if !unchanged {
                set(&mut document, "toolbar", key, Value::Array(keys.collect()))?;
            }
        }
        return save(path, &document);
    }
    if let SettingsChange::ContentBlockingCustomFilters(filters) = change {
        if filters.len() > MAX_CUSTOM_CONTENT_BLOCKER_FILTERS_BYTES {
            return Err("custom content filters must not exceed 4 MiB".to_owned());
        }
        return put(
            path,
            document,
            "content_blocking",
            "custom_filters",
            Value::from(filters.as_str()),
        );
    }
    let (section, key, value) = match change {
        SettingsChange::AutomaticUpdate { .. }
        | SettingsChange::ConfirmQuit(_)
        | SettingsChange::ClearOnQuit(_)
        | SettingsChange::KeepAwakeSites(_)
        | SettingsChange::Toolbar(_)
        | SettingsChange::ContentBlockingCustomFilters(_)
        | SettingsChange::SearchEngines(_)
        | SettingsChange::SearchKeyword(..)
        | SettingsChange::SiteZoom(..)
        | SettingsChange::SiteForceDark(..)
        | SettingsChange::KeyBindings(_) => unreachable!("lists and tables are saved above"),
        SettingsChange::PageZoom(value) => ("pages", "zoom", value.to_string()),
        SettingsChange::Autoplay(value) => ("pages", "autoplay", value.key().to_owned()),
        SettingsChange::AddressBar(value) => {
            ("appearance", "address_bar", value.config_key().to_owned())
        }
        SettingsChange::Font(value) => ("appearance", "font", value.clone()),
        SettingsChange::CollapsedToolbar(value) => {
            ("appearance", "collapsed_toolbar", value.to_string())
        }
        SettingsChange::SidebarSide(value) => {
            ("appearance", "sidebar_side", value.config_key().to_owned())
        }
        SettingsChange::NewTabPosition(value) => (
            "appearance",
            "new_tab_position",
            value.config_key().to_owned(),
        ),
        SettingsChange::PinnedClose(value) => {
            ("pinned_tabs", "close", value.config_key().to_owned())
        }
        SettingsChange::PinnedRestoreHome(value) => {
            ("pinned_tabs", "restore_pinned_page", value.to_string())
        }
        SettingsChange::ConfirmFolderDelete(value) => {
            ("general", "confirm_folder_delete", value.to_string())
        }
        SettingsChange::ShowSpaceName(value) => {
            ("appearance", "show_space_name", value.to_string())
        }
        SettingsChange::PinnedOtherSitesInNewTab(value) => {
            ("pinned_tabs", "other_sites_in_new_tab", value.to_string())
        }
        SettingsChange::SidebarWidth(value) => ("appearance", "sidebar_width", value.to_string()),
        SettingsChange::FeedbackBarDismissed(value) => {
            ("appearance", "feedback_bar_dismissed", value.to_string())
        }
        SettingsChange::SidebarCollapsed(value) => {
            ("appearance", "sidebar_collapsed", value.to_string())
        }
        SettingsChange::PageStyle(value) => {
            ("appearance", "page_style", value.config_key().to_owned())
        }
        SettingsChange::CompactToolbarStyle(value) => (
            "appearance",
            "compact_toolbar_style",
            value.config_key().to_owned(),
        ),
        SettingsChange::WindowDecorations(value) => {
            ("linux", "decorations", value.config_key().to_owned())
        }
        SettingsChange::RuneCompositor(value) => ("linux", "rune_compositor", value.to_string()),
        SettingsChange::ShowDockTag(value) => ("macos", "show_dock_tag", value.to_string()),
        SettingsChange::SplitAllTitles(value) => ("split_view", "all_titles", value.to_string()),
        SettingsChange::SplitViewLimit(value) => {
            ("split_view", "max_panes", (*value).clamp(2, 64).to_string())
        }
        SettingsChange::AccentColor(value) => {
            ("appearance", "accent", value.config_key().to_owned())
        }
        SettingsChange::SearchEngine(key) => ("search", "engine", key.clone()),
        SettingsChange::DownloadDirectory(value) => (
            "downloads",
            "directory",
            match value {
                DownloadDirectory::Default => "default".to_owned(),
                DownloadDirectory::Custom(path) => path
                    .to_str()
                    .ok_or_else(|| "download path is not valid UTF-8".to_owned())?
                    .to_owned(),
            },
        ),
        SettingsChange::HideIdleDownloadsButton(value) => {
            ("downloads", "hide_idle_button", value.to_string())
        }
        SettingsChange::Startup(value) => (
            "startup",
            "mode",
            match value {
                StartupMode::RestoreSession => "restore".to_owned(),
                StartupMode::BlankWindow => "blank".to_owned(),
            },
        ),
        SettingsChange::GlassEnabled(value) => ("appearance", "glass", value.to_string()),
        SettingsChange::GlassStyle(value) => {
            ("appearance", "glass_style", value.config_key().to_owned())
        }
        SettingsChange::TintOpacity(value) => ("appearance", "tint_opacity", value.to_string()),
        SettingsChange::BackgroundColor(value) => (
            "appearance",
            "background_color",
            value.map_or_else(|| "default".to_owned(), BackgroundColor::hex),
        ),
        SettingsChange::BackgroundOpacity(value) => {
            ("appearance", "background_opacity", value.to_string())
        }
        SettingsChange::GrainEnabled(value) => ("appearance", "grain_enabled", value.to_string()),
        SettingsChange::Grain(value) => ("appearance", "grain", value.to_string()),
        SettingsChange::ForceDark(value) => ("pages", "force_dark", value.to_string()),
        SettingsChange::ReduceMotion(value) => ("performance", "reduce_motion", value.to_string()),
        SettingsChange::MemorySaver(value) => {
            ("performance", "memory_saver", value.config_key().to_owned())
        }
        SettingsChange::ContentBlocking(value) => {
            ("content_blocking", "enabled", value.to_string())
        }
        SettingsChange::ContentBlockingList(list, value) => {
            ("content_blocking", list.config_key(), value.to_string())
        }
    };
    let new_value = if section == "content_blocking"
        || key == "glass"
        || key == "grain_enabled"
        || key == "reduce_motion"
        || key == "force_dark"
        || key == "sidebar_collapsed"
        || key == "feedback_bar_dismissed"
        || key == "collapsed_toolbar"
        || key == "hide_idle_button"
        || key == "show_dock_tag"
        || key == "rune_compositor"
        || key == "all_titles"
        || key == "restore_pinned_page"
        || key == "other_sites_in_new_tab"
        || key == "confirm_folder_delete"
        || key == "show_space_name"
    {
        Value::from(value == "true")
    } else if matches!(
        key,
        "tint_opacity" | "background_opacity" | "grain" | "max_panes" | "zoom" | "sidebar_width"
    ) {
        Value::from(
            value
                .parse::<i64>()
                .map_err(|_| format!("{key} must be a whole number"))?,
        )
    } else {
        Value::from(value)
    };
    put(path, document, section, key, new_value)
}

/// Rewrites `[search.engines]`, one `[search.engines.<key>]` table per provider.
fn write_search_engines(
    path: &Path,
    mut document: DocumentMut,
    engines: &[CustomSearchEngine],
) -> Result<(), String> {
    let search = document
        .as_table_mut()
        .entry("search")
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| "[search] must be a TOML table".to_owned())?;
    if engines.is_empty() {
        search.remove("engines");
    } else {
        let table = emptied_table(search, "engines", "[search.engines]")?;
        // Only the providers' own headers show, not a bare [search.engines].
        table.set_implicit(true);
        for engine in engines {
            let mut entry = Table::new();
            entry.insert("name", Item::Value(Value::from(engine.name())));
            entry.insert("url", Item::Value(Value::from(engine.url())));
            if let Some(keyword) = engine.keyword() {
                entry.insert("keyword", Item::Value(Value::from(keyword)));
            }
            table.insert(engine.key(), Item::Table(entry));
        }
    }
    save(path, &document)
}

/// Saves one provider's keyword and leaves the rest of the file alone. A custom provider keeps it in
/// its own table; a built-in one in `[search.keywords]`, with `""` when it is off.
fn write_search_keyword(
    path: &Path,
    mut document: DocumentMut,
    engine: &str,
    keyword: Option<&str>,
) -> Result<(), String> {
    let search = document
        .as_table_mut()
        .entry("search")
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| "[search] must be a TOML table".to_owned())?;
    if SearchEngine::from_config_key(engine, &[]).is_some() {
        let table = search
            .entry("keywords")
            .or_insert(Item::Table(Table::new()))
            .as_table_mut()
            .ok_or_else(|| "[search.keywords] must be a TOML table".to_owned())?;
        set_value(table, engine, Value::from(keyword.unwrap_or_default()));
    } else {
        let table = search
            .get_mut("engines")
            .and_then(|engines| engines.get_mut(engine))
            .and_then(Item::as_table_mut)
            .ok_or_else(|| format!("[search.engines.{engine}] is no longer in the file"))?;
        match keyword {
            Some(keyword) => set_value(table, "keyword", Value::from(keyword)),
            None => _ = table.remove("keyword"),
        }
    }
    save(path, &document)
}

/// Rewrites `[keybindings]`: one chord as a string, several as a list, none as `""`.
fn write_keybindings(
    path: &Path,
    mut document: DocumentMut,
    bindings: &KeyBindings,
) -> Result<(), String> {
    if bindings.is_empty() {
        document.as_table_mut().remove("keybindings");
    } else {
        let table = emptied_table(document.as_table_mut(), "keybindings", "[keybindings]")?;
        for (action, chords) in bindings {
            let value = match chords.as_slice() {
                [] => Value::from(""),
                [chord] => Value::from(chord.to_string()),
                chords => Value::Array(chords.iter().map(ToString::to_string).collect()),
            };
            table.insert(action, Item::Value(value));
        }
    }
    save(path, &document)
}

/// The table at `key`, created if missing and emptied if not, so its header comment survives.
fn emptied_table<'a>(
    parent: &'a mut Table,
    key: &str,
    name: &str,
) -> Result<&'a mut Table, String> {
    let table = parent
        .entry(key)
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| format!("{name} must be a TOML table"))?;
    table.clear();
    Ok(table)
}

fn save(path: &Path, document: &DocumentMut) -> Result<(), String> {
    write_atomic(path, document.to_string().as_bytes()).map_err(|error| {
        format!(
            "cannot save configuration {}: {error}",
            crate::paths::display_path(path)
        )
    })
}

/// Sets one value and saves the file.
fn put(
    path: &Path,
    mut document: DocumentMut,
    section: &str,
    key: &str,
    new_value: Value,
) -> Result<(), String> {
    set(&mut document, section, key, new_value)?;
    save(path, &document)
}

/// Sets one value, keeping the comments and spacing around the one it replaces.
fn set_value(table: &mut Table, key: &str, mut new_value: Value) {
    if let Some(item) = table.get_mut(key) {
        if let Some(old_value) = item.as_value() {
            *new_value.decor_mut() = old_value.decor().clone();
        }
        *item = Item::Value(new_value);
    } else {
        table.insert(key, Item::Value(new_value));
    }
}

pub(crate) fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let id = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = path.with_file_name(format!(
        ".config-{}-{timestamp}-{id}.tmp",
        std::process::id()
    ));
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        if let Some(parent) = path.parent()
            && let Ok(directory) = File::open(parent)
        {
            let _ = directory.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Sets `key` in `section`, keeping the old value's comments and spacing.
fn set(
    document: &mut DocumentMut,
    section: &str,
    key: &str,
    new_value: Value,
) -> Result<(), String> {
    let item = document
        .as_table_mut()
        .entry(section)
        .or_insert(Item::Table(toml_edit::Table::new()));
    let table = item
        .as_table_mut()
        .ok_or_else(|| format!("[{section}] must be a TOML table"))?;
    set_value(table, key, new_value);
    Ok(())
}
