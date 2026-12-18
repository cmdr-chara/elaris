// SPDX-License-Identifier: GPL-3.0-only

//! The themes that ship with Elaris. They are plain `theme.toml` tables under
//! `crates/elaris-core/presets/`, in the same format a user writes, so any of them can be
//! copied into `theme.toml` and edited.

use std::sync::OnceLock;

use toml_edit::DocumentMut;

use super::spec::ThemeSpec;

/// The preset that chooses nothing: the look comes from Settings > Appearance.
pub const DEFAULT_ID: &str = "elaris";

const SOURCES: &[(&str, &str)] = &[
    (DEFAULT_ID, include_str!("../../presets/elaris.toml")),
    ("midnight", include_str!("../../presets/midnight.toml")),
    ("graphite", include_str!("../../presets/graphite.toml")),
    ("nord", include_str!("../../presets/nord.toml")),
    ("aurora", include_str!("../../presets/aurora.toml")),
    ("sunset", include_str!("../../presets/sunset.toml")),
    ("forest", include_str!("../../presets/forest.toml")),
    ("paper", include_str!("../../presets/paper.toml")),
    ("rose", include_str!("../../presets/rose.toml")),
    ("snow", include_str!("../../presets/snow.toml")),
];

/// Every preset, in the order the picker shows them.
pub fn all() -> &'static [(&'static str, ThemeSpec)] {
    static PRESETS: OnceLock<Vec<(&'static str, ThemeSpec)>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        SOURCES
            .iter()
            .map(|(id, source)| {
                let document: DocumentMut = source
                    .parse()
                    .unwrap_or_else(|error| panic!("preset {id} is not TOML: {error}"));
                let mut issues = Vec::new();
                let spec = ThemeSpec::from_table(document.as_table(), id, &mut issues);
                debug_assert!(issues.is_empty(), "preset {id}: {issues:?}");
                (*id, spec)
            })
            .collect()
    })
}

pub fn get(id: &str) -> Option<&'static ThemeSpec> {
    all()
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, spec)| spec)
}

/// The preset's TOML source, to show or copy.
pub fn source(id: &str) -> Option<&'static str> {
    SOURCES
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, text)| *text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_parses_cleanly_and_is_named() {
        for (id, source) in SOURCES {
            let document: DocumentMut = source.parse().unwrap();
            let mut issues = Vec::new();
            let spec = ThemeSpec::from_table(document.as_table(), id, &mut issues);
            assert!(issues.is_empty(), "{id}: {issues:?}");
            assert!(spec.name.is_some() && spec.description.is_some(), "{id}");
        }
        assert_eq!(all().len(), SOURCES.len());
    }

    #[test]
    fn the_default_preset_chooses_nothing_and_the_others_set_a_mode() {
        assert!(get(DEFAULT_ID).unwrap().is_blank());
        for (id, spec) in all().iter().filter(|(id, _)| *id != DEFAULT_ID) {
            assert!(spec.mode.is_some() && spec.background.is_some(), "{id}");
        }
    }
}
