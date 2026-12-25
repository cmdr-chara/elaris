// SPDX-License-Identifier: GPL-3.0-only

mod ardia;
mod chromium;
mod dia;
mod firefox;
mod icons;
mod safari;

pub use dia::read_dia_export;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use elaris_session::SessionFavicon;
use elaris_session::folder_style::FolderColor;

use crate::source::{Layout, ardia_dir, chromium_profile, protected, read_limited_for};
use crate::{Error, Source, arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKind {
    Regular,
    Pinned,
    Favourite,
}

/// A folder holding an open tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabFolder {
    /// Tells apart folders that share a name.
    pub key: String,
    pub name: String,
    pub collapsed: bool,
    pub color: Option<FolderColor>,
}

impl TabFolder {
    /// A folder its browser knows only by name.
    pub fn named(name: &str) -> Self {
        let name: String = name.trim().chars().take(128).collect();
        Self {
            key: name.clone(),
            name,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTab {
    pub url: String,
    pub title: String,
    pub kind: TabKind,
    /// The folders around it, outermost first.
    pub folders: Vec<TabFolder>,
    /// The name the user gave the tab.
    pub custom_title: Option<String>,
    /// Where the tab was pinned, when it has moved to another page since.
    pub pinned_url: Option<String>,
    pub favicon: Option<Arc<SessionFavicon>>,
    /// The icon of the page at `pinned_url`.
    pub pinned_favicon: Option<Arc<SessionFavicon>>,
}

impl OpenTab {
    pub fn new(address: &str, title: &str, kind: TabKind, group: &str) -> Option<Self> {
        let folder = TabFolder::named(group);
        Some(Self {
            url: web_address(address)?,
            title: tab_title(title),
            kind,
            folders: (!folder.name.is_empty())
                .then_some(folder)
                .into_iter()
                .collect(),
            custom_title: None,
            pinned_url: None,
            favicon: None,
            pinned_favicon: None,
        })
    }

    fn set_custom_title(&mut self, name: Option<&str>) {
        self.custom_title = name.map(tab_title).filter(|name| !name.is_empty());
    }

    fn set_pinned_url(&mut self, address: Option<&str>) {
        self.pinned_url = address.and_then(web_address).filter(|url| *url != self.url);
    }
}

fn tab_title(title: &str) -> String {
    title.trim().chars().take(1024).collect()
}

/// `address` when it is a web page that holds no sign-in details.
fn web_address(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.into())
}

impl Source {
    pub(crate) fn tab_file(self) -> Option<PathBuf> {
        match self.layout() {
            Layout::Arc => self.find(),
            Layout::Ardia => {
                let home = PathBuf::from(std::env::var_os("HOME")?);
                let path = ardia_dir(&home).join("session.json");
                path.is_file().then_some(path)
            }
            Layout::Safari => {
                let home = PathBuf::from(std::env::var_os("HOME")?);
                let paths = [
                    "Library/Safari",
                    "Library/Containers/com.apple.Safari/Data/Library/Safari",
                ]
                .map(|dir| home.join(dir).join("LastSession.plist"));
                paths
                    .iter()
                    .find(|path| path.is_file())
                    .cloned()
                    .or_else(|| paths.into_iter().find_map(protected))
            }
            layout @ Layout::Dia => dia::session(&layout.chromium_data()?),
            layout @ Layout::Chromium(..) => {
                chromium::session(&chromium_profile(&layout.chromium_data()?)?)
            }
            Layout::Firefox(..) => {
                let profile = self.firefox_profile()?;
                [
                    "sessionstore.jsonlz4",
                    "sessionstore-backups/recovery.jsonlz4",
                    "sessionstore-backups/recovery.baklz4",
                    "sessionstore-backups/previous.jsonlz4",
                ]
                .into_iter()
                .map(|file| profile.join(file))
                .filter(|path| path.is_file())
                .max_by_key(|path| path.metadata().and_then(|m| m.modified()).ok())
            }
        }
    }

    pub fn load_tabs(self) -> Result<Vec<OpenTab>, Error> {
        let path = self.tab_file().ok_or(Error::NotFound(self.label()))?;
        let bytes = read_limited_for(&path, Some(self))?;
        match self.layout() {
            Layout::Arc => arc::tabs(&bytes),
            Layout::Ardia => {
                let mut tabs = ardia::parse(&bytes)?;
                icons::add(&mut tabs, &path.with_file_name("Chromium"));
                Ok(tabs)
            }
            Layout::Safari => safari::parse(&bytes),
            Layout::Dia if path.ends_with("StorableProfileContainers.json") => {
                dia::containers(&bytes)
            }
            Layout::Dia | Layout::Chromium(..) => chromium::parse(&bytes),
            Layout::Firefox(..) => firefox::parse(&bytes),
        }
    }
}
