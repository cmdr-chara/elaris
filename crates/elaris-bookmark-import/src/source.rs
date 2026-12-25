// SPDX-License-Identifier: GPL-3.0-only

mod installed;
mod profiles;
mod registry;

pub(crate) use profiles::{ardia_dir, chromium_file, chromium_profile};
use profiles::{existing, has_chromium_data, support_dir};
pub(crate) use registry::Layout;
pub use registry::Source;

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::{Error, Import, MAX_FILE_BYTES, arc, ardia, chromium, firefox, safari};

impl Source {
    pub(crate) fn layout(self) -> Layout {
        self.browser().layout
    }

    /// Whether this browser has data that can be imported.
    pub fn is_available(self) -> bool {
        let layout = self.layout();
        if matches!(layout, Layout::Dia) && self.app().is_some() {
            return true;
        }
        if let Some(data) = layout.chromium_data() {
            let has_sidebar = match layout {
                Layout::Arc => self.find().is_some(),
                Layout::Dia => data
                    .parent()
                    .is_some_and(|dir| dir.join("StorableProfileContainers.json").is_file()),
                _ => false,
            };
            return has_sidebar || has_chromium_data(&data);
        }
        self.find().is_some() || self.tab_file().is_some() || self.has_history()
    }

    /// Reads this browser's bookmarks.
    pub fn load(self) -> Result<Import, Error> {
        let path = self.find().ok_or(Error::NotFound(self.label()))?;
        self.read(&path).map_err(|error| match error {
            // Reading failed on a file macOS may be hiding, not one that's broken.
            Error::Invalid(_) if !readable(&path) => Error::Denied(self.label()),
            other => other,
        })
    }

    fn read(self, path: &Path) -> Result<Import, Error> {
        match self.layout() {
            Layout::Arc => arc::parse(&read_limited(path)?),
            Layout::Safari => safari::parse(&read_limited(path)?),
            Layout::Ardia => ardia::parse(&read_limited(path)?),
            Layout::Firefox(..) => firefox::read(path),
            Layout::Dia | Layout::Chromium(..) => {
                chromium::parse(&String::from_utf8_lossy(&read_limited(path)?))
            }
        }
    }

    /// The file holding the bookmarks, when it exists.
    pub(crate) fn find(self) -> Option<PathBuf> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let support = support_dir(&home);
        match self.layout() {
            Layout::Arc => existing(support.join("Arc/StorableSidebar.json")),
            Layout::Ardia => existing(ardia_dir(&home).join("bookmarks-cache.json")),
            Layout::Safari => {
                // Newer macOS keeps it in Safari's container. Both are hidden from apps without
                // Full Disk Access, so with Safari installed, offer the import and say why it fails.
                let plain = home.join("Library/Safari/Bookmarks.plist");
                let contained = home.join(
                    "Library/Containers/com.apple.Safari/Data/Library/Safari/Bookmarks.plist",
                );
                protected(plain.clone())
                    .or_else(|| protected(contained))
                    .or_else(|| {
                        Path::new("/Applications/Safari.app")
                            .is_dir()
                            .then_some(plain)
                    })
            }
            Layout::Firefox(..) => existing(self.firefox_profile()?.join("places.sqlite")),
            layout => chromium_file(&layout.chromium_data()?, "Bookmarks"),
        }
    }
}

/// Like [`existing`], but a file macOS hides from apps without Full Disk Access still counts, so
/// importing can say what is wrong instead of claiming the browser is missing.
pub(crate) fn protected(path: PathBuf) -> Option<PathBuf> {
    match fs::metadata(&path) {
        Ok(meta) => meta.is_file().then_some(path),
        Err(error) => (error.kind() == io::ErrorKind::PermissionDenied).then_some(path),
    }
}

fn readable(path: &Path) -> bool {
    fs::File::open(path).is_ok()
}

/// A file's bytes, refusing one larger than any real bookmark export.
pub(crate) fn read_limited(path: &Path) -> Result<Vec<u8>, Error> {
    read_limited_for(path, None)
}

pub(crate) fn read_limited_for(path: &Path, source: Option<Source>) -> Result<Vec<u8>, Error> {
    let denied = |error: io::Error| match (error.kind(), source) {
        (io::ErrorKind::PermissionDenied, Some(source)) => Error::Denied(source.label()),
        (io::ErrorKind::PermissionDenied, None) => Error::Invalid("it can't be read".to_owned()),
        _ => Error::invalid(error),
    };
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(denied)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(denied)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Error::invalid("it is too large"));
    }
    Ok(bytes)
}
