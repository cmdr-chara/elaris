// SPDX-License-Identifier: GPL-3.0-only

//! The interface's colours and measurements, in one place. Every colour the interface draws is
//! a token of [`Theme`], named for what it is for, with a light and a dark value here; sizes
//! build on Rune's spacing and radius scales.

use elaris_ui::tok::{motion, radius, space};
use elaris_ui::{Anim, Curve, Easing, Side, Spring, SpringPair, Transition};
use elaris_ui::{Color, oklch, oklcha};
use elaris_ui_kit::{Kit, PaletteFocus, PaletteSeed};

use elaris_core::appearance::{AccentColor, BackgroundColor, GlassStyle};
use elaris_core::settings::Settings;
use elaris_core::theme::{Accent, Look, Mode, Rgba};
use elaris_session::folder_style::FolderColor;

/// The hue every neutral leans toward, a cool grey.
const HUE: f32 = 265.0;
/// Maximum tint over macOS glass; the frost material supplies the rest.
const GLASS_MAX_TINT: f32 = 0.55;
/// Wayland blur is untinted. Leave some backdrop visible even at maximum tint.
const WAYLAND_MAX_TINT: f32 = 0.85;
/// Native internal pages sit just above the window tint while still letting glass show through.
const INTERNAL_PAGE_OPACITY_BOOST: f32 = 0.08;
/// The most opaque the selected tab and the address field get over glass, at full blur.
const GLASS_MAX_CHROME_ALPHA: f32 = 0.7;
const GLASS_MAX_FIELD_ALPHA: f32 = 0.55;
/// With a colour of the user's own, the interface turns dark below this OKLab lightness of the
/// window it makes.
const DARK_BELOW_LIGHTNESS: f32 = 0.62;
/// How much of the window colour's chroma its neutrals take on, and the most they take.
const COLOR_NEUTRAL_CHROMA: f32 = 0.3;
const COLOR_NEUTRAL_CHROMA_MAX: f32 = 0.04;
/// How much of that copy and icons take on.
const INK_TINT: f32 = 0.35;
/// With the system's Increase Contrast on, borders and hairlines are drawn in the text colour at
/// these strengths, enough to meet 4.5:1 and 3:1 against every surface.
const INCREASED_CONTRAST_BORDER: f32 = 0.85;
const INCREASED_CONTRAST_SEPARATOR: f32 = 0.75;

thread_local! {
    /// Whether the system asks for more contrast. The preference is the user's, not a window's,
    /// so the view records it once per build and every theme derived after reads it.
    static INCREASED_CONTRAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the window's compositor blurs what is behind it (Wayland `ext_background_effect_v1`
    /// or KDE blur). It can change while running, so the view records it once per build.
    static COMPOSITOR_BLUR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Records the system's Increase Contrast (macOS), high contrast (Windows, GNOME) preference for
/// the themes built from now on. Call it at the top of each window's view.
pub(crate) fn follow_system_contrast(increased: bool) {
    INCREASED_CONTRAST.set(increased);
}

/// Records whether the compositor can blur behind the window, for the themes built from now on.
/// Call it at the top of each window's view.
pub(crate) fn follow_compositor_blur(supported: bool) {
    COMPOSITOR_BLUR.set(supported);
}

#[derive(Clone)]
pub(crate) struct Theme {
    /// Whether the interface draws dark: the appearance setting, or the window colour's call.
    pub(crate) dark: bool,
    /// The window behind the sidebar and around the page.
    pub(crate) window: Color,
    /// Where the window fades to, top to bottom, when the theme has a gradient.
    pub(crate) window_to: Option<Color>,
    /// The page's container, seen before a page draws.
    pub(crate) page: Color,
    /// Background for Elaris pages, slightly more opaque than the window tint.
    pub(crate) internal_page: Color,
    /// Soft surface behind cohesive settings groups. It thins with the window tint so glass
    /// reads through it.
    pub(crate) settings_surface: Color,
    /// The settings sidebar and cards, raised above `settings_surface` and as translucent.
    pub(crate) settings_panel: Color,
    /// Hairlines between rows inside a grouped surface.
    pub(crate) separator: Color,
    pub(crate) text: Color,
    /// Labels that matter less: inactive tabs, the status line, placeholders.
    pub(crate) text_muted: Color,
    pub(crate) icon: Color,
    /// The selected colour for emphasized controls and indicators.
    pub(crate) accent: Color,
    /// Development build chip colours, shared by the About page in both appearance modes.
    pub(crate) build_badge_dev_fill: Color,
    pub(crate) build_badge_dev_text: Color,
    /// Alpha build chip colours, matching the blue brand mark.
    pub(crate) build_badge_alpha_fill: Color,
    pub(crate) build_badge_alpha_text: Color,
    pub(crate) build_badge_edge: Color,
    /// The window controls at rest, before the pointer fades the native ones in on macOS.
    #[cfg(not(elaris_ui = "linux"))]
    pub(crate) window_control: Color,
    /// Background of the sidebar address field.
    pub(crate) address_field: Color,
    pub(crate) control_border: Color,
    pub(crate) focus: Color,
    /// Borders and copy for a problem the user should fix, such as conflicting shortcuts.
    pub(crate) danger: Color,
    pub(crate) selection: Color,
    /// Overlays on buttons and rows under the pointer, and while pressed.
    pub(crate) hover: Color,
    pub(crate) press: Color,
    /// The active tab, raised above the sidebar.
    pub(crate) tab_active: Color,
    pub(crate) tab_active_shadow: Color,
    /// A tab lifted for a reorder, including inactive tabs.
    pub(crate) tab_drag: Color,
    /// A quiet mark for the current tab drop slot.
    pub(crate) tab_drop_indicator: Color,
    /// The dim layer and raised surface of the omnibox.
    pub(crate) overlay_scrim: Color,
    pub(crate) overlay_panel: Color,
    /// The omnibox panel's tint over its blur, where it frosts instead of drawing Liquid Glass.
    pub(crate) overlay_glass: Color,
    pub(crate) overlay_border: Color,
    pub(crate) overlay_shadow: Color,
    pub(crate) overlay_selected: Color,
    /// A translucent well on an overlay, such as a chip or file tile, that lets its glass show.
    pub(crate) overlay_well: Color,
    /// The band behind a menu's header, and the buttons in the body below it.
    pub(crate) overlay_header: Color,
    pub(crate) overlay_control: Color,
    pub(crate) overlay_control_hover: Color,
    /// How faint a control that can't be used now is.
    pub(crate) disabled_opacity: f32,
}

impl Theme {
    /// A folder icon's ink on the sidebar: its chosen colour, or the sidebar's muted icon colour.
    /// It keeps 3:1 on the window's own colour, under a row's hover and a hovered folder's tint.
    pub(crate) fn folder_ink(&self, color: Option<FolderColor>) -> Color {
        let window = self.window.alpha(1.0);
        let tinted = paint(self.hover.alpha(self.hover.a * 0.75), window);
        let surfaces = [window, paint(self.hover, window), paint(self.hover, tinted)];
        color.map_or(self.text_muted, |color| {
            folder_ink_on(color, self.dark, &surfaces)
        })
    }

    /// A folder colour in the Customize Folder picker, at rest, hovered and chosen.
    pub(crate) fn folder_picker_ink(&self, color: Option<FolderColor>) -> Color {
        let panel = self.overlay_panel;
        let surfaces = [
            panel,
            paint(self.hover, panel),
            paint(self.overlay_selected, panel),
        ];
        color.map_or(self.text_muted, |color| {
            folder_ink_on(color, self.dark, &surfaces)
        })
    }

    /// This theme for someone who asked the system for more contrast: copy that matters less reads
    /// as strongly as body copy, icons and the focus ring take the text colour, and borders and
    /// hairlines are drawn in it rather than a faint tint. Every colour stays a token, so the
    /// identity (surfaces, accent fills, glass) is untouched.
    fn with_increased_contrast(mut self) -> Theme {
        let ink = self.text.alpha(1.0);
        self.text_muted = ink;
        self.icon = ink;
        self.focus = ink;
        self.control_border = ink.alpha(INCREASED_CONTRAST_BORDER);
        self.overlay_border = ink.alpha(INCREASED_CONTRAST_BORDER);
        self.separator = ink.alpha(INCREASED_CONTRAST_SEPARATOR);
        self
    }

    /// Pins the colours a theme names, over what its seeds derived.
    fn pin(&mut self, pinned: &std::collections::BTreeMap<String, Rgba>) {
        for (name, rgba) in pinned {
            if let Some(slot) = self.token_mut(name) {
                *slot = color_of(*rgba);
            }
        }
    }

    /// The colour token a theme file calls `name`; the names are `elaris_core::theme::TOKENS`.
    fn token_mut(&mut self, name: &str) -> Option<&mut Color> {
        Some(match name {
            "window" => &mut self.window,
            "page" => &mut self.page,
            "text" => &mut self.text,
            "text_muted" => &mut self.text_muted,
            "icon" => &mut self.icon,
            "accent" => &mut self.accent,
            "separator" => &mut self.separator,
            "address_field" => &mut self.address_field,
            "control_border" => &mut self.control_border,
            "focus" => &mut self.focus,
            "danger" => &mut self.danger,
            "selection" => &mut self.selection,
            "hover" => &mut self.hover,
            "press" => &mut self.press,
            "tab_active" => &mut self.tab_active,
            "tab_drag" => &mut self.tab_drag,
            "overlay_panel" => &mut self.overlay_panel,
            "overlay_border" => &mut self.overlay_border,
            "overlay_selected" => &mut self.overlay_selected,
            _ => return None,
        })
    }

    pub(crate) fn kit(&self, surface: Color) -> Kit {
        let mut kit = Kit::from_palette_focus(
            PaletteSeed {
                bg: surface,
                fg: self.text,
                accent: self.accent,
            },
            PaletteFocus::Custom(self.focus),
        );
        // Kit uses faint text for informational labels and shortcuts as well as disabled items.
        kit.c.text_faint = self.text_muted;
        kit.c.text_muted = self.text_muted;
        kit.c.text_weak = self.text_muted;
        kit.c.icon_muted = self.icon;
        kit.c.icon_faint = self.icon;
        kit.c.hover = self.hover;
        kit.c.pressed = self.press;
        kit.metrics.dialog = Some(elaris_ui_kit::DialogMetrics {
            radius: radius::LG,
            padding: DIALOG_INSET,
            title: Some(DIALOG_TITLE),
        });
        kit
    }
}

/// The palette for a dark or light interface, as the appearance setting alone makes it.
#[cfg(test)]
pub(crate) fn palette(
    dark: bool,
    glass_enabled: bool,
    tint_opacity: u8,
    accent_choice: AccentColor,
) -> Theme {
    let alpha = if glass_enabled {
        f32::from(tint_opacity.min(100)) / 100.0
    } else {
        1.0
    };
    tinted(
        dark,
        alpha,
        glass_enabled,
        Neutral::default(),
        Accent::Named(accent_choice),
    )
}

/// The theme the interface draws with in the window's default theme. Without a colour of the
/// user's own it follows the system. With one, the window takes the colour as strongly as
/// `background_opacity` says, the interface turns dark or light with the result, and its
/// neutrals lean toward the colour's hue. Either way the glass shows through as `tint_opacity`
/// lets it. Callers that know the space on screen use [`for_look`] with its own look.
pub(crate) fn for_settings(settings: &Settings, system_dark: bool) -> Theme {
    for_look(&settings.look(None), system_dark)
}

/// The theme for a resolved [`Look`]: the settings and the chosen theme laid together.
pub(crate) fn for_look(look: &Look, system_dark: bool) -> Theme {
    let mut theme = resolved(look, system_dark);
    theme.pin(&look.overrides);
    if INCREASED_CONTRAST.get() {
        theme.with_increased_contrast()
    } else {
        theme
    }
}

/// Glass over a web page can have the opposite contrast to the browser window.
pub(crate) fn toolbar_theme(look: &Look, background: Color) -> Theme {
    let dark = background.to_oklab()[0] < DARK_BELOW_LIGHTNESS;
    let mut theme = tinted(
        dark,
        window_alpha(look),
        glass(look),
        Neutral::default(),
        look.accent,
    );
    theme.pin(&look.overrides);
    if INCREASED_CONTRAST.get() {
        theme.with_increased_contrast()
    } else {
        theme
    }
}

fn resolved(look: &Look, system_dark: bool) -> Theme {
    let forced = match look.mode {
        Mode::Auto => None,
        Mode::Light => Some(false),
        Mode::Dark => Some(true),
    };
    let alpha = window_alpha(look);
    let Some(picked) = look.background else {
        return tinted(
            forced.unwrap_or(system_dark),
            alpha,
            glass(look),
            Neutral::default(),
            look.accent,
        );
    };
    let strength = f32::from(look.background_opacity.min(100)) / 100.0;
    let base = tinted(
        forced.unwrap_or(system_dark),
        1.0,
        false,
        Neutral::default(),
        look.accent,
    );
    let window = base.window.mix(background_color(picked), strength);
    let window_to = look
        .gradient_to
        .map(|to| base.window.mix(background_color(to), strength));
    let [lightness, a, b, _] = window.to_oklab();
    let neutral = Neutral {
        hue: b.atan2(a).to_degrees().rem_euclid(360.0),
        chroma: (a.hypot(b) * COLOR_NEUTRAL_CHROMA).min(COLOR_NEUTRAL_CHROMA_MAX),
    };
    let mut theme = tinted(
        forced.unwrap_or(lightness < DARK_BELOW_LIGHTNESS),
        alpha,
        glass(look),
        neutral,
        look.accent,
    );
    theme.window = window.alpha(alpha);
    theme.window_to = window_to.map(|to| to.alpha(alpha));
    theme
}

/// Whether the interface draws glass: always on macOS, and on Linux where the compositor blurs
/// behind the window. Elsewhere the window stays opaque whatever the setting says.
pub(crate) fn glass(look: &Look) -> bool {
    look.glass_enabled && (cfg!(elaris_ui = "macos") || COMPOSITOR_BLUR.get())
}

/// Hosts `content` in a native glass surface when `enabled`. Only macOS has one; elsewhere the
/// authored fill and blur stay, so callers need no platform check.
pub(crate) fn native_glass_panel(
    cx: &mut elaris_ui::Cx<crate::app::AppState>,
    enabled: bool,
    key: &'static str,
    radius: f32,
    content: elaris_ui::El,
) -> elaris_ui::El {
    #[cfg(target_os = "macos")]
    if enabled {
        return cx.native_glass(key, radius.round() as u32, content);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (cx, enabled, key, radius);
    content
}

/// How much of the window's tint covers the glass behind it.
pub(crate) fn window_alpha(look: &Look) -> f32 {
    if !glass(look) {
        return 1.0;
    }
    let tint = f32::from(look.tint_opacity.min(100)) / 100.0;
    if cfg!(elaris_ui = "linux") {
        // Reduce visual noise sooner on compositors with a light blur, without losing clear glass
        // at zero. The protocol controls the region, not the blur radius.
        WAYLAND_MAX_TINT * tint * (2.0 - tint)
    } else {
        tint * GLASS_MAX_TINT
    }
}

/// Whether a frosted layer thickens Liquid Glass as the tint rises, so the glass blurs more the
/// more opaque it gets. Compositor blur has one strength, so only macOS layers it.
pub(crate) fn frosts(look: &Look) -> bool {
    cfg!(elaris_ui = "macos") && glass(look) && look.glass_style == GlassStyle::Liquid
}

pub(crate) fn background_color(color: BackgroundColor) -> Color {
    let (hue, saturation, value) = color.hsv();
    elaris_ui_kit::Hsv::new(hue, saturation, value).to_color()
}

/// The hue every neutral leans toward, and how far beyond its own chroma.
#[derive(Clone, Copy)]
struct Neutral {
    hue: f32,
    chroma: f32,
}

impl Default for Neutral {
    fn default() -> Self {
        Self {
            hue: HUE,
            chroma: 0.0,
        }
    }
}

fn tinted(dark: bool, alpha: f32, glass: bool, tint: Neutral, accent_choice: Accent) -> Theme {
    let neutral = |lightness: f32, chroma: f32| oklch(lightness, chroma + tint.chroma, tint.hue);
    // Copy keeps nearly neutral, so it reads the same over any colour.
    let ink =
        |lightness: f32, chroma: f32| oklch(lightness, chroma + tint.chroma * INK_TINT, tint.hue);
    let accent_swatch = accent_of(accent_choice);
    let accent = accent_focus_color(accent_choice, dark);
    let selection = if dark {
        accent_swatch.mix(Color::BLACK, 0.58)
    } else {
        accent_swatch.mix(Color::WHITE, 0.55)
    };
    // Over glass they stay translucent at any blur, so the glass still reads through them.
    let (chrome_ceiling, field_ceiling) = if glass {
        (GLASS_MAX_CHROME_ALPHA, GLASS_MAX_FIELD_ALPHA)
    } else {
        (1.0, 1.0)
    };
    // Keep the field and selected tab distinguishable even with the window tint turned off.
    const MIN_CHROME_ALPHA: f32 = 0.25;
    let chrome_alpha = MIN_CHROME_ALPHA + (chrome_ceiling - MIN_CHROME_ALPHA) * alpha;
    // Fields sit on the window rather than over it, so they follow its translucency closely and
    // let the backdrop read through instead of covering it with a near-solid block.
    const MIN_FIELD_ALPHA: f32 = 0.08;
    let field_alpha = MIN_FIELD_ALPHA + (field_ceiling - MIN_FIELD_ALPHA) * alpha;
    if dark {
        Theme {
            dark,
            window_to: None,
            window: neutral(0.185, 0.004).alpha(alpha),
            page: neutral(0.232, 0.005),
            internal_page: neutral(0.232, 0.005)
                .alpha((alpha + INTERNAL_PAGE_OPACITY_BOOST).min(1.0)),
            settings_surface: neutral(0.255, 0.006).alpha(chrome_alpha),
            settings_panel: neutral(0.255, 0.006).alpha(chrome_alpha),
            separator: oklcha(1.0, 0.0, 0.0, 0.07),
            text: ink(0.955, 0.003),
            text_muted: ink(0.81, 0.008),
            icon: ink(0.82, 0.006),
            accent,
            build_badge_dev_fill: oklch(0.85, 0.18, 90.0),
            build_badge_dev_text: neutral(0.24, 0.012),
            build_badge_alpha_fill: oklch(0.74, 0.14, 255.0),
            build_badge_alpha_text: oklch(0.22, 0.06, 255.0),
            build_badge_edge: oklch(1.0, 0.0, 0.0).alpha(0.5),
            #[cfg(not(elaris_ui = "linux"))]
            window_control: oklcha(1.0, 0.0, 0.0, 0.16),
            address_field: neutral(0.262, 0.006).alpha(field_alpha),
            control_border: neutral(0.56, 0.015),
            focus: accent,
            danger: oklch(0.72, 0.16, 25.0),
            selection,
            hover: neutral(0.66, 0.008).alpha(0.08),
            press: neutral(0.66, 0.008).alpha(0.13),
            tab_active: neutral(0.36, 0.009).alpha(chrome_alpha),
            tab_active_shadow: oklcha(0.0, 0.0, 0.0, 0.3),
            tab_drag: neutral(0.32, 0.009).alpha(chrome_alpha),
            tab_drop_indicator: accent,
            overlay_scrim: oklcha(0.0, 0.0, 0.0, 0.16),
            overlay_panel: neutral(0.255, 0.006),
            overlay_glass: neutral(0.255, 0.006).alpha(OVERLAY_GLASS_ALPHA),
            overlay_border: oklcha(1.0, 0.0, 0.0, 0.11),
            overlay_shadow: oklcha(0.0, 0.0, 0.0, 0.55),
            overlay_selected: accent.alpha(0.055),
            overlay_well: oklcha(1.0, 0.0, 0.0, 0.015),
            overlay_header: neutral(0.215, 0.005),
            overlay_control: oklcha(1.0, 0.0, 0.0, 0.055),
            overlay_control_hover: oklcha(1.0, 0.0, 0.0, 0.1),
            disabled_opacity: 0.35,
        }
    } else {
        Theme {
            dark,
            window_to: None,
            window: neutral(0.956, 0.007).alpha(alpha),
            page: oklch(1.0, 0.0, 0.0),
            internal_page: oklch(1.0, 0.0, 0.0)
                .alpha((alpha + INTERNAL_PAGE_OPACITY_BOOST).min(1.0)),
            settings_surface: neutral(0.971, 0.005).alpha(chrome_alpha),
            settings_panel: neutral(0.995, 0.002).alpha(chrome_alpha),
            separator: neutral(0.2, 0.02).alpha(0.08),
            text: ink(0.2, 0.008),
            text_muted: ink(0.38, 0.016),
            icon: ink(0.32, 0.01),
            accent,
            build_badge_dev_fill: oklch(0.85, 0.18, 90.0),
            build_badge_dev_text: neutral(0.24, 0.012),
            build_badge_alpha_fill: oklch(0.74, 0.14, 255.0),
            build_badge_alpha_text: oklch(0.22, 0.06, 255.0),
            build_badge_edge: oklch(1.0, 0.0, 0.0).alpha(0.5),
            #[cfg(not(elaris_ui = "linux"))]
            window_control: neutral(0.2, 0.02).alpha(0.16),
            address_field: neutral(0.929, 0.006).alpha(field_alpha),
            control_border: neutral(0.55, 0.015),
            focus: accent,
            danger: oklch(0.55, 0.2, 27.0),
            selection,
            hover: neutral(0.2, 0.02).alpha(0.06),
            press: neutral(0.2, 0.02).alpha(0.1),
            tab_active: oklch(1.0, 0.0, 0.0).alpha(chrome_alpha),
            tab_active_shadow: neutral(0.2, 0.02).alpha(0.18),
            tab_drag: neutral(0.968, 0.009).alpha(chrome_alpha),
            tab_drop_indicator: accent,
            overlay_scrim: neutral(0.2, 0.02).alpha(0.12),
            overlay_panel: neutral(0.995, 0.002),
            overlay_glass: neutral(0.995, 0.002).alpha(OVERLAY_GLASS_ALPHA),
            overlay_border: neutral(0.2, 0.02).alpha(0.12),
            overlay_shadow: neutral(0.2, 0.02).alpha(0.2),
            overlay_selected: accent.alpha(0.13),
            overlay_well: neutral(0.2, 0.02).alpha(0.05),
            overlay_header: neutral(0.955, 0.005),
            overlay_control: neutral(0.2, 0.02).alpha(0.05),
            overlay_control_hover: neutral(0.2, 0.02).alpha(0.09),
            disabled_opacity: 0.3,
        }
    }
}

/// Accent swatches and semantic accent tokens share one palette.
pub(crate) fn accent_color(accent: AccentColor) -> Color {
    let (lightness, chroma, hue) = accent_values(accent);
    oklch(lightness, chroma, hue)
}

/// How far a light page's selection mixes the accent toward white. Ladybird turns the opaque
/// result into the most transparent colour that looks the same over white, as macOS does.
const PAGE_SELECTION_LIGHT_MIX: f32 = 0.7;
/// A dark page's selection: the accent at this opacity, so text stays readable through it.
const PAGE_SELECTION_DARK_ALPHA: f32 = 0.6;

/// The page text selection colours for this accent, as `0xAARRGGBB` for light and dark pages.
pub(crate) fn page_selection_colors(accent: Accent) -> (u32, u32) {
    let swatch = accent_of(accent);
    let argb = |color: Color| {
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
        channel(color.a) << 24 | channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b)
    };
    let light = swatch.mix(Color::WHITE, PAGE_SELECTION_LIGHT_MIX);
    let dark = Color {
        a: PAGE_SELECTION_DARK_ALPHA,
        ..swatch
    };
    (argb(light), argb(dark))
}

/// The swatch of a named or custom accent.
pub(crate) fn accent_of(accent: Accent) -> Color {
    match accent {
        Accent::Named(named) => accent_color(named),
        Accent::Custom(rgba) => color_of(rgba),
    }
}

pub(crate) fn color_of(rgba: Rgba) -> Color {
    let [r, g, b, a] = rgba.to_unit();
    Color { r, g, b, a }
}

fn accent_focus_color(accent: Accent, dark: bool) -> Color {
    let lightness = if dark { 0.72 } else { 0.55 };
    let (chroma, hue) = match accent {
        Accent::Named(named) => {
            let (_, chroma, hue) = accent_values(named);
            (chroma, hue)
        }
        Accent::Custom(rgba) => {
            let [_, a, b, _] = color_of(rgba).to_oklab();
            (a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
        }
    };
    oklch(lightness, chroma, hue)
}

fn accent_values(accent: AccentColor) -> (f32, f32, f32) {
    match accent {
        AccentColor::Blue => (0.67, 0.19, 255.0),
        AccentColor::Purple => (0.67, 0.16, 300.0),
        AccentColor::Pink => (0.67, 0.18, 350.0),
        AccentColor::Orange => (0.69, 0.15, 62.0),
        AccentColor::Green => (0.67, 0.16, 150.0),
        AccentColor::Gray => (0.65, 0.015, HUE),
    }
}

/// A folder icon's colour. Light and dark share chroma and hue; dark runs lighter so every colour
/// reads the same against its sidebar.
fn folder_color(color: FolderColor, dark: bool) -> Color {
    let (light, dark_lightness, chroma, hue) = match color {
        FolderColor::Red => (0.58, 0.74, 0.17, 25.0),
        FolderColor::Orange => (0.62, 0.78, 0.15, 58.0),
        FolderColor::Yellow => (0.60, 0.86, 0.13, 92.0),
        FolderColor::Green => (0.58, 0.76, 0.14, 150.0),
        FolderColor::Teal => (0.58, 0.76, 0.1, 195.0),
        FolderColor::Blue => (0.58, 0.74, 0.15, 255.0),
        FolderColor::Purple => (0.58, 0.74, 0.15, 300.0),
        FolderColor::Pink => (0.6, 0.76, 0.16, 350.0),
    };
    oklch(if dark { dark_lightness } else { light }, chroma, hue)
}

/// `color` at its appearance's lightness, moved away from `surfaces` until it keeps 3:1 on each
/// of them, as a custom window colour can sit near it.
fn folder_ink_on(color: FolderColor, dark: bool, surfaces: &[Color]) -> Color {
    let [start, a, b, _] = folder_color(color, dark).to_oklab();
    let (chroma, hue) = (a.hypot(b), b.atan2(a).to_degrees());
    let darken = surfaces.iter().all(|surface| surface.luminance() > 0.18);
    let mut lightness = start;
    loop {
        let ink = oklch(lightness, chroma, hue);
        let legible = surfaces
            .iter()
            .all(|&surface| contrast(ink, surface) >= FOLDER_INK_CONTRAST);
        if legible || !(0.0..=1.0).contains(&lightness) {
            return ink;
        }
        lightness += if darken { -0.01 } else { 0.01 };
    }
}

/// The least a folder's ink contrasts with what it sits on, as WCAG asks of icons.
const FOLDER_INK_CONTRAST: f32 = 3.0;

/// WCAG's contrast ratio of `foreground` drawn over the opaque `background`.
fn contrast(foreground: Color, background: Color) -> f32 {
    let foreground = paint(foreground, background).luminance();
    let background = background.luminance();
    (foreground.max(background) + 0.05) / (foreground.min(background) + 0.05)
}

/// `foreground` drawn source-over on the opaque `background`. Rune colours are linear sRGB.
fn paint(foreground: Color, background: Color) -> Color {
    background.mix(foreground.alpha(1.0), foreground.a)
}

/// The sidebar left of the page: its width at launch, and the range dragging its edge keeps it
/// in.
pub(crate) const SIDEBAR_WIDTH: f32 = 260.0;
/// The sidebar opens, closes, and glides at its edge on one smooth, bounce-free spring.
pub(crate) const SIDEBAR_PEEK_MOTION: SpringPair = SpringPair::new(SIDEBAR_TOGGLE, SIDEBAR_TOGGLE);
/// Never narrower than the header, whose buttons must all fit.
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = HEADER_MIN_WIDTH;
pub(crate) const SIDEBAR_MAX_WIDTH: f32 = 400.0;
/// How the sidebar slides away and back: quick, smooth and without bounce.
pub(crate) const SIDEBAR_TOGGLE: Spring = Spring::new(0.25, 0.0);
/// The header's narrowest: room for the window controls, the sidebar toggle and the navigation
/// buttons.
pub(crate) const HEADER_MIN_WIDTH: f32 = 220.0;
/// A new browser window's size.
pub(crate) const WINDOW_SIZE: (f32, f32) = (960.0, 640.0);
/// A mini window opens tall and narrow, like a phone-sized reader, and shrinks to a sliver of one.
pub(crate) const MINI_WINDOW_SIZE: (f32, f32) = (480.0, 640.0);
pub(crate) const MINI_WINDOW_MIN_SIZE: (f32, f32) = (320.0, 240.0);
/// The window's smallest size: the widest sidebar beside a page still worth reading.
pub(crate) const WINDOW_MIN_SIZE: (f32, f32) = (SIDEBAR_MAX_WIDTH + 320.0, 360.0);
/// The invisible strip over the sidebar's edge that drags it.
pub(crate) const RESIZE_HANDLE: f32 = 8.0;
/// How far past its limits the edge can be pulled, however hard.
pub(crate) const RUBBER_BAND_REACH: f32 = 44.0;
/// How the edge springs back once released: quick, with a lively overshoot.
pub(crate) const SIDEBAR_SETTLE: Spring = Spring::new(0.32, 0.42);
pub(crate) const SIDEBAR_PADDING: f32 = space::S2 + space::S1 / 2.0;
/// The docked sidebar's padding on both sides, so the gap between its rows and the window edge
/// and the page matches the page's inset.
pub(crate) const SIDEBAR_PAGE_PADDING: f32 = VIEWPORT_INSET;
pub(crate) const SIDEBAR_GAP: f32 = space::S2;
/// Space above and below a sidebar divider, so the divider sits close to the sections it separates.
pub(crate) const SIDEBAR_DIVIDER_PADDING: f32 = space::S1;
/// The "Clear" button at the end of the regular tabs' divider.
pub(crate) const SIDEBAR_CLEAR_GAP: f32 = space::S1;
pub(crate) const SIDEBAR_CLEAR_ICON: f32 = 12.0;
pub(crate) const TOOLBAR_FIELD_HEIGHT: f32 = FIELD_HEIGHT - 8.0;
pub(crate) const COMPACT_TOOLBAR_WIDTH: f32 = 480.0;
pub(crate) const COMPACT_FIELD_HEIGHT: f32 = 34.0;
/// The floating compact toolbar once the page has scrolled down: a small pill with the address.
pub(crate) const COMPACT_PILL_WIDTH: f32 = 148.0;
pub(crate) const COMPACT_PILL_HEIGHT: f32 = 22.0;
/// When scrolling folds the floating toolbar.
pub(crate) const TOOLBAR_SCROLL: crate::tab::ToolbarScroll = crate::tab::ToolbarScroll {
    shrink_after: 24.0,
    return_after: 96.0,
    hold: std::time::Duration::from_millis(400),
};
pub(crate) const COMPACT_TOOLBAR_HEIGHT: f32 = COMPACT_FIELD_HEIGHT + 2.0 * space::S1;
/// The narrowest a toolbar address bar beside the vertical sidebar's header gets.
pub(crate) const TOOLBAR_ADDRESS_MIN: f32 = 160.0;
pub(crate) const COMPACT_BUTTON_RADIUS: f32 = radius::SM;
/// Matches the toolbar buttons beside it.
pub(crate) const TOOLBAR_FIELD_RADIUS: f32 = ICON_BUTTON_RADIUS;
/// The toolbar address bar's suggestions sit this far in from the field they extend, so the rows
/// and the scope chip share a concentric corner: the field's, less this inset.
/// Inset of the editing field's icon and text, which the suggestions' rows line up with. The
/// same as the idle field's, so opening it shifts nothing.
pub(crate) const TOOLBAR_EDIT_PADDING: f32 = ROW_PADDING;
pub(crate) const TOOLBAR_RESULTS_PADDING: f32 = space::S1;
/// Concentric with the editing field's corners: the radius less the gap to what sits inside.
pub(crate) const TOOLBAR_INNER_RADIUS: f32 = TOOLBAR_FIELD_RADIUS - TOOLBAR_RESULTS_PADDING;
pub(crate) const TOOLBAR_CHIP_RADIUS: f32 =
    TOOLBAR_FIELD_RADIUS - (TOOLBAR_FIELD_HEIGHT - CLOSE_BUTTON) / 2.0;
/// A small close control for rows that are tighter than a sidebar tab.
pub(crate) const COMPACT_CLOSE_BUTTON: f32 = 18.0;
pub(crate) const COMPACT_CLOSE_ICON: f32 = 12.0;
pub(crate) const BOOKMARKS_MENU_WIDTH: f32 = 240.0;
/// The bookmark editor's fields and the space around its body.
pub(crate) const BOOKMARK_EDITOR_WIDTH: f32 = 290.0;
pub(crate) const BOOKMARK_EDITOR_FIELD_HEIGHT: f32 = 30.0;
pub(crate) const BOOKMARK_EDITOR_BODY_TOP_PADDING: f32 = space::S2;
pub(crate) const BOOKMARK_EDITOR_BODY_BOTTOM_PADDING: f32 = space::S2;
/// The downloads panel, which shares the omnibox's surface: its tallest list, each row and the
/// pieces in it, and how progress moves.
pub(crate) const DOWNLOADS_MAX_HEIGHT: f32 = 460.0;
/// The panel header has no search button, so the icon keeps the same inset from the top as from the left.
pub(crate) const DOWNLOADS_HEADER_HEIGHT: f32 = OMNIBOX_SEARCH_ICON + 2.0 * ROW_PADDING;
pub(crate) const DOWNLOAD_ROW_HEIGHT: f32 = 60.0;
pub(crate) const DOWNLOAD_TILE: f32 = 32.0;
pub(crate) const DOWNLOAD_ACTION: f32 = 26.0;
pub(crate) const DOWNLOAD_PROGRESS_HEIGHT: f32 = 3.0;
pub(crate) const DOWNLOAD_PROGRESS_MOTION: Spring = Spring::new(0.4, 0.0);
/// The page-load bar inside the address field: its line, glows, gradients, and motion.
pub(crate) const LOADING_LINE_HEIGHT: f32 = 2.0;
pub(crate) const LOADING_GLOW_RADIUS: [f32; 2] = [36.0, 16.0];
pub(crate) const LOADING_GLOW_ALPHA: f32 = 0.25;

/// Fills and outlines of the sidebar's update button, by how much it asks for attention.
pub(crate) const UPDATE_FILL_ALPHA: f32 = 0.12;
pub(crate) const UPDATE_AVAILABLE_BORDER_ALPHA: f32 = 0.8;
pub(crate) const UPDATE_IDLE_BORDER_ALPHA: f32 = 0.3;
pub(crate) const UPDATE_FAILED_BORDER_ALPHA: f32 = 0.6;

pub(crate) const LOADING_CORE_RADIUS: [f32; 2] = [15.0, 7.0];
pub(crate) const LOADING_CORE_ALPHA: f32 = 0.38;
pub(crate) const LOADING_TRAIL_ALPHA: f32 = 0.34;
pub(crate) const LOADING_TRAIL_BLUR: f32 = 3.0;
pub(crate) const LOADING_REFLECTION_HEIGHT: f32 = 1.0;
pub(crate) const LOADING_REFLECTION_ALPHA: f32 = 0.14;
pub(crate) const LOADING_REFLECTION_BLUR: f32 = 1.5;
pub(crate) const LOADING_TAIL_ALPHA: f32 = 0.35;
pub(crate) const LOADING_TIP_START: f32 = 0.85;
pub(crate) const LOADING_TIP_WHITE: f32 = 0.6;
/// How the bar creeps toward the next milestone: long and evenly decelerating, so it keeps
/// gliding instead of jumping and then idling.
pub(crate) const LOADING_CREEP: Anim =
    Anim::new(Curve::tween(1.6, Easing::cubic(0.3, 0.3, 0.4, 1.0)));
/// How the bar runs out to the end once the page is done: quick, easing out.
pub(crate) const LOADING_FINISH: Anim = Anim::new(Curve::tween(0.3, Easing::EASE_OUT));
pub(crate) const LOADING_SWEEP_WIDTH: f32 = 0.25;
pub(crate) const LOADING_SWEEP_ALPHA: f32 = 0.6;
pub(crate) const LOADING_SWEEP_BLUR: f32 = 4.0;
/// Seconds for one left-to-right sweep and glow pulse.
pub(crate) const LOADING_SWEEP_PERIOD: f64 = 1.2;
/// Period for ambient glow pulses elsewhere in the browser chrome.
pub(crate) const LOADING_PULSE_PERIOD: f64 = 2.2;
/// Minimum opacity for periodic chrome glows.
pub(crate) const LOADING_PULSE_LOW: f32 = 0.65;
pub(crate) const LOADING_FADE: Anim = Anim::new(Curve::tween(0.45, Easing::EASE_OUT));
/// Seconds before the bar fades: the finish run plus a short hold at full width.
pub(crate) const LOADING_FADE_DELAY: f32 = 0.45;
/// Seconds for the indeterminate bar to sweep across once.
pub(crate) const DOWNLOAD_INDETERMINATE_PERIOD: f64 = 1.2;
/// The sidebar strip that shows a running download while the panel is closed.
pub(crate) const DOWNLOAD_STRIP_PADDING: f32 = space::S2;
pub(crate) const DOWNLOAD_STRIP_GAP: f32 = space::S1;
pub(crate) const DOWNLOAD_STRIP_TILE: f32 = 28.0;
pub(crate) const DOWNLOAD_STRIP_ENTER_OFFSET: f32 = 8.0;
/// How long the shelf stays after the last transfer finishes, and how many items it shows.
pub(crate) const DOWNLOAD_SHELF_LINGER: f64 = 30.0;
pub(crate) const DOWNLOAD_SHELF_ITEMS: usize = 2;
/// Seconds the hover-shown shelf waits for the pointer after it leaves the Downloads button.
pub(crate) const DOWNLOAD_SHELF_GRACE: f64 = 0.35;
/// The least room between a menu row's label and the shortcut at its trailing edge.
pub(crate) const MENU_SHORTCUT_GAP: f32 = space::S6;
/// How far each level of the bookmarks page's folder tree sits in.
pub(crate) const BOOKMARKS_TREE_INDENT: f32 = space::S3;
pub(crate) const SPLIT_MARKER_THICKNESS: f32 = 2.0;
pub(crate) const HEADER_HEIGHT: f32 = 38.0;
/// The window-edge target that floats a collapsed sidebar over the page.
pub(crate) const SIDEBAR_HOT_ZONE: f32 = 6.0;
/// Seconds a floating sidebar stays after the pointer leaves it, so a slip off its edge keeps it.
pub(crate) const SIDEBAR_PEEK_KEEP: f64 = 0.15;
/// The top-edge target that reveals the Linux toolbar while it is hidden.
#[cfg(elaris_ui = "linux")]
pub(crate) const TITLEBAR_HOT_ZONE: f32 = 10.0;
/// The Linux toolbar and the content beneath it settle with a short, quiet spring.
#[cfg(elaris_ui = "linux")]
pub(crate) const TITLEBAR_REVEAL: Spring = Spring::new(0.28, 0.0);
/// The native window controls' diameter and the distance between their leading edges. macOS 26
/// draws them larger and wider apart than earlier releases, so the sidebar's placeholder circles
/// and the controls' position follow what the running system draws.
#[derive(Clone, Copy)]
pub(crate) struct TrafficLights {
    pub(crate) size: f32,
    /// Only the macOS layout spaces placeholder circles by it; the Linux layout draws none.
    #[cfg_attr(elaris_ui = "linux", allow(dead_code))]
    pub(crate) pitch: f32,
}

impl TrafficLights {
    pub(crate) fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            crate::platform::macos::titlebar::traffic_lights()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self {
                size: elaris_ui::Chrome::TRAFFIC_LIGHT,
                pitch: elaris_ui::Chrome::TRAFFIC_PITCH,
            }
        }
    }

    /// The gap between neighbouring controls.
    #[cfg(not(elaris_ui = "linux"))]
    pub(crate) fn gap(self) -> f32 {
        self.pitch - self.size
    }

    /// From the leading edge of the close button to the trailing edge of the zoom button.
    #[cfg(not(elaris_ui = "linux"))]
    pub(crate) fn width(self) -> f32 {
        2.0 * self.pitch + self.size
    }
}

/// Where the window controls sit: centred in the header, as far in from the side as from the top.
pub(crate) fn traffic_lights_origin() -> (f32, f32) {
    let inset = (HEADER_HEIGHT - TrafficLights::current().size) / 2.0;
    (inset, inset)
}

#[cfg(elaris_ui = "macos")]
pub(crate) fn native_titlebar(height: f32, inset: f32) -> elaris_ui::Titlebar {
    elaris_ui::Titlebar::new(height).traffic_lights(
        traffic_lights_origin().0 + inset,
        (height - TrafficLights::current().size) / 2.0 + inset,
    )
}

/// Square icon buttons: back, forward, reload, and each tab's close button.
pub(crate) const ICON_BUTTON: f32 = 28.0;
pub(crate) const ICON_BUTTON_RADIUS: f32 = radius::MD;
pub(crate) const LOADING_PERIOD: f64 = 1.0;
pub(crate) const ICON: f32 = 16.0;
/// How visible a sleeping tab is in the tab list.
pub(crate) const ASLEEP_OPACITY: f32 = 0.5;
/// Rows for things that aren't on this device, which stay listed but recede.
pub(crate) const UNAVAILABLE_OPACITY: f32 = 0.55;
/// The bed beside a tab preview's Memory Saver status.
pub(crate) const PREVIEW_STATUS_ICON: f32 = 12.0;
pub(crate) const CLOSE_BUTTON: f32 = 24.0;
/// How far in from a sidebar row's edge an icon button sits, so its icon lands on the icon column
/// the rows' icons share: a row pads its icon by `ROW_PADDING`, a button by its own margin.
pub(crate) const ICON_BUTTON_INSET: f32 = ROW_PADDING - (ICON_BUTTON - ICON) / 2.0;
/// The speaker button beside a tab's icon while the tab plays sound or is muted, and its glyph.
pub(crate) const AUDIO_BUTTON: f32 = 20.0;
pub(crate) const AUDIO_ICON: f32 = 14.0;
pub(crate) const AUDIO_GAP: f32 = space::S1;
/// The space between the navigation buttons, and between them and the sidebar toggle while the
/// sidebar is hidden.
pub(crate) const NAV_GAP: f32 = space::S1;
pub(crate) const HEADER_GROUP_GAP: f32 = space::S3;

/// How far buttons and rows shrink while pressed, springing back on release.
pub(crate) const PRESS_SCALE: f32 = 0.97;
/// How long the copy-link button shows its tick, in seconds.
pub(crate) const COPY_LINK_CONFIRM: f64 = 1.5;
pub(crate) const TICK_STROKE: f32 = 1.5;

/// The round back/forward indicator a history swipe slides in from the page's edge.
pub(crate) const SWIPE_INDICATOR: f32 = 56.0;
pub(crate) const SWIPE_INDICATOR_ICON: f32 = 24.0;
/// Height of the page's bottom strip where the hovered-link bubble moves out from under the pointer.
pub(crate) const HOVERED_LINK_DODGE_HEIGHT: f32 = 48.0;
/// How far in from the edge it rests once the swipe is armed.
pub(crate) const SWIPE_INDICATOR_INSET: f32 = space::S6;
/// How visible it is as the swipe starts, before it grows to full opacity.
pub(crate) const SWIPE_INDICATOR_MIN_OPACITY: f32 = 0.35;
/// Its scale before arming; it pops to full size when releasing will navigate.
pub(crate) const SWIPE_INDICATOR_REST_SCALE: f32 = 0.86;
pub(crate) const SWIPE_INDICATOR_SETTLE: Anim = Anim::new(Curve::tween(0.14, Easing::EASE_OUT));

pub(super) const HOVER_ENTER: Anim = Anim::new(Curve::tween(0.08, Easing::EASE_OUT));
pub(super) const HOVER_EXIT: Anim = Anim::new(Curve::tween(0.15, Easing::EASE_OUT));
/// The scale a swapped-out glyph shrinks to (and a swapped-in one grows from).
pub(crate) const GLYPH_MORPH_SCALE: f32 = 0.6;
/// The blur, in points, a swapped-out glyph dissolves into.
pub(crate) const GLYPH_MORPH_BLUR: f32 = 2.0;
/// The incoming glyph pops in with a slight overshoot; the outgoing one leaves quickly.
pub(crate) const GLYPH_MORPH_MOTION: SpringPair =
    SpringPair::new(Spring::new(0.3, 0.35), Spring::new(0.15, 0.0));

/// One glyph replacing another in place: it shrinks, blurs and fades out as its successor
/// pops up and sharpens in.
pub(crate) fn glyph_morph(reduced_motion: bool) -> Transition {
    if reduced_motion {
        return Transition::none();
    }
    Transition::scale(GLYPH_MORPH_SCALE)
        .combined(Transition::blur(GLYPH_MORPH_BLUR))
        .springs(GLYPH_MORPH_MOTION)
        .allow_small_scale()
}

/// Compact overlays settle into place on entry and fade in place on dismissal.
pub(super) fn overlay_reveal(reduced_motion: bool) -> Transition {
    const ENTER_OFFSET: f32 = -4.0;
    const PRESENCE: SpringPair = SpringPair::new(Spring::new(0.25, 0.0), Spring::new(0.15, 0.0));

    if reduced_motion {
        return Transition::none();
    }

    Transition::asymmetric(
        Transition::offset(0.0, ENTER_OFFSET).combined(Transition::opacity()),
        Transition::opacity(),
    )
    .springs(PRESENCE)
}

/// Headings for native pages. Compact labels and body copy use Rune’s type scale.
pub(crate) const PAGE_TITLE: elaris_ui::TextStyle = elaris_ui::TextStyle::new(26.0, 600.0).lh(32.0);
/// Headings above each grouped surface on a native page.
pub(crate) const PAGE_SECTION_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(14.0, 600.0).lh(19.0);
/// How far a native page's content sits from the top, and the gap under each section heading.
pub(crate) const PAGE_TOP_PADDING: f32 = space::S6;
pub(crate) const PAGE_SECTION_TITLE_GAP: f32 = space::S2;
/// Headings that open a category of sections, such as a group of Settings.
pub(crate) const PAGE_CATEGORY_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(20.0, 600.0).lh(26.0);
/// The title of a single row inside a grouped surface.
pub(crate) const PAGE_ROW_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(14.0, 500.0).lh(19.0);
/// The rounded surface that groups a native page's rows.
pub(crate) const PAGE_GROUP_RADIUS: f32 = radius::MD + space::S1 / 2.0;
pub(crate) const PAGE_GROUP_PADDING: f32 = space::S3 + space::S1;
/// Native page column width, and the pane width below which rows stack.
pub(crate) const PAGE_CONTENT_WIDTH: f32 = 760.0;
/// The measure of prose pages, narrower than lists so lines stay comfortable to read.
pub(crate) const PAGE_READING_WIDTH: f32 = 640.0;
pub(crate) const PAGE_MIN_WIDTH: f32 =
    PAGE_CONTROL_WIDTH + 2.0 * (PAGE_GROUP_PADDING + PAGE_SECTION_GAP);
pub(crate) const PAGE_COMPACT_BREAKPOINT: f32 = 560.0;
pub(crate) const PAGE_HEADER_ICON: f32 = 32.0;
/// The message a tab shows when its page crashed.
pub(crate) const CRASH_PAGE_WIDTH: f32 = 420.0;
/// Space between sections, and the larger space between categories (twice as wide, so each
/// category reads as one group).
pub(crate) const PAGE_SECTION_GAP: f32 = space::S6;
pub(crate) const DIALOG_INSET: f32 = space::S3 + space::S2;
pub(crate) const DIALOG_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(17.0, 600.0).lh(20.0);

/// Width of confirmation and notice dialogs on internal pages.
pub(crate) const PAGE_DIALOG_WIDTH: f32 = 400.0;
pub(crate) const PAGE_CATEGORY_GAP: f32 = PAGE_SECTION_GAP * 2.0;
/// Vertical padding of a grouped row, the gap between its copy and control, and the copy's
/// line gap.
pub(crate) const PAGE_ROW_PADDING: f32 = space::S3;
pub(crate) const PAGE_ROW_MIN_HEIGHT: f32 = 52.0;
pub(crate) const PAGE_ROW_GAP: f32 = space::S3 + space::S1;
pub(crate) const PAGE_ROW_COPY_GAP: f32 = space::S1;
/// Side navigation on pages with categories: its width, row height and inner padding, and the
/// pane width below which it folds into a horizontal row under the title.
pub(crate) const PAGE_NAV_WIDTH: f32 = 196.0;
/// Settings' sidebar, which carries the search field as well as the categories.
pub(crate) const SETTINGS_SIDEBAR_WIDTH: f32 = 224.0;
pub(crate) const PAGE_NAV_ROW_HEIGHT: f32 = 32.0;
pub(crate) const PAGE_NAV_ROW_PADDING: f32 = space::S2;
pub(crate) const PAGE_NAV_BREAKPOINT: f32 = 760.0;
/// Inset between the navigation container and its selected-category highlight.
pub(crate) const PAGE_NAV_INSET: f32 = space::S1;
/// Space between navigation items.
pub(crate) const PAGE_NAV_GAP: f32 = space::S1 / 2.0;
/// The border that marks the chosen visual option.
pub(crate) const SELECTED_BORDER: f32 = 2.0;
/// Settings search: how long a result's row stays highlighted, and the accent's strength there.
pub(crate) const SETTINGS_HIGHLIGHT_SECONDS: f64 = 1.6;
pub(crate) const PAGE_HIGHLIGHT_ALPHA: f32 = 0.16;
/// Shared press-ripple timing, scale and opacity for interactables that opt into the effect.
pub(crate) const PRESS_RIPPLE_SECONDS: f64 = 0.42;
pub(crate) const PRESS_RIPPLE_EXPAND_SECONDS: f64 = 0.28;
pub(crate) const PRESS_RIPPLE_FADE_START_SECONDS: f64 = 0.12;
pub(crate) const PRESS_RIPPLE_ALPHA: f32 = 0.12;
pub(crate) const PRESS_RIPPLE_START_SCALE: f32 = 0.08;
/// Width shared by field-style controls (selects, segmented controls, sliders) in page rows.
pub(crate) const PAGE_CONTROL_WIDTH: f32 = 220.0;
/// Height of the colour area beside the hue and opacity sliders in Appearance.
pub(crate) const PAGE_COLOR_AREA_HEIGHT: f32 = 132.0;
/// Task Manager rows, and the width of each figure column after the name.
pub(crate) const TASK_MANAGER_ROW_HEIGHT: f32 = 36.0;
pub(crate) const TASK_MANAGER_METRIC_WIDTH: f32 = 84.0;
pub(crate) const TASK_MANAGER_PID_WIDTH: f32 = 64.0;
/// How far a site's processes sit inside its row.
pub(crate) const TASK_MANAGER_INDENT: f32 = space::S6;

/// The address field.
pub(crate) const FOCUS_WIDTH: f32 = 2.0;
pub(crate) const FIELD_HEIGHT: f32 = 36.0;
pub(crate) const FIELD_PADDING: f32 = space::S3;
pub(crate) const FIELD_RADIUS: f32 = radius::MD;
/// The keys a shortcut shows in Settings, wide enough for "Ctrl+Shift+Alt+X".
pub(crate) const SHORTCUT_FIELD_WIDTH: f32 = 136.0;
/// The height and least width of one keycap in a shortcut.
pub(crate) const KEYCAP_SIZE: f32 = 20.0;
/// As tall as the buttons beside it, so a list of shortcuts stays compact.
pub(crate) const SHORTCUT_FIELD_HEIGHT: f32 = FIELD_HEIGHT - 8.0;

/// The floating search palette and its compact result rows.
pub(crate) const OMNIBOX_WIDTH: f32 = 680.0;
pub(crate) const OMNIBOX_MAX_HEIGHT: f32 = 500.0;
/// Gap above the omnibox panel, which is anchored to the top of the window.
pub(crate) const OMNIBOX_TOP_OFFSET: f32 = 96.0;
pub(crate) const OMNIBOX_MOTION: Spring = Spring::new(0.24, 0.0);
/// Retains a small outside-dismissal cue without darkening a native glass panel's backdrop.
pub(crate) const NATIVE_GLASS_SCRIM_FACTOR: f32 = 0.25;
pub(crate) const OMNIBOX_LABEL_HEIGHT: f32 = 22.0;
/// The gap between the panel's edge and the rows inside it.
pub(crate) const OMNIBOX_PADDING: f32 = space::S1 + space::S1 / 2.0;
/// Tall enough for the search button with an even inset above and below it.
pub(crate) const OMNIBOX_INPUT_HEIGHT: f32 = OMNIBOX_SEARCH_BUTTON_HEIGHT + 2.0 * space::S2;
pub(crate) const OMNIBOX_ROW_HEIGHT: f32 = 40.0;
pub(crate) const OMNIBOX_INPUT_TEXT: elaris_ui::TextStyle = elaris_ui::TextStyle::new(18.0, 400.0);
pub(crate) const OMNIBOX_BORDER_WIDTH: f32 = 1.0;
/// The ring around the toolbar field while it is being edited with no suggestions below.
pub(crate) const OMNIBOX_FOCUS_BORDER_WIDTH: f32 = 2.0;
pub(crate) const OMNIBOX_SHADOW_Y: f32 = 10.0;
pub(crate) const OMNIBOX_SHADOW_BLUR: f32 = 22.0;
/// How strongly the omnibox frosts the interface behind it where there's no Liquid Glass, and
/// how much of its tint shows over that.
pub(crate) const OMNIBOX_BACKDROP_BLUR: f32 = 24.0;
const OVERLAY_GLASS_ALPHA: f32 = 0.45;
pub(crate) const OMNIBOX_SEARCH_ICON: f32 = 16.0;
pub(crate) const OMNIBOX_SEARCH_BUTTON_HEIGHT: f32 = 28.0;
pub(crate) const OMNIBOX_SEARCH_BUTTON_PADDING: f32 = 6.0;
pub(crate) const OMNIBOX_SEARCH_BUTTON_GAP: f32 = 4.0;
/// A long search engine name is cut off here, leaving room for the query.
pub(crate) const OMNIBOX_CHIP_TEXT_MAX: f32 = 160.0;
const OVERLAY_ROW_OFFSET: f32 = 2.0;
/// Keep the last row responsive even for long menus and download lists.
pub(crate) const OVERLAY_ROW_STAGGER: f32 = 0.004;
pub(crate) const OVERLAY_ROW_MAX_DELAY: f32 = 0.02;

pub(crate) fn overlay_row_delay(index: usize, reduced: bool) -> f32 {
    if reduced {
        0.0
    } else {
        (index as f32 * OVERLAY_ROW_STAGGER).min(OVERLAY_ROW_MAX_DELAY)
    }
}

/// Rows fade in from the trigger edge after the panel; they keep their place under reduced motion.
pub(crate) fn overlay_row_transition(reduced: bool, side: Side) -> Transition {
    if reduced {
        Transition::none()
    } else {
        let (x, y) = match side {
            Side::Bottom => (0.0, OVERLAY_ROW_OFFSET),
            Side::Top => (0.0, -OVERLAY_ROW_OFFSET),
            Side::Left => (OVERLAY_ROW_OFFSET, 0.0),
            Side::Right => (-OVERLAY_ROW_OFFSET, 0.0),
        };
        Transition::offset(x, y).combined(Transition::opacity())
    }
}

/// The scope chip's scale as it swaps with the search engine picker.
pub(crate) const OMNIBOX_SCOPE_SCALE: f32 = 0.92;

/// The Customize popover: its width and the space inside it, the background tiles, and the
/// colour square and sliders below them.
pub(crate) const CUSTOMIZE_WIDTH: f32 = 248.0;
pub(crate) const CUSTOMIZE_PADDING: f32 = space::S3 + space::S1;
pub(crate) const CUSTOMIZE_GAP: f32 = space::S3;
/// Between a slider and the label row under it.
pub(crate) const CUSTOMIZE_LABEL_GAP: f32 = space::S1 + space::S1 / 2.0;
pub(crate) const CUSTOMIZE_LABEL_HEIGHT: f32 = 16.0;
pub(crate) const CUSTOMIZE_TILE_HEIGHT: f32 = 56.0;
pub(crate) const CUSTOMIZE_TILE_RADIUS: f32 = radius::LG;
pub(crate) const CUSTOMIZE_TILE_ICON: f32 = 18.0;
pub(crate) const CUSTOMIZE_TILE_GAP: f32 = space::S2;
pub(crate) const CUSTOMIZE_SQUARE_RADIUS: f32 = radius::LG;
pub(crate) const CUSTOMIZE_TRACK_HEIGHT: f32 = 10.0;
pub(crate) const CUSTOMIZE_THUMB: f32 = 20.0;
pub(crate) const CUSTOMIZE_THUMB_RING: f32 = 2.5;
/// The thumb's ring, and its shadow, which lift it off any colour it sits on.
pub(crate) const CUSTOMIZE_THUMB_RING_COLOR: Color = Color::WHITE;
pub(crate) const CUSTOMIZE_THUMB_SHADOW_ALPHA: f32 = 0.35;
pub(crate) const CUSTOMIZE_THUMB_SHADOW_BLUR: f32 = 3.0;
/// How far an arrow key moves a slider, and with Shift.
pub(crate) const CUSTOMIZE_STEP: f32 = 0.01;
pub(crate) const CUSTOMIZE_BIG_STEP: f32 = 0.1;
/// The gap between the popover and what it points at, where Rune draws it.
#[cfg(not(elaris_ui = "macos"))]
pub(crate) const CUSTOMIZE_ANCHOR_GAP: f32 = space::S2;
/// How the background sections cross-fade as the tiles change: in a little slower than out.
pub(crate) const CUSTOMIZE_SWAP: SpringPair =
    SpringPair::new(Spring::new(0.24, 0.0), Spring::new(0.14, 0.0));

/// The compact floating Find in Page bar.
pub(crate) const FIND_WIDTH: f32 = 344.0;
pub(crate) const FIND_HEIGHT: f32 = 44.0;
pub(crate) const FIND_INSET: f32 = 16.0;
/// How long a website permission prompt ignores clicks, so a page cannot time one under the pointer.
pub(crate) const PERMISSION_PROMPT_ARM_SECONDS: f64 = 0.2;
/// The passkey prompt's QR code: its side, the modules' quiet border around it, and the colours a
/// phone's camera needs (dark on light, whatever the theme).
pub(crate) const PASSKEY_QR_SIDE: f32 = 184.0;
pub(crate) const PASSKEY_QR_QUIET_MODULES: f32 = 4.0;
pub(crate) const PASSKEY_QR_DARK: Color = Color::BLACK;
pub(crate) const PASSKEY_QR_LIGHT: Color = Color::WHITE;
/// The security key drawn while the prompt waits for a touch.
pub(crate) const PASSKEY_TOUCH_ICON: f32 = 32.0;
/// The passkey sheet centred over the page: its width, corners, inset and the site it names.
pub(crate) const PASSKEY_SHEET_WIDTH: f32 = 340.0;
pub(crate) const PASSKEY_SHEET_RADIUS: f32 = 18.0;
pub(crate) const PASSKEY_SHEET_PADDING: f32 = space::S6;
/// The gap between the sheet's parts: the site, what the step shows, its words and its controls.
pub(crate) const PASSKEY_SHEET_GAP: f32 = 16.0;
pub(crate) const PASSKEY_SITE_FONT: elaris_ui::TextStyle = elaris_ui::TextStyle::new(17.0, 600.0);
/// How the sheet arrives (scaling up with a little overshoot) and leaves (quicker, no bounce).
pub(crate) const PASSKEY_SHEET_SCALE: f32 = 0.94;
pub(crate) const PASSKEY_SHEET_SPRINGS: SpringPair =
    SpringPair::new(Spring::new(0.46, 0.2), Spring::new(0.22, 0.0));
/// How the sheet resizes between steps, and how what it shows fades through: what leaves goes
/// quickly where it was, and what comes waits until it has mostly gone, so the two never overlap.
pub(crate) const PASSKEY_STAGE_MOTION: Spring = Spring::new(0.42, 0.0);
pub(crate) const PASSKEY_STAGE_SPRINGS: SpringPair =
    SpringPair::new(Spring::new(0.36, 0.0), Spring::new(0.12, 0.0));
pub(crate) const PASSKEY_STAGE_ENTER_DELAY: f32 = 0.09;
/// How much the QR code shrinks as it gives way to the ring.
pub(crate) const PASSKEY_STAGE_SCALE: f32 = 0.92;
/// The ring that turns while a phone works on the request and closes when it succeeds: its
/// side, stroke, the share of it drawn while it turns, one turn's seconds, and its faint track.
pub(crate) const PASSKEY_RING_SIDE: f32 = 88.0;
pub(crate) const PASSKEY_RING_STROKE: f32 = 3.5;
pub(crate) const PASSKEY_RING_ARC: f32 = 0.26;
pub(crate) const PASSKEY_RING_PERIOD: f64 = 1.1;
pub(crate) const PASSKEY_RING_TRACK_ALPHA: f32 = 0.16;
/// On success the ring closes, the check draws once it has mostly closed, and the sheet stays
/// that long before it goes.
pub(crate) const PASSKEY_RING_CLOSE: SpringPair =
    SpringPair::new(Spring::new(0.55, 0.0), Spring::new(0.18, 0.0));
pub(crate) const PASSKEY_CHECK_DELAY: f32 = 0.36;
pub(crate) const PASSKEY_CHECK_DRAW: SpringPair =
    SpringPair::new(Spring::new(0.38, 0.0), Spring::new(0.18, 0.0));
pub(crate) const PASSKEY_SUCCESS_SECONDS: f64 = 1.5;
/// How tall the list of passkeys grows before it scrolls.
pub(crate) const PASSKEY_LIST_MAX_HEIGHT: f32 = 208.0;
/// How long the page-zoom chip stays up after a zoom change, in seconds.
pub(crate) const ZOOM_CHIP_SECONDS: f64 = 2.0;
/// The page-zoom stepper's value keeps a stable width while the percentage changes.
pub(crate) const ZOOM_VALUE_MIN_WIDTH: f32 = 48.0;
pub(crate) const FIND_RADIUS: f32 = radius::LG;
/// Square icon tile at the head of a permission request.
pub(crate) const ICON_TILE: f32 = 36.0;
/// The inset of a prompt card's content from its edge.
pub(crate) const PROMPT_PADDING: f32 = 16.0;
pub(crate) const FIND_MOTION: Spring = Spring::new(0.22, 0.0);
pub(crate) const FIND_BUTTON: f32 = 26.0;
pub(crate) const FIND_PADDING: f32 = 6.0;
pub(crate) const FIND_GAP: f32 = 4.0;
pub(crate) const FIND_SHADOW_Y: f32 = 3.0;
pub(crate) const FIND_SHADOW_BLUR: f32 = 12.0;
pub(crate) const FIND_INPUT_TEXT: elaris_ui::TextStyle = elaris_ui::TextStyle::new(14.0, 400.0);

/// Bottom-right notification cards.
pub(crate) const TOAST_WIDTH: f32 = 200.0;
pub(crate) const TOAST_WIDE_WIDTH: f32 = 340.0;
pub(crate) const TOAST_HEIGHT: f32 = 38.0;
pub(crate) const TOAST_DETAIL_HEIGHT: f32 = 52.0;
pub(crate) const TOAST_RADIUS: f32 = radius::MD;
pub(crate) const TOAST_INSET: f32 = 16.0;
/// The space between toasts when the stack is open, and between a toast's icon and text.
pub(crate) const TOAST_GAP: f32 = 8.0;
/// How much of each older toast peeks out above the newest, how much smaller and dimmer it sits.
pub(crate) const TOAST_PEEK: f32 = 8.0;
pub(crate) const TOAST_STACK_SHRINK: f32 = 0.05;
pub(crate) const TOAST_STACK_FADE: f32 = 0.25;
pub(crate) const TOAST_ICON: f32 = 14.0;
pub(crate) const TOAST_PAD_X: f32 = 12.0;
pub(crate) const TOAST_SHADOW_Y: f32 = 4.0;
pub(crate) const TOAST_SHADOW_BLUR: f32 = 14.0;

/// Shadow under the hidden sidebar while it floats over the page.
pub(crate) const SIDEBAR_PEEK_SHADOW_Y: f32 = 0.0;
pub(crate) const SIDEBAR_PEEK_SHADOW_BLUR: f32 = 18.0;
/// How strongly the floating sidebar blurs the page behind it, and how opaque its tint is.
pub(crate) const SIDEBAR_PEEK_BLUR: f32 = 48.0;
pub(crate) const SIDEBAR_PEEK_TINT_ALPHA: f32 = 0.84;
/// The tint layered over native Liquid Glass to make the floating sidebar easier to read.
pub(crate) const SIDEBAR_PEEK_GLASS_TINT_ALPHA: f32 = 0.22;
/// How far a toast starts below its place as it rises in and falls out.
pub(crate) const TOAST_RISE: f32 = 12.0;
/// How far the page behind an open Peek shrinks, so the card reads as the focus.
pub(crate) const PEEK_BACKGROUND_SCALE: f32 = 0.985;
/// The springs a toast enters and leaves on: no bounce, so it never overshoots into its neighbours.
pub(crate) const TOAST_PRESENCE: SpringPair =
    SpringPair::new(Spring::new(0.35, 0.0), Spring::new(0.25, 0.0));
/// The spring that moves the stack: its spread when hovered and each toast's depth. Critically
/// damped so cards settle without crossing each other.
pub(crate) const TOAST_STACK: Spring = Spring::new(0.3, 0.0);

/// Menus, context menus and popovers: a rounded panel whose rows sit in an inset container, as the
/// Settings category list does. Each highlight is concentric with the panel's corners.
pub(crate) const MENU_RADIUS: f32 = radius::LG;
pub(crate) const MENU_INSET: f32 = PAGE_NAV_INSET;
pub(crate) const MENU_ITEM_RADIUS: f32 = MENU_RADIUS - MENU_INSET;
pub(crate) const MENU_MIN_WIDTH: f32 = 160.0;
/// The gap between a menu and its trigger, and the rows' height and inner padding.
pub(crate) const MENU_GAP: f32 = 6.0;
/// Keep point-anchored menus inside Rune's anchored-overlay window margin when choosing a side.
pub(crate) const MENU_WINDOW_MARGIN: f32 = 8.0;
pub(crate) const MENU_ROW_HEIGHT: f32 = 23.0;
/// The rows a menu with a search field shows before it scrolls.
pub(crate) const MENU_SEARCH_ROWS: f32 = 10.0;
pub(crate) const MENU_ROW_PADDING: f32 = space::S2;
pub(crate) const MENU_ICON: f32 = 14.0;
pub(crate) const MENU_ICON_GAP: f32 = space::S2;
/// How far a nested menu row, such as a subfolder, steps in from its parent.
pub(crate) const MENU_INDENT: f32 = space::S3;
pub(crate) const MENU_SEPARATOR_GAP: f32 = 3.0;
pub(crate) const MENU_SHADOW_Y: f32 = 8.0;
pub(crate) const MENU_SHADOW_BLUR: f32 = 22.0;
/// The scale a menu panel grows from as it opens.
pub(crate) const MENU_SCALE_FROM: f32 = 0.985;
/// The page menu's header: the page's mark in a rounded tile beside its title and host, above a
/// row of navigation buttons.
pub(crate) const MENU_HEADER_TILE: f32 = 32.0;
pub(crate) const MENU_HEADER_ICON: f32 = 18.0;
pub(crate) const MENU_HEADER_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(14.0, 600.0).lh(19.0);
pub(crate) const MENU_HEADER_PADDING: f32 = space::S2;
pub(crate) const MENU_NAV_WIDTH: f32 = 92.0;
pub(crate) const MENU_NAV_HEIGHT: f32 = 30.0;
pub(crate) const MENU_NAV_GAP: f32 = space::S1;
/// Concentric with the body card, which is concentric with the panel.
pub(crate) const MENU_NAV_RADIUS: f32 = MENU_ITEM_RADIUS - MENU_INSET;

/// Emphasise the current item without changing text size or row height.
pub(crate) fn row_type(current: bool) -> elaris_ui::TextStyle {
    use elaris_ui::tok::type_;
    if current { type_::TITLE } else { type_::BODY }
}

/// Rows in the tab list, and the new-tab and appearance buttons that share their shape.
pub(crate) const ROW_HEIGHT: f32 = 34.0;
pub(crate) const ROW_RADIUS: f32 = radius::MD;
pub(crate) const ROW_PADDING: f32 = space::S2;
pub(crate) const ROW_GAP: f32 = space::S2;
pub(crate) const TAB_GAP: f32 = space::S1;
/// How far a folder's tabs sit in from its header.
pub(crate) const FOLDER_INDENT: f32 = 24.0;
/// The most of a list's width that folder indents take together.
pub(crate) const FOLDER_INDENT_SHARE: f32 = 0.3;
/// The raised look of the active tab.
pub(crate) const ACTIVE_SHADOW_Y: f32 = 1.0;
pub(crate) const ACTIVE_SHADOW_BLUR: f32 = 1.5;
/// How the compact toolbar crossfades to the colour of the page beneath it.
pub(crate) const TOOLBAR_COLOR_MOTION: Spring = motion::CALM;
/// How the floating compact toolbar scales between its full size and its pill.
pub(crate) const TOOLBAR_FLOAT_MOTION: Spring = motion::SETTLE;
/// The blur, in points, the toolbar's contents dissolve into as it changes size.
pub(crate) const TOOLBAR_SWAP_BLUR: f32 = 3.0;
/// The toolbar's contents crossfade and blur into those of its other size.
pub(crate) fn toolbar_content_swap(reduced_motion: bool) -> Transition {
    if reduced_motion {
        return Transition::none();
    }
    Transition::opacity()
        .combined(Transition::blur(TOOLBAR_SWAP_BLUR))
        .springs(SpringPair::new(TOOLBAR_FLOAT_MOTION, TOOLBAR_FLOAT_MOTION))
}
/// How the active tab's highlight moves to the tab pressed.
pub(crate) const SELECTION_MOTION: Spring = motion::SNAPPY;
/// Use the same spatial motion policy for both tab layouts, split panes and drag previews.
pub(crate) fn spatial_motion(reduced: bool, spring: Spring) -> Spring {
    if reduced { Spring::NONE } else { spring }
}

/// The short spring shared by live tab preview movement and the dragged tab's drop.
pub(crate) const TAB_REORDER_MOTION: Spring = Spring::new(0.2, 0.12);
/// How a tab row opens and its gap closes: brisk and without overshoot, so it lands cleanly.
pub(crate) const TAB_PRESENCE_MOTION: Spring = Spring::new(0.22, 0.0);
/// The feathered edge a tab row reveals through as it opens: shallow and quick to clear.
pub(crate) const TAB_PRESENCE_EDGE: elaris_ui::StreamEdge = elaris_ui::edge::FAST_FEATHER;
/// How the rows of a pinned or regular list fold open and shut, a folder's rows as one block.
/// The lists and the sections around them fold on this one spring for its own time, so rows
/// below a folder move with its fold's edge, in its section and in the next.
pub(crate) const TAB_FOLD_MOTION: Spring = Spring::new(0.12, 0.0);
pub(crate) const TAB_DRAG_SCROLL_EDGE: f32 = 34.0;
pub(crate) const TAB_DRAG_SCROLL_MAX: f32 = 520.0;
pub(crate) const TAB_DRAG_SHADOW_Y: f32 = 3.0;
pub(crate) const TAB_DRAG_SHADOW_BLUR: f32 = 8.0;
pub(crate) const FAVOURITE_TILE_HEIGHT: f32 = 48.0;
pub(crate) const FAVOURITE_TILE_MIN_WIDTH: f32 = 40.0;
pub(crate) const FAVOURITE_TILE_RADIUS: f32 = radius::MD;
pub(crate) const FAVOURITE_GAP: f32 = space::S2;
pub(crate) const FAVOURITE_COLUMNS: usize = 4;
pub(crate) const FAVOURITE_ICON: f32 = 20.0;
/// Auto folds a split to icons once each of its panes would get less than this width.
pub(crate) const SPLIT_FOLD_WIDTH: f32 = 96.0;
/// A split's pane folded to its icon: the icon with the same inset on either side.
pub(crate) const SPLIT_FOLDED_PANE: f32 = ICON + 2.0 * ROW_PADDING;
/// The room between a split's panes in the sidebar, and the group's inset around them.
pub(crate) const SPLIT_PANE_GAP: f32 = 2.0;
pub(crate) const SPLIT_INSET: f32 = 3.0;
/// The badge on a folded pane's corner that closes it.
pub(crate) const SPLIT_CLOSE_BADGE: f32 = 14.0;
/// The accent badge on a pinned pane's icon that takes it back to its pinned page.
pub(crate) const SPLIT_BACK_BADGE: f32 = 13.0;
/// The ring that lifts a badge off what it overlaps.
pub(crate) const SPLIT_BADGE_RING: f32 = 1.5;
/// One pane's cell in a favourite tile that holds a split, and the space between cells.
pub(crate) const SPLIT_TILE_PANE: f32 = FAVOURITE_ICON + 4.0;
pub(crate) const SPLIT_TILE_GAP: f32 = 4.0;
pub(crate) const SPLIT_TILE_PANE_RADIUS: f32 = 7.0;

/// The web page's container: how far it sits in from the window's edges, and its corners.
pub(crate) const VIEWPORT_INSET: f32 = space::S1 + space::S1 / 2.0;
// Keep the page's corners concentric with the window's rounded edge: an inset surface
// needs the outer radius minus its inset, or its curve will look oversized at the edge.
pub(crate) const WINDOW_RADIUS: f32 = 20.0;
pub(crate) const VIEWPORT_RADIUS: f32 = (WINDOW_RADIUS - VIEWPORT_INSET).max(0.0);
/// The status badge's inset from the web page container's lower-right corner.
#[cfg(not(feature = "ladybird-bridge"))]
pub(crate) const VIEWPORT_BADGE_INSET: f32 = space::S3;

/// Spaces: the dock of space icons, the tint a space gives the window, and the motion of
/// switching.
///
/// A dock cell is at most `SPACE_CELL_MAX` wide. Once the even share falls under
/// `SPACE_CELL_OPEN` the open space keeps that width and the others shrink, drawn as
/// `SPACE_DOT_SQUEEZED` dots, as Arc's dock does.
pub(crate) const SPACE_CELL_MAX: f32 = 34.0;
/// The room above and below the sidebar's bottom row of buttons, which the dock shares.
pub(crate) const SIDEBAR_FOOT_PADDING: f32 = space::S1;
pub(crate) const SPACE_CELL_OPEN: f32 = 22.0;
/// The mark a space with no icon draws, and the one every space but the open one draws in a
/// squeezed dock.
pub(crate) const SPACE_DOT: f32 = 8.0;
pub(crate) const SPACE_DOT_SQUEEZED: f32 = 4.0;
/// A space's icon, the size of the other toolbar buttons' glyphs.
pub(crate) const SPACE_ICON: f32 = ICON;
/// How faint the mark of a space that is not on screen is drawn.
pub(crate) const SPACE_DIM_OPACITY: f32 = 0.45;
/// The tint of a space's colour at the top and the foot of the window.
/// The height of a theme tile's preview.
pub(crate) const THEME_TILE_HEIGHT: f32 = 56.0;
pub(crate) const SPACE_TINT_TOP: f32 = 0.22;
pub(crate) const SPACE_TINT_BOTTOM: f32 = 0.06;
/// The feedback past the last space (Arc's `NewSpaceSwipe`): a strip at the sidebar's edge that
/// clips a disc, which rides a spring that swings a little past and settles.
/// The glow at the sidebar's edge while pulling to make a space: how far it reaches into the
/// sidebar and up and down the edge, its peak light, and the share of that it has before the
/// ring is full.
pub(crate) const SPACE_GLOW_WIDTH: f32 = 90.0;
pub(crate) const SPACE_GLOW_HEIGHT: f32 = 260.0;
pub(crate) const SPACE_GLOW_ALPHA: f32 = 0.22;
pub(crate) const SPACE_GLOW_FLOOR: f32 = 0.5;
/// The shadow under the space creator cards.
pub(crate) const SPACE_EDGE_SHADOW_Y: f32 = 2.0;
pub(crate) const SPACE_EDGE_SHADOW_BLUR: f32 = 8.0;
pub(crate) const SPACE_EDGE_STRIP: f32 = 82.0;
pub(crate) const SPACE_EDGE_DISC: f32 = 30.0;
pub(crate) const SPACE_EDGE_REST_GAP: f32 = 12.0;
pub(crate) const SPACE_EDGE_START_PAST: f32 = 5.0;
pub(crate) const SPACE_EDGE_RING: f32 = 1.75;
/// How faint the ring's track is before the pull fills it.
pub(crate) const SPACE_EDGE_TRACK_ALPHA: f32 = 0.22;
pub(crate) const SPACE_EDGE_READY_ALPHA: f32 = 0.16;
pub(crate) const SPACE_EDGE_GLYPH: f32 = 14.0;
pub(crate) const SPACE_EDGE_SPRING: Spring = Spring::new(0.4, 0.2);
/// A swipe that ends settles on a space with this spring: critically damped, as Arc's is.
pub(crate) const SPACE_SETTLE: Spring = Spring::new(0.2, 0.0);
/// The ring around the badge the editor shows.
pub(crate) const SPACE_RING_WIDTH: f32 = 1.5;
/// The page that makes a space: its padding, the gaps between sections, its title, the cards
/// fanned across its top and the rows' shape.
pub(crate) const SPACE_CREATOR_PADDING: f32 = space::S3 + space::S1;
pub(crate) const SPACE_CREATOR_GAP: f32 = space::S3;
pub(crate) const SPACE_CREATOR_TITLE: elaris_ui::TextStyle = elaris_ui::TextStyle::new(18.0, 700.0);
pub(crate) const SPACE_CREATOR_ARRIVAL: f32 = 40.0;
/// A long flight to the dock should stop at the mark without overshooting the window.
pub(crate) const SPACE_CREATOR_LAND: Spring = Spring::new(0.4, 0.0);
pub(crate) const SPACE_CREATOR_CARD_W: f32 = 52.0;
pub(crate) const SPACE_CREATOR_CARD_H: f32 = 64.0;
pub(crate) const SPACE_CREATOR_CARD_STEP: f32 = 38.0;
pub(crate) const SPACE_CREATOR_CARD_RADIUS: f32 = 10.0;
pub(crate) const SPACE_CREATOR_CARD_GLYPH: f32 = 22.0;
pub(crate) const SPACE_CREATOR_LIFT: f32 = 8.0;
/// How far the outer cards turn, in radians.
pub(crate) const SPACE_CREATOR_FAN: f32 = 0.14;
pub(crate) const SPACE_CREATOR_ROW_HEIGHT: f32 = 34.0;
pub(crate) const SPACE_CREATOR_ROW_PADDING: f32 = space::S3;
pub(crate) const SPACE_CREATOR_ROW_RADIUS: f32 = radius::MD;
pub(crate) const SPACE_CREATOR_CHIP_HEIGHT: f32 = 24.0;
pub(crate) const SPACE_CREATOR_BADGE: f32 = 34.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_rows_start_promptly_and_skip_delays_with_reduced_motion() {
        assert_eq!(overlay_row_delay(0, false), 0.0);
        assert_eq!(overlay_row_delay(200, false), OVERLAY_ROW_MAX_DELAY);
        assert_eq!(overlay_row_delay(200, true), 0.0);
    }

    #[test]
    fn page_selection_follows_the_accent() {
        let (light, dark) = page_selection_colors(Accent::Named(AccentColor::Blue));
        // Opaque on light pages, for Ladybird to make translucent; translucent on dark ones.
        assert_eq!(light >> 24, 0xff);
        assert_eq!(
            dark >> 24,
            (PAGE_SELECTION_DARK_ALPHA * 255.0).round() as u32
        );
        // Light enough that dark text stays readable through it.
        assert!(light & 0xff > 0xc0, "{light:#010x}");
        assert_ne!(
            page_selection_colors(Accent::Named(AccentColor::Pink)),
            (light, dark)
        );
    }

    #[test]
    fn sidebar_fills_follow_window_tint() {
        for dark in [false, true] {
            let accent = AccentColor::Blue;
            let clear = palette(dark, true, 0, accent);
            let tinted = palette(dark, true, 50, accent);
            let solid = palette(dark, false, 50, accent);
            for (clear, tinted, solid) in [
                (
                    clear.address_field,
                    tinted.address_field,
                    solid.address_field,
                ),
                (clear.tab_active, tinted.tab_active, solid.tab_active),
                (clear.tab_drag, tinted.tab_drag, solid.tab_drag),
            ] {
                assert!(0.0 < clear.a && clear.a < tinted.a && tinted.a < solid.a);
                assert_eq!(solid.a, 1.0);
            }
            assert_eq!(tinted.text.a, 1.0);
        }
    }

    #[test]
    fn folder_colours_stand_out_on_the_sidebar_and_the_picker() {
        let custom = |hex: &str| {
            let settings = Settings {
                background_color: BackgroundColor::from_hex(hex),
                background_opacity: 100,
                glass_enabled: false,
                ..Settings::default()
            };
            resolved(&settings.look(None), false)
        };
        let themes = [false, true]
            .map(|dark| palette(dark, true, 100, AccentColor::ALL[0]))
            .into_iter()
            // Greys around where the interface turns dark, the closest a folder colour gets.
            .chain(["#b0b0b0", "#a0a0a0", "#909090", "#808080", "#d0a070"].map(custom));
        for theme in themes {
            let window = theme.window.alpha(1.0);
            let tinted = paint(theme.hover.alpha(theme.hover.a * 0.75), window);
            let panel = theme.overlay_panel;
            for color in FolderColor::ALL {
                let sidebar = theme.folder_ink(Some(color));
                let picker = theme.folder_picker_ink(Some(color));
                for (ink, surface) in [
                    (sidebar, window),
                    (sidebar, paint(theme.hover, window)),
                    (sidebar, paint(theme.hover, tinted)),
                    (picker, panel),
                    (picker, paint(theme.hover, panel)),
                    (picker, paint(theme.overlay_selected, panel)),
                ] {
                    let ratio = contrast(ink, surface);
                    let dark = theme.dark;
                    assert!(ratio >= 3.0, "{color:?} (dark={dark}): {ratio:.2} < 3");
                }
            }
        }
        // The usual sidebar keeps each colour as designed.
        let light = palette(false, true, 100, AccentColor::ALL[0]);
        assert_eq!(
            light.folder_ink(Some(FolderColor::Orange)).hex(),
            folder_color(FolderColor::Orange, false).hex()
        );
    }

    #[test]
    fn floating_icon_buttons_remain_legible_over_web_content() {
        for dark in [false, true] {
            let theme = palette(dark, true, 100, AccentColor::ALL[0]);
            assert_eq!(theme.overlay_panel.a, 1.0);
            assert!(contrast(theme.control_border, theme.overlay_panel) >= 3.0);
            for state in [Color::TRANSPARENT, theme.hover, theme.press] {
                assert!(contrast(theme.icon, paint(state, theme.overlay_panel)) >= 4.5);
            }
        }
    }

    #[test]
    fn kit_labels_and_focus_are_readable_on_derived_surfaces() {
        for dark in [false, true] {
            for accent in AccentColor::ALL {
                let theme = palette(dark, true, 100, accent);
                for base in [theme.settings_surface, theme.overlay_panel] {
                    let kit = theme.kit(base);
                    for surface in [kit.c.bg_base, kit.c.surface_raised, kit.c.bg_button_neutral] {
                        for state in [Color::TRANSPARENT, kit.c.hover, kit.c.pressed] {
                            let background = paint(state, surface);
                            assert!(contrast(kit.c.text_base, background) >= 4.5);
                            assert!(contrast(kit.c.text_faint, background) >= 4.5);
                            assert!(contrast(kit.c.icon_muted, background) >= 3.0);
                            let ratio = contrast(kit.c.border_focus, background);
                            assert!(
                                ratio >= 3.0,
                                "kit focus for {accent:?} (dark={dark}): {ratio:.2} < 3"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn address_and_favourite_wells_sit_below_the_current_tab() {
        for dark in [false, true] {
            for accent in AccentColor::ALL {
                let t = palette(dark, false, 100, accent);
                let well = t.address_field.luminance();
                let window = t.window.luminance();
                let active = t.tab_active.luminance();
                assert!(well < active);
                assert_eq!(
                    well > window,
                    dark,
                    "only dark wells are lighter than the rail"
                );
            }
        }
    }

    /// A theme's own look with glass off, so the window is opaque to measure against.
    fn solid(spec: &elaris_core::theme::ThemeSpec, system_dark: bool) -> Theme {
        let mut look = Look::new(&Settings::default(), spec);
        look.glass_enabled = false;
        for_look(&look, system_dark)
    }

    #[test]
    fn every_preset_keeps_chrome_readable_in_either_system_appearance() {
        for (id, spec) in elaris_core::theme::presets::all() {
            for system_dark in [false, true] {
                let t = solid(spec, system_dark);
                assert_eq!(t.window.a, 1.0);
                for (role, base) in [
                    ("window", t.window),
                    ("active tab", t.tab_active),
                    ("address field", t.address_field),
                ] {
                    let base = paint(base, t.window);
                    for treatment in [Color::TRANSPARENT, t.hover, t.press] {
                        let background = paint(treatment, base);
                        for (name, foreground, minimum) in [
                            ("text", t.text, 4.5),
                            ("muted text", t.text_muted, 4.5),
                            ("icon", t.icon, 3.0),
                            ("focus", t.focus, 3.0),
                        ] {
                            let ratio = contrast(foreground, background);
                            assert!(
                                ratio >= minimum,
                                "{id} {role} {name} (system dark {system_dark}): {ratio:.2}"
                            );
                        }
                    }
                }
                if let Some(to) = t.window_to {
                    for name_and_color in [("text", t.text), ("muted", t.text_muted)] {
                        assert!(contrast(name_and_color.1, to) >= 4.5, "{id} gradient end");
                    }
                }
            }
        }
    }

    #[test]
    fn a_theme_decides_light_or_dark_whatever_the_system_says() {
        use elaris_core::theme::Mode;
        for (id, spec) in elaris_core::theme::presets::all() {
            for system_dark in [false, true] {
                let want = match spec.mode {
                    Some(Mode::Dark) => Some(true),
                    Some(Mode::Light) => Some(false),
                    _ => None,
                };
                assert_eq!(
                    want.unwrap_or(system_dark),
                    solid(spec, system_dark).dark,
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn a_custom_accent_and_pinned_colours_reach_the_theme_and_contrast_still_wins() {
        use elaris_core::theme::{Accent, Rgba, ThemeSpec};
        let mut spec = ThemeSpec {
            accent: Some(Accent::Custom(Rgba::rgb(0x12, 0xab, 0x56))),
            ..ThemeSpec::default()
        };
        spec.overrides
            .insert("text_muted".into(), Rgba::rgb(0x10, 0x10, 0x10));
        spec.overrides
            .insert("tab_active".into(), Rgba::parse("#ff000080").unwrap());
        let t = solid(&spec, true);
        assert_eq!(t.text_muted, color_of(Rgba::rgb(0x10, 0x10, 0x10)));
        assert!((t.tab_active.a - 0.5).abs() < 0.01);
        assert!(t.accent.to_oklab()[1].hypot(t.accent.to_oklab()[2]) > 0.05);
        assert_ne!(
            t.accent,
            solid(&ThemeSpec::default(), true).accent,
            "the custom accent replaces the blue"
        );
        // Increase Contrast beats a pinned colour: muted copy takes the text colour.
        follow_system_contrast(true);
        let strong = solid(&spec, true);
        follow_system_contrast(false);
        assert_eq!(strong.text_muted, strong.text.alpha(1.0));
    }

    #[test]
    fn a_gradient_theme_fades_the_window_and_a_plain_one_does_not() {
        let presets = elaris_core::theme::presets::all();
        let spec = |id: &str| {
            presets
                .iter()
                .find(|(known, _)| *known == id)
                .unwrap()
                .1
                .clone()
        };
        let aurora = solid(&spec("aurora"), true);
        let to = aurora.window_to.expect("aurora fades");
        assert_ne!(to, aurora.window);
        assert!(solid(&spec("graphite"), true).window_to.is_none());
        assert!(solid(&spec("elaris"), true).window_to.is_none());
    }

    #[test]
    fn chrome_contrast_in_both_appearances() {
        for dark in [false, true] {
            for accent in AccentColor::ALL {
                let t = palette(dark, true, 100, accent);
                for (role, base) in [
                    ("sidebar and inactive tabs", t.window),
                    ("active tabs", t.tab_active),
                    ("dragged tabs", t.tab_drag),
                    ("address launcher", t.address_field),
                    ("native pages", t.page),
                    ("settings groups", t.settings_surface),
                    ("overlay input and status", t.overlay_panel),
                    (
                        "selected overlay row",
                        paint(t.overlay_selected, t.overlay_panel),
                    ),
                ] {
                    assert_eq!(t.window.a, 1.0, "{role} must have a stable backdrop");
                    // Fields stay translucent over glass; they read against the window below.
                    let base = paint(base, t.window);
                    for treatment in [Color::TRANSPARENT, t.hover, t.press] {
                        let background = paint(treatment, base);
                        for (foreground, minimum) in [
                            (t.text, 4.5),
                            (t.text_muted, 4.5),
                            (t.icon, 3.0),
                            (t.focus, 3.0),
                        ] {
                            let ratio = contrast(foreground, background);
                            assert!(
                                ratio >= minimum,
                                "{role} (accent={accent:?}, dark={dark}): {ratio:.2} < {minimum}"
                            );
                        }
                    }
                }
                assert!(contrast(t.text, t.selection) >= 4.5);
                assert!(contrast(t.tab_drop_indicator, t.window) >= 3.0);
                for background in [t.address_field, t.window, t.settings_surface] {
                    assert!(contrast(t.control_border, background) >= 3.0);
                }
            }
        }
    }

    #[test]
    fn increased_contrast_meets_enhanced_ratios_on_every_surface() {
        for dark in [false, true] {
            for accent in AccentColor::ALL {
                let normal = palette(dark, true, 100, accent);
                let t = palette(dark, true, 100, accent).with_increased_contrast();
                for background in [
                    t.window,
                    t.tab_active,
                    t.address_field,
                    t.page,
                    t.settings_surface,
                    t.overlay_panel,
                ] {
                    let base = paint(background, t.window);
                    for foreground in [t.text, t.text_muted, t.icon] {
                        let ratio = contrast(foreground, base);
                        assert!(ratio >= 7.0, "copy (dark={dark}): {ratio:.2} < 7");
                    }
                    for (name, foreground) in [
                        ("focus ring", t.focus),
                        ("control border", t.control_border),
                        ("overlay border", t.overlay_border),
                    ] {
                        let ratio = contrast(foreground, base);
                        assert!(ratio >= 4.5, "{name} (dark={dark}): {ratio:.2} < 4.5");
                    }
                    let ratio = contrast(t.separator, base);
                    assert!(ratio >= 3.0, "separator (dark={dark}): {ratio:.2} < 3");
                }
                // Only strokes and copy change; the surfaces keep the identity.
                assert_eq!(t.window, normal.window);
                assert_eq!(t.accent, normal.accent);
                assert_eq!(t.tab_active, normal.tab_active);
            }
        }
    }

    #[test]
    fn themes_follow_the_systems_contrast_preference() {
        let settings = Settings::default();
        follow_system_contrast(false);
        let normal = for_settings(&settings, false);
        follow_system_contrast(true);
        let increased = for_settings(&settings, false);
        follow_system_contrast(false);
        assert_ne!(normal.text_muted, normal.text);
        assert_eq!(increased.text_muted, increased.text);
        assert_ne!(normal.control_border, increased.control_border);
    }

    #[cfg(elaris_ui = "linux")]
    #[test]
    fn wayland_tint_softens_the_backdrop_without_an_opaque_maximum() {
        let mut settings = Settings {
            glass_enabled: true,
            tint_opacity: 0,
            ..Settings::default()
        };
        follow_compositor_blur(true);
        assert_eq!(window_alpha(&settings.look(None)), 0.0);
        settings.tint_opacity = Settings::default().tint_opacity;
        assert!(window_alpha(&settings.look(None)) > 0.25);
        settings.tint_opacity = 100;
        assert!((window_alpha(&settings.look(None)) - WAYLAND_MAX_TINT).abs() < f32::EPSILON);
        follow_compositor_blur(false);
        assert_eq!(window_alpha(&settings.look(None)), 1.0);
    }

    #[test]
    fn glass_shows_through_the_tint_where_the_system_blurs() {
        let settings = Settings {
            glass_enabled: true,
            tint_opacity: 20,
            ..Settings::default()
        };
        let mac = cfg!(elaris_ui = "macos");
        for blur in [false, true] {
            follow_compositor_blur(blur);
            let glass_on = mac || blur;
            assert_eq!(glass(&settings.look(None)), glass_on);
            assert_eq!(for_settings(&settings, true).window.a == 1.0, !glass_on);
        }
        follow_compositor_blur(false);
        let off = Settings {
            glass_enabled: false,
            ..settings
        };
        follow_compositor_blur(true);
        assert!(!glass(&off.look(None)), "the setting still turns glass off");
        follow_compositor_blur(false);
    }

    #[test]
    fn default_theme_follows_the_system_appearance() {
        let settings = Settings::default();
        for system_dark in [false, true] {
            assert_eq!(for_settings(&settings, system_dark).dark, system_dark);
        }
    }
}
