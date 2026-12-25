// SPDX-License-Identifier: GPL-3.0-only

//! Versioned session snapshots. File permissions and atomic writes belong to the storage worker.
use crate::folder_style::{FolderColor, FolderIcon};
use crate::internal::InternalPage;
use crate::spaces::{Space, SpaceId, Spaces};
use crate::split::{MAX_PANES, Split};
use crate::tabs::{TabId, TabSection};
use serde::{Deserialize, Serialize};
use std::io;
use std::sync::Arc;

const SESSION_VERSION: u8 = 5;
/// Sessions that record spaces, which older builds cannot read, carry this version.
const SPACES_VERSION: u8 = 6;
const MAX_VERSION: u8 = SPACES_VERSION;
const COLLECTION_FORMAT: u8 = 1;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    version: u8,
    /// Saves share the list; a later snapshot can reuse each unchanged tab independently.
    pub tabs: Arc<Vec<Arc<SessionTab>>>,
    pub active_tab: usize,
    /// Positions in `tabs`, kept in sidebar order. Missing fields in version 1 mean regular tabs.
    #[serde(default)]
    pub favourites: Vec<usize>,
    /// Positions in `tabs`, kept in sidebar order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<SessionSplit>,
    /// Splits put away while another page was on screen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parked_splits: Vec<SessionSplit>,
    /// No tab is active: the window shows its blank page with every tab kept asleep or unseen.
    #[serde(default, skip_serializing_if = "is_showing_a_tab")]
    pub blank: bool,
    /// Tab folders in sidebar order. Metadata that does not parse is dropped, keeping the tabs.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub folders: Vec<SessionFolder>,
    /// The profile and container the window's tabs belong to, as the registry's raw numbers.
    /// Left out for the default profile's default container, so sessions from before profiles
    /// read as that and its files stay readable by older builds. Never a runtime handle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<SessionIdentity>,
    /// The window's spaces in switcher order. Left out while the window has only the default
    /// one, so such sessions stay readable by older builds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spaces: Vec<SessionSpace>,
    /// The space on screen, by id. Unset means the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_space: Option<SpaceId>,
}

/// A space and the tabs in it, as positions in the session's tabs. Favourites belong to no
/// space, and a tab listed nowhere belongs to the first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSpace {
    pub id: SpaceId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, rename = "icon", skip_serializing)]
    legacy_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_engine: Option<String>,
    #[serde(default, rename = "theme", skip_serializing)]
    legacy_theme: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<usize>,
}

/// Raw registry numbers; both nonzero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionIdentity {
    pub profile: u64,
    pub container: u64,
}

impl SessionIdentity {
    /// The profile and container every session before profiles belonged to.
    pub const DEFAULT: Self = Self {
        profile: 1,
        container: 1,
    };
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFolder {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    /// Positions in the session's tabs of the tabs directly inside. Restoring skips ones it
    /// cannot use.
    pub tabs: Vec<usize>,
    /// The enclosing folder's position in the session's folders, which comes earlier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<usize>,
    /// The section; sessions from before nested folders leave it out and take it from the tabs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// Where the folder sits among its parent's entries. Restore uses it when none of the
    /// folder's tabs came back to place it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    /// The space it sits in. Unset in the first space, and in sessions from before spaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<SpaceId>,
    /// Unset draws the plain folder. An icon this build does not know reads as unset.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon: Option<FolderIcon>,
    /// Unset draws the folder in the interface's own colours. Unknown colours read as unset.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub color: Option<FolderColor>,
}

/// Reads a value that does not parse as its default, so a session from another build keeps its
/// tabs and only loses the folder metadata it cannot read.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSplit {
    pub left: usize,
    pub right: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional: Vec<usize>,
    /// Older sessions stored one ratio for all rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<u16>,
    /// Row boundaries in ten-thousandths, indexed by the pane on their left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dividers: Vec<u16>,
    /// How many panes each row holds, once arranged by hand; empty for an even grid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionTab {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub favicon: Option<std::sync::Arc<SessionFavicon>>,
    /// Favourites and pinned tabs only. Sessions before version 5 pinned them where they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_page: Option<PinnedPage>,
    /// The name the user gave the tab, shown in place of `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<String>,
}

/// The page a favourite or pinned tab was pinned on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedPage {
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon: Option<std::sync::Arc<SessionFavicon>>,
    /// Where loading `url` last ended up when the site sent it elsewhere, as a home page sent to
    /// `/questions`. That address still counts as the pinned page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionFavicon {
    pub width: u32,
    pub height: u32,
    #[serde(with = "rgba_hex")]
    rgba: Arc<[u8]>,
}

/// Store favicon pixels as compact hex while continuing to read older numeric JSON arrays.
mod rgba_hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use std::sync::Arc;

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        let mut encoded = String::with_capacity(bytes.len().saturating_mul(2));
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for &byte in bytes {
            encoded.push(HEX[usize::from(byte >> 4)] as char);
            encoded.push(HEX[usize::from(byte & 0x0f)] as char);
        }
        serializer.serialize_str(&encoded)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<[u8]>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum EncodedRgba {
            Legacy(Vec<u8>),
            Hex(String),
        }

        match EncodedRgba::deserialize(deserializer)? {
            EncodedRgba::Legacy(bytes) => Ok(bytes.into()),
            EncodedRgba::Hex(text) => decode(&text).map(Arc::from).map_err(D::Error::custom),
        }
    }

    fn decode(text: &str) -> Result<Vec<u8>, &'static str> {
        if !text.len().is_multiple_of(2) {
            return Err("invalid hex");
        }
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                let high = hex_digit(pair[0]).ok_or("invalid hex")?;
                let low = hex_digit(pair[1]).ok_or("invalid hex")?;
                Ok((high << 4) | low)
            })
            .collect()
    }

    fn hex_digit(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
}

/// Which saved pages the startup settings allow this window to reopen.
#[derive(Clone, Copy)]
pub enum Restore {
    All,
    Persistent,
}

impl Session {
    /// Preserve holes for omitted pages. Folder and split references use original indices.
    pub fn restore_tabs(
        &self,
        mode: Restore,
        mut open: impl FnMut(&SessionTab, bool, TabSection) -> Option<TabId>,
    ) -> Vec<Option<TabId>> {
        let mut sections = vec![TabSection::Regular; self.tabs.len()];
        for (indices, section) in [
            (&self.pinned, TabSection::Pinned),
            (&self.favourites, TabSection::Favourite),
        ] {
            for &index in indices {
                if let Some(slot) = sections.get_mut(index) {
                    *slot = section;
                }
            }
        }
        self.tabs
            .iter()
            .zip(sections)
            .enumerate()
            .map(|(index, (tab, section))| {
                let deferred = match mode {
                    Restore::Persistent if section == TabSection::Regular => return None,
                    Restore::Persistent => true,
                    Restore::All => self.blank || index != self.active_tab,
                };
                open(tab, deferred, section)
            })
            .collect()
    }

    /// An automatic blank tab alone should not replace the last closed window. Keep persistent
    /// tabs even when their current page is blank, and folders, even empty ones.
    pub fn has_restorable_tabs(&self) -> bool {
        self.has_pins()
            || !self.folders.is_empty()
            || !self.spaces.is_empty()
            || self.tabs.iter().any(|tab| {
                !tab.url.is_empty()
                    && tab.url != "about:blank"
                    && tab.url != InternalPage::NewTab.address()
            })
    }

    /// Holds a favourite or pinned tab, which come back whatever the startup setting.
    pub fn has_pins(&self) -> bool {
        !self.favourites.is_empty() || !self.pinned.is_empty()
    }

    /// Whether nothing but tab titles and icons, which pages change on their own, sets the two
    /// apart.
    pub fn differs_only_in_labels(&self, other: &Self) -> bool {
        let relabelled = |tab: &SessionTab, other: &SessionTab| {
            // Every field is named, so a new one has to be put on one side or the other.
            let SessionTab {
                url,
                title: _,
                favicon: _,
                pinned_page,
                custom_title,
            } = tab;
            *url == other.url
                && *pinned_page == other.pinned_page
                && *custom_title == other.custom_title
        };
        self.tabs.len() == other.tabs.len()
            && std::iter::zip(&*self.tabs, &*other.tabs)
                .all(|(tab, other)| Arc::ptr_eq(tab, other) || relabelled(tab, other))
            && *self
                == Self {
                    tabs: Arc::clone(&self.tabs),
                    ..other.clone()
                }
    }

    /// Holds no tab and no folder, as a window whose last tab moved away.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty() && self.folders.is_empty()
    }

    pub fn new(tabs: Vec<SessionTab>, active_tab: usize) -> Self {
        Self::new_with_sections(
            tabs.into_iter().map(Arc::new).collect(),
            active_tab,
            Vec::new(),
            Vec::new(),
        )
    }

    pub fn new_with_sections(
        tabs: Vec<Arc<SessionTab>>,
        active_tab: usize,
        favourites: Vec<usize>,
        pinned: Vec<usize>,
    ) -> Self {
        Self {
            version: SESSION_VERSION,
            active_tab: if tabs.is_empty() {
                0
            } else {
                active_tab.min(tabs.len() - 1)
            },
            tabs: Arc::new(tabs),
            favourites,
            pinned,
            split: None,
            parked_splits: Vec::new(),
            blank: false,
            folders: Vec::new(),
            identity: None,
            spaces: Vec::new(),
            active_space: None,
        }
    }

    /// Records the window's spaces, `tab_space` naming each tab's by position. A window with
    /// only an unadorned default space records nothing.
    pub fn set_spaces(
        &mut self,
        spaces: &Spaces,
        active: SpaceId,
        tab_space: impl Fn(usize) -> Option<SpaceId>,
    ) {
        let plain = spaces.len() == 1 && spaces.all()[0] == Spaces::default().all()[0];
        if plain {
            self.spaces.clear();
            self.active_space = None;
            self.version = SESSION_VERSION;
            return;
        }
        self.spaces = spaces
            .all()
            .iter()
            .map(|space| SessionSpace {
                id: space.id,
                name: space.name.clone(),
                color: space.color.clone(),
                legacy_icon: None,
                search_engine: space.search_engine.clone(),
                legacy_theme: None,
                tabs: Vec::new(),
            })
            .collect();
        // Tabs normally arrive grouped by space. Resolve a space's position
        // once per run and read each tab assignment only once.
        let mut position = 0;
        for index in 0..self.tabs.len() {
            let Some(id) = tab_space(index) else { continue };
            if self.spaces[position].id != id {
                let Some(next) = spaces.index_of(id) else {
                    continue;
                };
                position = next;
            }
            self.spaces[position].tabs.push(index);
        }
        self.active_space = (active != spaces.first()).then_some(active);
        self.version = SPACES_VERSION;
    }

    /// The saved spaces, repaired, or the default one for a session from before spaces.
    pub fn saved_spaces(&self) -> Spaces {
        Spaces::from_saved(self.spaces.iter().map(|space| Space {
            id: space.id,
            name: space.name.clone(),
            color: space.color.clone(),
            search_engine: space.search_engine.clone(),
        }))
    }

    /// The space the saved tab at `index` belongs to in `spaces`: the first when none lists it.
    pub fn space_of(&self, index: usize, spaces: &Spaces) -> SpaceId {
        self.spaces
            .iter()
            .find(|space| space.tabs.contains(&index))
            .map(|space| space.id)
            .filter(|id| spaces.contains(*id))
            .unwrap_or_else(|| spaces.first())
    }

    /// Records who owns the tabs. The default identity is left implicit.
    pub fn set_identity(&mut self, identity: SessionIdentity) {
        self.identity = (identity != SessionIdentity::DEFAULT).then_some(identity);
    }

    /// Who owns the tabs; a session that never recorded one belongs to the default.
    pub fn identity(&self) -> SessionIdentity {
        self.identity.unwrap_or(SessionIdentity::DEFAULT)
    }

    pub fn section_at(&self, index: usize) -> TabSection {
        if self.favourites.contains(&index) {
            TabSection::Favourite
        } else if self.pinned.contains(&index) {
            TabSection::Pinned
        } else {
            TabSection::Regular
        }
    }

    pub fn is_supported(&self) -> bool {
        matches!(self.version, 1..=MAX_VERSION)
            && self
                .spaces
                .iter()
                .all(|space| space.tabs.iter().all(|index| *index < self.tabs.len()))
            && self
                .identity
                .is_none_or(|owner| owner.profile != 0 && owner.container != 0)
            && (self.tabs.is_empty() || self.active_tab < self.tabs.len())
            && self
                .split
                .iter()
                .chain(&self.parked_splits)
                .all(|split| split.is_valid(self.tabs.len()))
            && self.favourites.iter().all(|index| *index < self.tabs.len())
            && self.pinned.iter().all(|index| *index < self.tabs.len())
            && !self
                .favourites
                .iter()
                .any(|index| self.pinned.contains(index))
            && self.tabs.iter().all(|tab| {
                tab.favicon.as_deref().is_none_or(SessionFavicon::is_valid)
                    && tab.pinned_page.as_ref().is_none_or(|page| {
                        page.favicon.as_deref().is_none_or(SessionFavicon::is_valid)
                    })
            })
    }
}

impl SessionSplit {
    /// Rebuilds a saved split from the tabs `restored` by session index, dropping missing ones.
    pub fn restore(&self, restored: &[Option<TabId>]) -> Option<Split> {
        let mut panes = [None; MAX_PANES];
        let indices = [self.left, self.right]
            .into_iter()
            .chain(self.additional.iter().copied());
        for (pane, index) in panes.iter_mut().zip(indices) {
            *pane = restored.get(index).copied().flatten();
        }
        let mut split = self.layout()?;
        split.panes = panes;
        split.compacted(None)
    }

    fn layout(&self) -> Option<Split> {
        let rows = (!self.rows.is_empty()).then(|| {
            let mut rows = [0; MAX_PANES];
            let lengths = self.rows.iter().enumerate();
            let numbers = lengths.flat_map(|(row, length)| std::iter::repeat_n(row, *length));
            for (pane, row) in rows.iter_mut().zip(numbers) {
                *pane = u8::try_from(row).unwrap_or(u8::MAX);
            }
            rows
        });
        let mut split = Split {
            panes: [None; MAX_PANES],
            pane_count: (self.additional.len() + 2).min(MAX_PANES),
            dividers: [0.0; MAX_PANES],
            rows,
        };
        if let Some(ratio) = self.ratio {
            if ratio > 10_000 || !self.dividers.is_empty() {
                return None;
            }
            split.apply_ratio(f32::from(ratio) / 10_000.0);
        } else if !self.dividers.is_empty() {
            if self.dividers.len() != split.pane_count {
                return None;
            }
            for (divider, saved) in split.dividers.iter_mut().zip(&self.dividers) {
                *divider = f32::from(*saved) / 10_000.0;
            }
            if !split.valid_dividers() {
                return None;
            }
        }
        Some(split)
    }

    pub fn capture(split: &Split, index: impl Fn(TabId) -> Option<usize>) -> Option<Self> {
        let mut indices = split.tabs().filter_map(index);
        let left = indices.next()?;
        let right = indices.next()?;
        let additional: Vec<_> = indices.collect();
        let split = split.compacted(None)?;
        let complete = split.pane_count == additional.len() + 2;
        let rows = if complete && split.rows.is_some() {
            split.row_ranges().iter().map(|range| range.len()).collect()
        } else {
            Vec::new()
        };
        let dividers = if complete && !split.is_even() {
            split.dividers[..split.pane_count]
                .iter()
                .map(|share| (share * 10_000.0).round() as u16)
                .collect()
        } else {
            Vec::new()
        };
        Some(Self {
            left,
            right,
            additional,
            ratio: None,
            dividers,
            rows,
        })
    }

    fn is_valid(&self, tabs: usize) -> bool {
        self.left < tabs
            && self.right < tabs
            && self.left != self.right
            && self.additional.iter().all(|index| *index < tabs)
            && !self.additional.contains(&self.left)
            && !self.additional.contains(&self.right)
            && (self.rows.is_empty()
                || (!self.rows.contains(&0)
                    && self
                        .rows
                        .iter()
                        .try_fold(0usize, |sum, row| sum.checked_add(*row))
                        == Some(self.additional.len() + 2)))
            && self.layout().is_some()
    }
}

impl SessionFavicon {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba: rgba.into(),
        }
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    pub fn shared_rgba(&self) -> Arc<[u8]> {
        self.rgba.clone()
    }

    fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && usize::try_from(self.width)
                .ok()
                .and_then(|width| {
                    usize::try_from(self.height)
                        .ok()
                        .and_then(|height| width.checked_mul(height))
                })
                .and_then(|pixels| pixels.checked_mul(4))
                == Some(self.rgba.len())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionCollection<T> {
    format: u8,
    #[serde(default = "restore_sessions_by_default")]
    restore_on_launch: bool,
    windows: T,
}

fn is_showing_a_tab(blank: &bool) -> bool {
    !blank
}

fn restore_sessions_by_default() -> bool {
    true
}

pub fn decode(bytes: &[u8]) -> io::Result<Option<Vec<Session>>> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let (sessions, restore_on_launch) = if value.get("windows").is_some() {
        let collection: SessionCollection<Vec<Session>> = serde_json::from_value(value)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if collection.format != COLLECTION_FORMAT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "unsupported session collection format {}",
                    collection.format
                ),
            ));
        }
        (collection.windows, collection.restore_on_launch)
    } else {
        // Version 1 through 5 single-window files remain valid and migrate on their next save.
        (
            vec![
                serde_json::from_value(value)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?,
            ],
            true,
        )
    };
    if let Some(unsupported) = sessions.iter().find(|session| !session.is_supported()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported session version {}", unsupported.version),
        ));
    }
    Ok((restore_on_launch && !sessions.is_empty()).then_some(sessions))
}

pub fn encode(sessions: &[Session], restore_on_launch: bool) -> io::Result<Vec<u8>> {
    let collection = SessionCollection {
        format: COLLECTION_FORMAT,
        restore_on_launch,
        windows: sessions,
    };
    serde_json::to_vec(&collection)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_titles_and_icons_count_as_labels() {
        let tab = SessionTab {
            url: "https://a.example/".into(),
            title: "A".into(),
            favicon: None,
            pinned_page: None,
            custom_title: None,
        };
        let session = Session::new(vec![tab.clone(), tab.clone()], 0);
        let with = |change: fn(&mut SessionTab)| {
            let mut changed = tab.clone();
            change(&mut changed);
            Session::new(vec![tab.clone(), changed], 0)
        };

        assert!(with(|tab| tab.title = "B".into()).differs_only_in_labels(&session));
        assert!(
            with(|tab| tab.favicon = Some(Arc::new(SessionFavicon::new(1, 1, vec![0; 4]))))
                .differs_only_in_labels(&session)
        );

        for changed in [
            with(|tab| tab.url = "https://b.example/".into()),
            with(|tab| tab.custom_title = Some("Mine".into())),
            with(|tab| {
                tab.pinned_page = Some(PinnedPage {
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    favicon: None,
                    landing: None,
                });
            }),
            Session::new(vec![tab.clone(), tab.clone()], 1),
            Session::new(vec![tab.clone()], 0),
            Session {
                favourites: vec![0],
                ..session.clone()
            },
        ] {
            assert!(!changed.differs_only_in_labels(&session));
        }
    }

    #[test]
    fn spaces_round_trip_and_old_sessions_read_as_the_first() {
        let tab = |url: &str| SessionTab {
            url: url.into(),
            title: String::new(),
            favicon: None,
            pinned_page: None,
            custom_title: None,
        };
        let mut spaces = Spaces::default();
        let work = spaces.create("Work", Some("blue".into()), None).unwrap();
        let mut session = Session::new(vec![tab("a"), tab("b")], 0);
        session.set_spaces(&spaces, work, |index| {
            Some(if index == 1 { work } else { spaces.first() })
        });
        let bytes = encode(&[session], true).unwrap();
        let loaded = decode(&bytes).unwrap().unwrap().remove(0);
        let saved = loaded.saved_spaces();
        assert_eq!(saved, spaces);
        assert_eq!(loaded.active_space, Some(work));
        assert_eq!(loaded.space_of(1, &saved), work);
        assert_eq!(loaded.space_of(0, &saved), saved.first());

        let legacy = Session::new(vec![tab("a")], 0);
        assert!(legacy.spaces.is_empty());
        assert_eq!(legacy.saved_spaces(), Spaces::default());
        assert_eq!(legacy.space_of(0, &saved), saved.first());
    }

    #[test]
    fn saving_spaces_reads_each_assignment_once_and_skips_missing_spaces() {
        let mut spaces = Spaces::default();
        let removed = spaces.create("Gone", None, None).unwrap();
        let work = spaces.create("Work", None, None).unwrap();
        spaces.remove(removed);
        let assignments = [
            Some(work),
            None,
            Some(spaces.first()),
            Some(removed),
            Some(work),
        ];
        let tab = SessionTab {
            url: "https://example.org/".into(),
            title: String::new(),
            favicon: None,
            pinned_page: None,
            custom_title: None,
        };
        let mut session = Session::new(vec![tab; assignments.len()], 0);
        let reads = std::cell::Cell::new(0);
        session.set_spaces(&spaces, work, |index| {
            reads.set(reads.get() + 1);
            assignments[index]
        });
        assert_eq!(reads.get(), assignments.len());
        assert_eq!(session.spaces[0].tabs, [2]);
        assert_eq!(session.spaces[1].tabs, [0, 4]);
    }

    #[test]
    fn old_space_icons_are_accepted_but_not_saved() {
        let old = br#"{"version":6,"tabs":[],"active_tab":0,"spaces":[{"id":1,"name":"Work","icon":"folder","search_engine":"brave"}]}"#;
        let sessions = decode(old).unwrap().unwrap();
        let spaces = sessions[0].saved_spaces();
        assert_eq!(spaces.all()[0].name, "Work");
        assert_eq!(spaces.all()[0].search_engine.as_deref(), Some("brave"));
        let saved = String::from_utf8(encode(&sessions, true).unwrap()).unwrap();
        assert!(!saved.contains("\"icon\""));
    }

    #[test]
    fn a_legacy_space_loads_without_resaving_its_theme() {
        let old = br#"{"version":6,"tabs":[],"active_tab":0,"spaces":[{"id":1,"name":"A","theme":"midnight"}]}"#;
        let sessions = decode(old).unwrap().unwrap();
        assert_eq!(sessions[0].saved_spaces().all()[0].name, "A");
        assert!(
            !String::from_utf8(encode(&sessions, true).unwrap())
                .unwrap()
                .contains("midnight")
        );
    }

    #[test]
    fn a_session_naming_a_tab_out_of_range_is_unsupported() {
        let json =
            r#"{"version":6,"tabs":[],"active_tab":0,"spaces":[{"id":1,"name":"A","tabs":[3]}]}"#;
        assert!(decode(json.as_bytes()).is_err());
    }

    #[test]
    fn folder_style_reads_unknown_or_missing_values_as_unset_and_keeps_the_folders() {
        let folders = |styles: &str| {
            let text = format!(r#"{{"version":5,"tabs":[],"active_tab":0,"folders":[{styles}]}}"#);
            let windows = decode(text.as_bytes()).unwrap().unwrap();
            windows[0]
                .folders
                .iter()
                .map(|folder| (folder.icon, folder.color))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            folders(
                r##"{"name":"A","tabs":[],"icon":"code","color":"teal"},
                {"name":"B","tabs":[]},
                {"name":"C","tabs":[],"icon":"rocket","color":"#ff0000"},
                {"name":"D","tabs":[],"icon":7,"color":null}"##
            ),
            [
                (Some(FolderIcon::Code), Some(FolderColor::Teal)),
                (None, None),
                (None, None),
                (None, None),
            ]
        );
    }

    #[test]
    fn the_default_identity_is_implicit_and_others_round_trip() {
        let mut session = Session::new(Vec::new(), 0);
        session.set_identity(SessionIdentity::DEFAULT);
        let json = serde_json::to_string(&session).unwrap();
        assert!(
            !json.contains("identity"),
            "default files stay unchanged: {json}"
        );
        assert_eq!(session.identity(), SessionIdentity::DEFAULT);

        let other = SessionIdentity {
            profile: 3,
            container: 2,
        };
        session.set_identity(other);
        let bytes = encode(&[session], true).unwrap();
        let loaded = decode(&bytes).unwrap().unwrap();
        assert_eq!(loaded[0].identity(), other);
        assert!(
            !String::from_utf8(bytes).unwrap().contains("native"),
            "runtime handles are never saved"
        );
    }

    #[test]
    fn folder_style_round_trips_and_unset_style_is_not_written() {
        let mut session = Session::new(Vec::new(), 0);
        let folder = |icon, color| SessionFolder {
            name: "F".into(),
            collapsed: false,
            tabs: Vec::new(),
            parent: None,
            pinned: Some(true),
            slot: None,
            space: None,
            icon,
            color,
        };
        session.folders = vec![
            folder(Some(FolderIcon::Home), Some(FolderColor::Pink)),
            folder(Some(FolderIcon::Game), None),
            folder(None, None),
        ];
        let bytes = encode(std::slice::from_ref(&session), true).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert_eq!(text.matches("\"icon\"").count(), 2);
        assert_eq!(text.matches("\"color\"").count(), 1);
        assert_eq!(decode(&bytes).unwrap().unwrap(), [session]);
    }

    #[test]
    fn zero_identities_are_rejected() {
        for owner in [
            r#"{"profile":0,"container":1}"#,
            r#"{"profile":1,"container":0}"#,
        ] {
            let json = format!(r#"{{"version":5,"tabs":[],"active_tab":0,"identity":{owner}}}"#);
            assert!(decode(json.as_bytes()).is_err(), "{owner}");
        }
    }

    #[test]
    fn legacy_session_preserves_indices_and_defers_persistent_tabs() {
        let legacy = br#"{"version":1,"tabs":[{"url":"about:blank","title":""},{"url":"https://example.org","title":"Example"}],"active_tab":1,"favourites":[1]}"#;
        let windows = decode(legacy).unwrap().unwrap();
        let session = &windows[0];
        for (mode, expected) in [(Restore::Persistent, true), (Restore::All, false)] {
            let id = TabId::from_raw(7);
            let restored = session.restore_tabs(mode, |tab, deferred, section| {
                if tab.url == "about:blank" {
                    // The blank page is a regular tab, which a persistent restore never opens.
                    assert_eq!(section, TabSection::Regular);
                    return None;
                }
                assert_eq!(section, TabSection::Favourite);
                assert_eq!(deferred, expected);
                Some(id)
            });
            assert_eq!(restored, [None, Some(id)]);
        }
        assert!(decode(&encode(&windows, false).unwrap()).unwrap().is_none());
        assert_eq!(
            decode(&encode(&windows, true).unwrap()).unwrap().unwrap(),
            windows
        );
    }

    #[test]
    fn split_restore_drops_missing_pages_without_shifting_other_indices() {
        let ids = [1, 2, 3].map(TabId::from_raw);
        let split = Split::of(&ids, 0.625).unwrap();
        let saved =
            SessionSplit::capture(&split, |id| ids.iter().position(|&tab| tab == id)).unwrap();
        let restored = saved.restore(&[Some(ids[0]), None, Some(ids[2])]).unwrap();
        assert_eq!(restored.tabs().collect::<Vec<_>>(), [ids[0], ids[2]]);
        assert!(restored.is_even());
    }

    #[test]
    fn old_split_ratio_restores_the_first_pane_and_shares_the_rest() {
        let saved: SessionSplit = serde_json::from_str(
            r#"{"left":0,"right":1,"additional":[2],"rows":[3],"ratio":6000}"#,
        )
        .unwrap();
        assert!(saved.is_valid(3));
        let split = saved
            .restore(&[1, 2, 3].map(|n| Some(TabId::from_raw(n))))
            .unwrap();
        assert_eq!(
            [0, 1, 2].map(|i| split.pane_rect([0.0, 0.0, 916.0, 400.0], i)[2]),
            [390.0, 255.0, 255.0]
        );
    }

    #[test]
    fn split_boundaries_round_trip_and_cannot_cross() {
        let ids = [1, 2, 3].map(TabId::from_raw);
        let mut split = Split::of(&ids, 0.5).unwrap();
        split.rows = Some([0; MAX_PANES]);
        split.resize(1016.0, 0, 300.0);
        split.resize(1016.0, 1, 750.0);
        let saved =
            SessionSplit::capture(&split, |id| ids.iter().position(|tab| *tab == id)).unwrap();
        let mut saved: SessionSplit =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert!(saved.is_valid(3));
        assert!(saved.restore(&ids.map(Some)) == Some(split));
        saved.dividers.swap(0, 1);
        assert!(!saved.is_valid(3));
        assert!(saved.restore(&ids.map(Some)).is_none());
    }

    #[test]
    fn row_counts_that_overflow_are_invalid() {
        // Wrapped, these rows would sum to the two panes the split holds.
        let split = SessionSplit {
            left: 0,
            right: 1,
            additional: Vec::new(),
            ratio: Some(5_000),
            dividers: Vec::new(),
            rows: vec![usize::MAX, 3],
        };
        assert!(!split.is_valid(2));
    }
}
