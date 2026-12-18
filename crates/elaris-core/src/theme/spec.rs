// SPDX-License-Identifier: GPL-3.0-only

//! One theme, as a handful of choices. A theme is a *spec*: every field is optional, and a
//! field left out keeps whatever lies beneath the theme (see [`super::Look`] for the order).
//! The interface derives its forty-odd colours from these seeds, so contrast and glass keep
//! working however a theme is edited; [`TOKENS`] lets a theme still pin a single colour.

use std::collections::BTreeMap;

use toml_edit::{Item, Table};

use super::color::Rgba;
use crate::appearance::{AccentColor, GlassStyle};

/// The colour tokens a theme may pin in `[overrides]`, named as the interface names them.
pub const TOKENS: &[&str] = &[
    "window",
    "page",
    "text",
    "text_muted",
    "icon",
    "accent",
    "separator",
    "address_field",
    "control_border",
    "focus",
    "danger",
    "selection",
    "hover",
    "press",
    "tab_active",
    "tab_drag",
    "overlay_panel",
    "overlay_border",
    "overlay_selected",
];

/// Whether the interface draws light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Follow the system, or the brightness of the window colour when a theme gives one.
    Auto,
    Light,
    Dark,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Light, Self::Dark];

    pub fn config_key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_config_key(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.config_key() == value)
    }
}

/// The interface's accent: one of the named swatches or any colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Named(AccentColor),
    Custom(Rgba),
}

impl Accent {
    pub fn parse(value: &str) -> Option<Self> {
        AccentColor::from_config_key(value)
            .map(Self::Named)
            .or_else(|| Rgba::parse(value).map(Self::Custom))
    }
}

/// A part of the look that Settings can edit and a theme can also decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Accent,
    Background,
    Glass,
    GlassStyle,
    Tint,
    Grain,
}

/// A theme's choices. `None` means "not this theme's call".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeSpec {
    pub name: Option<String>,
    pub description: Option<String>,
    /// The theme this one starts from, by id; its fields apply first.
    pub extends: Option<String>,
    pub mode: Option<Mode>,
    pub accent: Option<Accent>,
    /// The window's colour, at the top when there is a `gradient_to`.
    pub background: Option<Rgba>,
    /// How much of the colour shows, 0 through 100.
    pub background_strength: Option<u8>,
    /// A second colour the window fades to, top to bottom.
    pub gradient_to: Option<Rgba>,
    pub glass: Option<bool>,
    pub glass_style: Option<GlassStyle>,
    /// How much of the colour covers the glass, 0 through 100.
    pub tint: Option<u8>,
    /// Still noise over the window, 0 (off) through 100.
    pub grain: Option<u8>,
    /// Single colours, by [`TOKENS`] name.
    pub overrides: BTreeMap<String, Rgba>,
}

impl ThemeSpec {
    /// `self` with every field `over` sets laid on top of it.
    pub fn layered(mut self, over: &ThemeSpec) -> ThemeSpec {
        macro_rules! take {
            ($($field:ident),*) => {$(
                if over.$field.is_some() {
                    self.$field = over.$field.clone();
                }
            )*};
        }
        take!(
            name,
            description,
            mode,
            accent,
            background,
            background_strength,
            gradient_to,
            glass,
            glass_style,
            tint,
            grain
        );
        self.overrides
            .extend(over.overrides.iter().map(|(k, v)| (k.clone(), *v)));
        self.extends = None;
        self
    }

    /// Whether the theme decides `field`, so a change to its setting would not show.
    pub fn sets(&self, field: Field) -> bool {
        match field {
            Field::Accent => self.accent.is_some(),
            Field::Background => {
                self.background.is_some()
                    || self.background_strength.is_some()
                    || self.gradient_to.is_some()
            }
            Field::Glass => self.glass.is_some(),
            Field::GlassStyle => self.glass_style.is_some(),
            Field::Tint => self.tint.is_some(),
            Field::Grain => self.grain.is_some(),
        }
    }

    /// Whether the theme chooses nothing at all, so the quick settings show through.
    pub fn is_blank(&self) -> bool {
        let Self {
            name: _,
            description: _,
            extends,
            mode,
            accent,
            background,
            background_strength,
            gradient_to,
            glass,
            glass_style,
            tint,
            grain,
            overrides,
        } = self;
        extends.is_none()
            && mode.is_none()
            && accent.is_none()
            && background.is_none()
            && background_strength.is_none()
            && gradient_to.is_none()
            && glass.is_none()
            && glass_style.is_none()
            && tint.is_none()
            && grain.is_none()
            && overrides.is_empty()
    }

    /// Reads a theme from a TOML table. Bad values are reported in `issues` as
    /// `"{context}.{key}: …"` and skipped, so one typo doesn't discard the theme.
    pub fn from_table(table: &Table, context: &str, issues: &mut Vec<String>) -> ThemeSpec {
        let mut spec = ThemeSpec::default();
        macro_rules! bad {
            ($key:expr, $expected:expr) => {
                issues.push(format!("{context}.{}: expected {}", $key, $expected))
            };
        }
        for (key, item) in table {
            match key {
                "name" | "description" | "extends" => match item.as_str() {
                    Some(text) if !text.trim().is_empty() => {
                        let text = Some(text.trim().to_owned());
                        match key {
                            "name" => spec.name = text,
                            "description" => spec.description = text,
                            _ => spec.extends = text,
                        }
                    }
                    _ => bad!(key, "a non-empty string"),
                },
                "mode" => match item.as_str().and_then(Mode::from_config_key) {
                    Some(mode) => spec.mode = Some(mode),
                    None => bad!(key, "auto, light or dark"),
                },
                "accent" => match item.as_str().and_then(Accent::parse) {
                    Some(accent) => spec.accent = Some(accent),
                    None => bad!(key, "blue, purple, pink, orange, green, gray or #rrggbb"),
                },
                "background" | "gradient_to" => match item.as_str().and_then(Rgba::parse) {
                    Some(color) => {
                        if key == "background" {
                            spec.background = Some(color);
                        } else {
                            spec.gradient_to = Some(color);
                        }
                    }
                    None => bad!(key, "a colour like #1b2540"),
                },
                "glass" => match item.as_bool() {
                    Some(on) => spec.glass = Some(on),
                    None => bad!(key, "true or false"),
                },
                "glass_style" => match item.as_str().and_then(GlassStyle::from_config_key) {
                    Some(style) => spec.glass_style = Some(style),
                    None => bad!(key, "frosted or liquid"),
                },
                "background_strength" | "tint" | "grain" => {
                    match item.as_integer().filter(|n| (0..=100).contains(n)) {
                        Some(n) => {
                            let n = Some(n as u8);
                            match key {
                                "background_strength" => spec.background_strength = n,
                                "tint" => spec.tint = n,
                                _ => spec.grain = n,
                            }
                        }
                        None => bad!(key, "a whole number from 0 to 100"),
                    }
                }
                "overrides" => match item {
                    Item::Table(colours) => read_overrides(colours, context, &mut spec, issues),
                    _ => issues.push(format!("{context}.overrides: expected a table")),
                },
                other => issues.push(format!("{context}.{other}: unknown key")),
            }
        }
        spec
    }
}

fn read_overrides(table: &Table, context: &str, spec: &mut ThemeSpec, issues: &mut Vec<String>) {
    for (token, item) in table {
        if !TOKENS.contains(&token) {
            issues.push(format!(
                "{context}.overrides.{token}: unknown colour; expected one of {}",
                TOKENS.join(", ")
            ));
        } else if let Some(color) = item.as_str().and_then(Rgba::parse) {
            spec.overrides.insert(token.to_owned(), color);
        } else {
            issues.push(format!(
                "{context}.overrides.{token}: expected a colour like #1b2540"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use toml_edit::DocumentMut;

    fn parse(text: &str) -> (ThemeSpec, Vec<String>) {
        let document: DocumentMut = text.parse().unwrap();
        let mut issues = Vec::new();
        let spec = ThemeSpec::from_table(document.as_table(), "t", &mut issues);
        (spec, issues)
    }

    #[test]
    fn reads_every_field() {
        let (spec, issues) = parse(
            r##"
name = "Work"
extends = "paper"
mode = "dark"
accent = "#3b82f6"
background = "#1b2540"
background_strength = 70
gradient_to = "#0b1020"
glass = false
glass_style = "liquid"
tint = 35
grain = 20
[overrides]
text = "#eeeeee"
"##,
        );
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(spec.mode, Some(Mode::Dark));
        assert_eq!(
            spec.accent,
            Some(Accent::Custom(Rgba::rgb(0x3b, 0x82, 0xf6)))
        );
        assert_eq!(spec.glass_style, Some(GlassStyle::Liquid));
        assert_eq!(spec.overrides["text"], Rgba::rgb(0xee, 0xee, 0xee));
        assert_eq!((spec.tint, spec.grain), (Some(35), Some(20)));
    }

    #[test]
    fn a_bad_value_is_reported_and_the_rest_still_applies() {
        let (spec, issues) = parse(
            "mode = \"neon\"\naccent = \"green\"\ntint = 400\nbackground = \"blue\"\nwobble = 1\n[overrides]\ntext = \"#12\"\nnope = \"#fff\"\n",
        );
        assert_eq!(spec.accent, Some(Accent::Named(AccentColor::Green)));
        assert_eq!(spec.mode, None);
        assert_eq!(spec.tint, None);
        assert_eq!(spec.background, None);
        assert!(spec.overrides.is_empty());
        assert_eq!(issues.len(), 6, "{issues:#?}");
        assert!(issues.iter().all(|issue| issue.starts_with("t.")));
    }

    #[test]
    fn layering_replaces_only_what_the_top_sets() {
        let (base, _) =
            parse("accent = \"pink\"\ntint = 10\n[overrides]\ntext = \"#111\"\nicon = \"#222\"\n");
        let (top, _) = parse("tint = 60\n[overrides]\nicon = \"#333\"\n");
        let merged = base.layered(&top);
        assert_eq!(merged.accent, Some(Accent::Named(AccentColor::Pink)));
        assert_eq!(merged.tint, Some(60));
        assert_eq!(merged.overrides["text"], Rgba::rgb(0x11, 0x11, 0x11));
        assert_eq!(merged.overrides["icon"], Rgba::rgb(0x33, 0x33, 0x33));
    }

    #[test]
    fn a_theme_reports_the_settings_it_decides() {
        let (spec, _) = parse("accent = \"pink\"\ngradient_to = \"#000\"");
        assert!(spec.sets(Field::Accent) && spec.sets(Field::Background));
        assert!(!spec.sets(Field::Glass) && !spec.sets(Field::Grain));
    }

    #[test]
    fn an_empty_theme_is_blank() {
        assert!(parse("name = \"x\"").0.is_blank());
        assert!(!parse("grain = 0").0.is_blank());
    }
}
