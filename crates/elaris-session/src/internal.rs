// SPDX-License-Identifier: GPL-3.0-only

//! Explicit routes for Elaris-owned native pages.

// Declare each route once so its canonical address, title, address-bar visibility, sections and
// parser stay in sync. `$shows_address` is whether the address bar displays the route's `elaris://`
// address; a page that hides it leaves the bar empty, as a blank tab would. `$sections` are the
// slugs that may follow the page (`elaris://settings/privacy`); `$searchable` is whether it takes
// a `?q=` filter.
macro_rules! internal_pages {
    ($($page:ident => ($slug:literal, $title:literal, $shows_address:literal, $searchable:literal, [$($section:literal),*])),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum InternalPage {
            $($page),+
        }

        impl InternalPage {
            pub fn address(self) -> &'static str {
                match self {
                    $(Self::$page => concat!("elaris://", $slug)),+
                }
            }

            pub fn title(self) -> &'static str {
                match self {
                    $(Self::$page => $title),+
                }
            }

            pub fn shows_address(self) -> bool {
                match self {
                    $(Self::$page => $shows_address),+
                }
            }

            /// The section slugs that may follow this page's address.
            pub fn sections(self) -> &'static [&'static str] {
                match self {
                    $(Self::$page => &[$($section),*]),+
                }
            }

            /// Whether the page takes a `?q=` filter.
            pub fn searchable(self) -> bool {
                match self {
                    $(Self::$page => $searchable),+
                }
            }

            fn from_slug(slug: &str) -> Option<Self> {
                match slug {
                    $($slug => Some(Self::$page),)+
                    _ => None,
                }
            }
        }
    };
}

internal_pages! {
    NewTab => ("newtab", "New Tab", false, false, []),
    Settings => ("settings", "Settings", true, false, [
        "general", "appearance", "search", "bookmarks", "layout", "sites", "privacy",
        "performance", "keyboard", "advanced", "about"
    ]),
    History => ("history", "History", true, false, []),
    Bookmarks => ("bookmarks", "Bookmarks", true, false, []),
    Downloads => ("downloads", "Downloads", true, true, []),
    TaskManager => ("processes", "Task Manager", true, false, []),
    Extensions => ("extensions", "Extensions", true, false, []),
    About => ("about", "About Elaris", true, false, []),
    Privacy => ("privacy", "Privacy Notice", true, false, []),
}

/// A page plus where in it to be: the part of an address after the page name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub page: InternalPage,
    /// One of the page's [`InternalPage::sections`].
    pub section: Option<&'static str>,
    /// The page's filter, from `?q=`.
    pub query: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InternalRoute {
    /// A page opened at its start.
    Page(InternalPage),
    /// A page opened at a section or with a filter.
    Located(Located),
    NotFound(String),
}

impl InternalRoute {
    /// Parses every `elaris:` URL as native, but only recognizes registered routes. The grammar is
    /// `elaris://<page>[/<section>][?q=<filter>]`; anything else is [`Self::NotFound`], so web
    /// content and typos never reach a page in a state it did not declare. `about:extensions`, the
    /// address of the engine's own extensions page, is the Extensions page: Elaris shows no web
    /// page for it, so old tabs, bookmarks and typed addresses land on the native one.
    pub fn parse(address: &str) -> Option<Self> {
        let address = address.trim();
        if address.eq_ignore_ascii_case("about:extensions") {
            return Some(Self::Page(InternalPage::Extensions));
        }
        let (scheme, rest) = address.split_once(':')?;
        if !scheme.eq_ignore_ascii_case("elaris") {
            return None;
        }
        Some(Self::locate(rest).unwrap_or_else(|| Self::NotFound(address.to_owned())))
    }

    fn locate(rest: &str) -> Option<Self> {
        let (path, query) = match rest.strip_prefix("//")?.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (rest.strip_prefix("//")?, None),
        };
        let (slug, section) = match path.split_once('/') {
            Some((slug, section)) => (slug, Some(section)),
            None => (path, None),
        };
        let page = InternalPage::from_slug(slug)?;
        let section = match section {
            Some(section) => Some(*page.sections().iter().find(|known| **known == section)?),
            None => None,
        };
        let query = match query {
            Some(query) => {
                let value = query.strip_prefix("q=").filter(|_| page.searchable())?;
                Some(percent_decode(value)?).filter(|value| !value.is_empty())
            }
            None => None,
        };
        Some(if section.is_none() && query.is_none() {
            Self::Page(page)
        } else {
            Self::Located(Located {
                page,
                section,
                query,
            })
        })
    }

    /// `page` filtered by `query`; just the page when the query is blank or the page takes none.
    pub fn filtered(page: InternalPage, query: &str) -> Self {
        let query: String = query.chars().filter(|c| !is_unsafe_char(*c)).collect();
        let query = query.trim();
        if query.is_empty() || !page.searchable() {
            return Self::Page(page);
        }
        Self::Located(Located {
            page,
            section: None,
            query: Some(query.to_owned()),
        })
    }

    /// The page this route shows, or none for an unknown address.
    pub fn page(&self) -> Option<InternalPage> {
        match self {
            Self::Page(page) => Some(*page),
            Self::Located(located) => Some(located.page),
            Self::NotFound(_) => None,
        }
    }

    pub fn section(&self) -> Option<&'static str> {
        match self {
            Self::Located(located) => located.section,
            _ => None,
        }
    }

    pub fn query(&self) -> Option<&str> {
        match self {
            Self::Located(located) => located.query.as_deref(),
            _ => None,
        }
    }

    /// The route's address, which parses back to the same route.
    pub fn address(&self) -> String {
        match self {
            Self::Page(page) => page.address().to_owned(),
            Self::NotFound(address) => address.clone(),
            Self::Located(located) => {
                let mut address = located.page.address().to_owned();
                if let Some(section) = located.section {
                    address.push('/');
                    address.push_str(section);
                }
                if let Some(query) = &located.query {
                    address.push_str("?q=");
                    percent_encode(query, &mut address);
                }
                address
            }
        }
    }

    pub fn title(&self) -> &str {
        match self.page() {
            Some(page) => page.title(),
            None => "Page Not Found",
        }
    }

    /// Whether this is the New Tab page.
    pub fn is_new_tab(&self) -> bool {
        self.page() == Some(InternalPage::NewTab)
    }

    /// Whether the address bar shows this route's address. An unknown address is shown, since it
    /// is what the user typed.
    pub fn shows_address(&self) -> bool {
        self.page().is_none_or(InternalPage::shows_address)
    }

    pub fn is_internal_address(address: &str) -> bool {
        Self::parse(address).is_some()
    }
}

/// Decodes `%XX` escapes and `+`; none for malformed escapes or bytes that are not UTF-8.
fn percent_decode(value: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut input = value.bytes();
    while let Some(byte) = input.next() {
        bytes.push(match byte {
            b'+' => b' ',
            b'%' => {
                let high = (input.next()? as char).to_digit(16)?;
                let low = (input.next()? as char).to_digit(16)?;
                (high * 16 + low) as u8
            }
            byte => byte,
        });
    }
    // A filter reaches the address bar and a text field, so it may not hide or reorder text.
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.chars().any(is_unsafe_char))
}

/// Control characters and the bidirectional overrides, embeddings and isolates.
fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn percent_encode(value: &str, out: &mut String) {
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            byte => out.push_str(&format!("%{byte:02X}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InternalPage, InternalRoute};

    #[test]
    fn recognizes_only_explicit_internal_routes() {
        for (url, page) in [
            ("elaris://settings", InternalPage::Settings),
            ("elaris://history", InternalPage::History),
            ("elaris://downloads", InternalPage::Downloads),
            ("elaris://processes", InternalPage::TaskManager),
            ("elaris://extensions", InternalPage::Extensions),
            ("elaris://about", InternalPage::About),
            ("elaris://privacy", InternalPage::Privacy),
            ("ELARIS://settings", InternalPage::Settings),
        ] {
            assert_eq!(InternalRoute::parse(url), Some(InternalRoute::Page(page)));
            assert_eq!(
                InternalRoute::parse(page.address()),
                Some(InternalRoute::Page(page))
            );
        }
        assert_eq!(InternalRoute::parse("https://elaris/settings"), None);
    }

    #[test]
    fn the_engines_extensions_address_is_the_native_extensions_page() {
        for url in ["about:extensions", " ABOUT:Extensions "] {
            assert_eq!(
                InternalRoute::parse(url),
                Some(InternalRoute::Page(InternalPage::Extensions))
            );
        }
        // Only that address: other about: pages and look-alikes stay the engine's.
        for url in ["about:extensions/x", "about:extensions?q=a", "about:blank"] {
            assert_eq!(InternalRoute::parse(url), None, "{url}");
        }
        assert_eq!(
            InternalRoute::parse("about:extensions").unwrap().address(),
            "elaris://extensions"
        );
    }

    #[test]
    fn only_the_new_tab_page_hides_its_address() {
        assert!(!InternalPage::NewTab.shows_address());
        assert!(InternalPage::Settings.shows_address());
        assert!(InternalRoute::NotFound("elaris://nope".into()).shows_address());
    }

    #[test]
    fn malformed_and_unknown_internal_routes_are_not_found() {
        for url in [
            "elaris://unknown",
            "elaris://settings/extra",
            "elaris://settings?debug=true",
            "elaris://settings?q=privacy",
            "elaris://history/today",
            "elaris://downloads?q=%zz",
            "elaris://downloads?q=%0A",
            "elaris://downloads?q=a%00b",
            "elaris://downloads?q=%C2%85",
            "elaris://downloads?q=%E2%80%AEevil",
            "elaris://downloads?q=%E2%81%A6x",
            "elaris://downloads?debug=true",
            "elaris://history?q=anything",
            "elaris://",
            "elaris:settings",
        ] {
            assert_eq!(
                InternalRoute::parse(url),
                Some(InternalRoute::NotFound(url.to_owned()))
            );
        }
    }

    #[test]
    fn sections_and_filters_round_trip_through_their_address() {
        for (url, section, query) in [
            ("elaris://settings/privacy", Some("privacy"), None),
            ("elaris://downloads?q=rust%20book", None, Some("rust book")),
            ("elaris://downloads?q=a%26b%2Bc", None, Some("a&b+c")),
        ] {
            let route = InternalRoute::parse(url).unwrap();
            assert_eq!((route.section(), route.query()), (section, query), "{url}");
            assert_eq!(InternalRoute::parse(&route.address()), Some(route));
        }
        assert_eq!(
            InternalRoute::parse("elaris://downloads?q=").unwrap(),
            InternalRoute::Page(InternalPage::Downloads)
        );
        assert_eq!(
            InternalRoute::filtered(InternalPage::Downloads, "a\u{202E}b\n"),
            InternalRoute::filtered(InternalPage::Downloads, "ab")
        );
        let filtered = InternalRoute::filtered(InternalPage::Downloads, "  naïve file ");
        assert_eq!(filtered.query(), Some("naïve file"));
        assert_eq!(InternalRoute::parse(&filtered.address()), Some(filtered));
        assert_eq!(
            InternalRoute::filtered(InternalPage::History, "x"),
            InternalRoute::Page(InternalPage::History)
        );
        assert_eq!(
            InternalRoute::parse("elaris://settings/about")
                .unwrap()
                .page(),
            Some(InternalPage::Settings)
        );
    }

    #[test]
    fn bare_addresses_keep_parsing_as_plain_pages() {
        for page in [
            InternalPage::NewTab,
            InternalPage::Settings,
            InternalPage::History,
            InternalPage::Bookmarks,
            InternalPage::Downloads,
            InternalPage::TaskManager,
            InternalPage::Extensions,
            InternalPage::About,
            InternalPage::Privacy,
        ] {
            assert_eq!(
                InternalRoute::parse(page.address()),
                Some(InternalRoute::Page(page))
            );
        }
    }
}
