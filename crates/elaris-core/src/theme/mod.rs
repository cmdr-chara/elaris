// SPDX-License-Identifier: GPL-3.0-only

//! Themes: the look of the window as a few seeds (a mode, colours, an accent, glass and
//! grain), chosen from the presets or written in `theme.toml`, per window and per space.
//!
//! The look at any moment is built from four layers, each setting only what it names:
//!
//! 1. the built-in defaults,
//! 2. `[appearance]` in `config.toml`, which Settings > Appearance and Customize edit,
//! 3. the default theme from `theme.toml` (or the space's own theme, which replaces it).
//!
//! The first preset, `elaris`, names nothing, so with it chosen the second layer is the look.

mod book;
mod color;
pub mod file;
pub mod presets;
mod spec;

use std::collections::BTreeMap;
use std::sync::Arc;

pub use book::{ThemeBook, ThemeInfo};
pub use color::Rgba;
pub use spec::{Accent, Field, Mode, TOKENS, ThemeSpec};

use crate::appearance::{AccentColor, BackgroundColor, GlassStyle};
use crate::settings::Settings;

/// Everything the interface needs to draw the window's look, once a theme is laid over the
/// settings. Cheap to clone: the pinned colours are shared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub mode: Mode,
    pub accent: Accent,
    pub glass_enabled: bool,
    pub glass_style: GlassStyle,
    pub tint_opacity: u8,
    pub background: Option<BackgroundColor>,
    pub background_opacity: u8,
    /// The window fades to this from `background`, top to bottom. Needs a `background`.
    pub gradient_to: Option<BackgroundColor>,
    pub grain_enabled: bool,
    pub grain: u8,
    pub overrides: Arc<BTreeMap<String, Rgba>>,
}

impl Look {
    /// The settings' own appearance with `spec` laid over it.
    pub fn new(settings: &Settings, spec: &ThemeSpec) -> Self {
        let colour = |rgba: Rgba| {
            BackgroundColor::from_hex(&format!("#{:02x}{:02x}{:02x}", rgba.r, rgba.g, rgba.b))
        };
        let background = spec
            .background
            .and_then(colour)
            .or(settings.background_color);
        Self {
            mode: spec.mode.unwrap_or(Mode::Auto),
            accent: spec.accent.unwrap_or(Accent::Named(settings.accent_color)),
            glass_enabled: spec.glass.unwrap_or(settings.glass_enabled),
            glass_style: spec.glass_style.unwrap_or(settings.glass_style),
            tint_opacity: spec.tint.unwrap_or(settings.tint_opacity),
            background,
            background_opacity: spec
                .background_strength
                .unwrap_or(settings.background_opacity),
            gradient_to: spec
                .gradient_to
                .and_then(colour)
                .filter(|_| background.is_some()),
            grain_enabled: spec.grain.map_or(settings.grain_enabled, |grain| grain > 0),
            grain: spec
                .grain
                .filter(|grain| *grain > 0)
                .unwrap_or(settings.grain),
            overrides: Arc::new(spec.overrides.clone()),
        }
    }

    /// The accent as a swatch, when it is one of the named ones.
    pub fn named_accent(&self) -> Option<AccentColor> {
        match self.accent {
            Accent::Named(accent) => Some(accent),
            Accent::Custom(_) => None,
        }
    }
}

impl Settings {
    /// The look in a space that picked `space_theme` (or in the window, with `None`).
    pub fn look(&self, space_theme: Option<&str>) -> Look {
        Look::new(self, &self.themes.effective(space_theme))
    }
}
