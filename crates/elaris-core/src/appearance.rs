// SPDX-License-Identifier: GPL-3.0-only

//! Colour and material choices that shape the browser window.

/// The material behind the window when glass is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassStyle {
    /// The popover vibrancy material.
    Frosted,
    /// The Liquid Glass material on macOS 26 and later.
    #[default]
    Liquid,
}

impl GlassStyle {
    /// Every style, in the order the settings page shows them.
    pub const ALL: [Self; 2] = [Self::Frosted, Self::Liquid];

    pub fn label(self) -> &'static str {
        match self {
            Self::Frosted => "Frosted",
            Self::Liquid => "Liquid",
        }
    }

    pub fn config_key(self) -> &'static str {
        match self {
            Self::Frosted => "frosted",
            Self::Liquid => "liquid",
        }
    }

    pub fn from_config_key(value: &str) -> Option<Self> {
        match value {
            "frosted" => Some(Self::Frosted),
            "liquid" => Some(Self::Liquid),
            _ => None,
        }
    }
}

/// The window's own colour, as hue, saturation and brightness, so dragging through greys keeps
/// the hue a picker shows. Saturation and brightness are in thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundColor {
    /// Tenths of a degree, below 3600.
    pub hue: u16,
    pub saturation: u16,
    pub value: u16,
}

impl Default for BackgroundColor {
    fn default() -> Self {
        Self {
            hue: 2570,
            saturation: 275,
            value: 287,
        }
    }
}

impl BackgroundColor {
    pub const MAX: u16 = 1000;

    /// From a hue in degrees and saturation and brightness from 0 to 1, clamped.
    pub fn from_hsv(hue: f32, saturation: f32, value: f32) -> Self {
        let unit = |v: f32| (v.clamp(0.0, 1.0) * f32::from(Self::MAX)).round() as u16;
        Self {
            hue: (hue.rem_euclid(360.0) * 10.0).round() as u16 % 3600,
            saturation: unit(saturation),
            value: unit(value),
        }
    }

    /// Hue in degrees, then saturation and brightness from 0 to 1.
    pub fn hsv(self) -> (f32, f32, f32) {
        let max = f32::from(Self::MAX);
        (
            f32::from(self.hue % 3600) / 10.0,
            f32::from(self.saturation.min(Self::MAX)) / max,
            f32::from(self.value.min(Self::MAX)) / max,
        )
    }

    /// sRGB channels from 0 to 1.
    pub fn to_srgb(self) -> [f32; 3] {
        let (h, s, v) = self.hsv();
        let channel = |n: f32| {
            let k = (n + h / 60.0) % 6.0;
            v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        [channel(5.0), channel(3.0), channel(1.0)]
    }

    /// `#rrggbb`, as the config file stores it.
    pub fn hex(self) -> String {
        let [r, g, b] = self.to_srgb().map(|c| (c * 255.0).round() as u8);
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// Parses `#rrggbb`. A grey comes back with hue 0.
    pub fn from_hex(code: &str) -> Option<Self> {
        let digits = code.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
        let [r, g, b] = [byte(0)?, byte(2)?, byte(4)?].map(|c| f32::from(c) / 255.0);
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let hue = if delta == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        let saturation = if max == 0.0 { 0.0 } else { delta / max };
        Some(Self::from_hsv(hue, saturation, max))
    }
}

/// The interface accent used for focus, selection and emphasized controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccentColor {
    #[default]
    Blue,
    Purple,
    Pink,
    Orange,
    Green,
    Gray,
}

impl AccentColor {
    /// Every available accent, in the order the settings page shows them.
    pub const ALL: [Self; 6] = [
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Orange,
        Self::Green,
        Self::Gray,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Orange => "Orange",
            Self::Green => "Green",
            Self::Gray => "Gray",
        }
    }

    pub fn config_key(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Orange => "orange",
            Self::Green => "green",
            Self::Gray => "gray",
        }
    }

    pub fn from_config_key(value: &str) -> Option<Self> {
        match value {
            "blue" => Some(Self::Blue),
            "purple" => Some(Self::Purple),
            "pink" => Some(Self::Pink),
            "orange" => Some(Self::Orange),
            "green" => Some(Self::Green),
            "gray" => Some(Self::Gray),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_styles_round_trip_through_config_keys() {
        for style in GlassStyle::ALL {
            assert_eq!(GlassStyle::from_config_key(style.config_key()), Some(style));
        }
        assert_eq!(GlassStyle::default(), GlassStyle::Liquid);
        assert_eq!(GlassStyle::from_config_key("clear"), None);
    }

    #[test]
    fn background_colors_round_trip_through_hex() {
        let purple = BackgroundColor::default();
        assert_eq!(
            BackgroundColor::from_hex(&purple.hex()).unwrap().hex(),
            purple.hex()
        );
        assert_eq!(
            BackgroundColor::from_hex("#ff0000").unwrap().hsv(),
            (0.0, 1.0, 1.0)
        );
        assert_eq!(BackgroundColor::from_hex("#00ff00").unwrap().hue, 1200);
        assert_eq!(BackgroundColor::from_hsv(-120.0, 2.0, 0.5).hue, 2400);
        assert_eq!(BackgroundColor::from_hex("#808080").unwrap().saturation, 0);
        assert_eq!(BackgroundColor::from_hex("3366ff"), None);
        assert_eq!(BackgroundColor::from_hex("#33é6ff"), None);
        assert_eq!(BackgroundColor::from_hex("#+f+0+0"), None);
    }

    #[test]
    fn default_background_color_matches_the_customize_preset() {
        assert_eq!(
            BackgroundColor::default(),
            BackgroundColor::from_hsv(257.0, 0.275, 0.287)
        );
    }

    #[test]
    fn accent_colors_have_unique_config_keys_and_labels() {
        let accents = AccentColor::ALL;
        for (index, accent) in accents.into_iter().enumerate() {
            assert_eq!(
                AccentColor::from_config_key(accent.config_key()),
                Some(accent)
            );
            assert!(!accent.label().is_empty());
            assert!(!accents[index + 1..].contains(&accent));
        }
        assert_eq!(AccentColor::default(), AccentColor::Blue);
        assert_eq!(AccentColor::from_config_key("invalid"), None);
    }
}
