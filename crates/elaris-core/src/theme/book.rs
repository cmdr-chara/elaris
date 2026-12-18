// SPDX-License-Identifier: GPL-3.0-only

//! The themes a person can pick: the presets plus whatever `theme.toml` defines, and which
//! one is the default. A theme's id is how spaces refer to it.

use std::collections::BTreeMap;

use super::presets;
use super::spec::ThemeSpec;

/// A theme as the picker lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Whether it ships with Elaris and no `theme.toml` entry replaces it.
    pub builtin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeBook {
    default: String,
    user: BTreeMap<String, ThemeSpec>,
}

impl Default for ThemeBook {
    fn default() -> Self {
        Self {
            default: presets::DEFAULT_ID.to_owned(),
            user: BTreeMap::new(),
        }
    }
}

impl ThemeBook {
    pub fn new(default: impl Into<String>, user: BTreeMap<String, ThemeSpec>) -> Self {
        Self {
            default: default.into(),
            user,
        }
    }

    /// The theme every space without its own shows.
    pub fn default_id(&self) -> &str {
        &self.default
    }

    /// This book with `id` as its default, for drawing something as a space would.
    pub fn with_default(&self, id: &str) -> Self {
        Self {
            default: id.to_owned(),
            user: self.user.clone(),
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.user.contains_key(id) || presets::get(id).is_some()
    }

    /// `id` with every `extends` followed, or `None` when it, or something it extends, is
    /// unknown or the chain loops.
    pub fn spec(&self, id: &str) -> Option<ThemeSpec> {
        self.resolve(id, false, &mut Vec::new())
    }

    /// A user theme named like a preset may extend that preset (`skip_user`).
    fn resolve(
        &self,
        id: &str,
        skip_user: bool,
        seen: &mut Vec<(String, bool)>,
    ) -> Option<ThemeSpec> {
        let key = (id.to_owned(), skip_user);
        if seen.contains(&key) {
            return None;
        }
        let own = (!skip_user)
            .then(|| self.user.get(id))
            .flatten()
            .or_else(|| presets::get(id))?;
        let Some(parent) = own.extends.as_deref() else {
            return Some(own.clone());
        };
        seen.push(key);
        let base = self.resolve(parent, parent == id, seen)?;
        seen.pop();
        Some(base.layered(own))
    }

    /// What the window shows in a space that picked `space_theme`: that theme, replacing the
    /// default. A space that picked none, or a theme since deleted, shows the default, so
    /// removing a theme never leaves a space broken.
    pub fn effective(&self, space_theme: Option<&str>) -> ThemeSpec {
        space_theme
            .and_then(|id| self.spec(id))
            .or_else(|| self.spec(&self.default))
            .unwrap_or_default()
    }

    /// Every theme, presets first in their order, then the user's own.
    pub fn list(&self) -> Vec<ThemeInfo> {
        let info = |id: &str, spec: &ThemeSpec, builtin: bool| ThemeInfo {
            id: id.to_owned(),
            name: spec.name.clone().unwrap_or_else(|| id.to_owned()),
            description: spec.description.clone().unwrap_or_default(),
            builtin,
        };
        let mut list: Vec<ThemeInfo> = presets::all()
            .iter()
            .map(|(id, spec)| match self.user.get(*id) {
                Some(own) => {
                    let mut shown = info(id, own, false);
                    if own.name.is_none() {
                        shown.name = spec.name.clone().unwrap_or_else(|| (*id).to_owned());
                    }
                    shown
                }
                None => info(id, spec, true),
            })
            .collect();
        list.extend(
            self.user
                .iter()
                .filter(|(id, _)| presets::get(id).is_none())
                .map(|(id, spec)| info(id, spec, false)),
        );
        list
    }

    /// Problems with the themes themselves: an unknown or looping `extends`, an unknown default.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (id, own) in &self.user {
            if let Some(parent) = &own.extends
                && self.spec(id).is_none()
            {
                problems.push(if self.contains(parent) {
                    format!("themes.{id}.extends: \"{parent}\" leads back to \"{id}\"")
                } else {
                    format!("themes.{id}.extends: no theme called \"{parent}\"")
                });
            }
        }
        if self.spec(&self.default).is_none() {
            problems.push(format!(
                "default: no theme called \"{}\"; using \"{}\"",
                self.default,
                presets::DEFAULT_ID
            ));
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::AccentColor;
    use crate::theme::spec::{Accent, Mode};

    fn user(entries: &[(&str, &str)]) -> BTreeMap<String, ThemeSpec> {
        entries
            .iter()
            .map(|(id, text)| {
                let document: toml_edit::DocumentMut = text.parse().unwrap();
                let spec = ThemeSpec::from_table(document.as_table(), id, &mut Vec::new());
                ((*id).to_owned(), spec)
            })
            .collect()
    }

    #[test]
    fn extends_starts_from_a_preset_and_overrides_a_field() {
        let book = ThemeBook::new(
            "work",
            user(&[("work", "extends = \"midnight\"\naccent = \"green\"")]),
        );
        let work = book.spec("work").unwrap();
        assert_eq!(work.mode, Some(Mode::Dark));
        assert_eq!(work.accent, Some(Accent::Named(AccentColor::Green)));
        assert!(work.background.is_some());
    }

    #[test]
    fn a_user_theme_can_extend_the_preset_it_shadows() {
        let book = ThemeBook::new(
            "midnight",
            user(&[("midnight", "extends = \"midnight\"\ngrain = 0")]),
        );
        let spec = book.spec("midnight").unwrap();
        assert_eq!(spec.grain, Some(0));
        assert_eq!(spec.mode, Some(Mode::Dark));
        assert!(book.problems().is_empty());
        assert!(
            !book
                .list()
                .iter()
                .find(|t| t.id == "midnight")
                .unwrap()
                .builtin
        );
    }

    #[test]
    fn loops_and_unknown_parents_are_reported_not_followed() {
        let book = ThemeBook::new(
            "a",
            user(&[
                ("a", "extends = \"b\""),
                ("b", "extends = \"a\""),
                ("c", "extends = \"ghost\""),
            ]),
        );
        assert_eq!(book.spec("a"), None);
        assert_eq!(book.spec("c"), None);
        assert_eq!(book.problems().len(), 4, "{:?}", book.problems());
    }

    #[test]
    fn a_space_theme_replaces_the_default_and_unknown_ids_fall_back() {
        let book = ThemeBook::new("midnight", BTreeMap::new());
        let own = book.effective(Some("paper"));
        assert_eq!(own.mode, Some(Mode::Light));
        assert_eq!(book.effective(Some("deleted")), book.effective(None));
        assert_eq!(book.effective(None).mode, Some(Mode::Dark));
        // A space can opt out of a themed default by picking the plain preset.
        assert!(book.effective(Some("elaris")).is_blank());
    }

    #[test]
    fn the_list_puts_presets_first_then_custom_themes() {
        let book = ThemeBook::new("elaris", user(&[("work", "name = \"Work\"")]));
        let list = book.list();
        assert_eq!(list.first().unwrap().id, "elaris");
        assert_eq!(list.last().unwrap().name, "Work");
        assert!(list.iter().take(list.len() - 1).all(|theme| theme.builtin));
    }
}
