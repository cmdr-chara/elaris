// SPDX-License-Identifier: GPL-3.0-only

//! The interface's colours and measurements, in one place. Every colour the interface draws is
//! a token of [`Theme`], named for what it is for, with a light and a dark value here; sizes
//! build on Rune's spacing and radius scales.

mod tokens;
pub(crate) use tokens::*;
#[cfg(test)]
mod tests;

use std::hash::{DefaultHasher, Hash, Hasher};

use elaris_ui::{Color, oklch, oklcha};
use elaris_ui_kit::{
    ButtonMetrics, Kit, PaletteFocus, PaletteSeed, SegmentedLook, SegmentedMetrics,
};

use elaris_core::appearance::{Accent, AccentColor, GlassStyle};
use elaris_core::settings::Settings;

/// The hue every neutral leans toward, a cool grey.
const HUE: f32 = 265.0;
const OVERLAY_GLASS_ALPHA: f32 = 0.45;
/// Maximum tint over macOS glass; the frost material supplies the rest.
const GLASS_MAX_TINT: f32 = 0.55;
/// Wayland blur is untinted. Leave some backdrop visible even at maximum tint.
const WAYLAND_MAX_TINT: f32 = 0.85;
/// Native internal pages sit just above the window tint while still letting glass show through.
const INTERNAL_PAGE_OPACITY_BOOST: f32 = 0.08;
/// The most opaque the selected tab and the address field get over glass, at full blur.
const GLASS_MAX_CHROME_ALPHA: f32 = 0.7;
const GLASS_MAX_FIELD_ALPHA: f32 = 0.55;
const DARK_BELOW_LIGHTNESS: f32 = 0.62;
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
    static REDUCED_TRANSPARENCY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn follow_system(cx: &elaris_ui::Cx<crate::app::AppState>) {
    follow_system_contrast(cx.system_increased_contrast());
    follow_compositor_blur(cx.window_backdrop_supported(elaris_ui::WindowBackdrop::Blur));
    REDUCED_TRANSPARENCY.set(cx.system_reduced_transparency());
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
    pub(crate) dark: bool,
    /// The window behind the sidebar and around the page.
    pub(crate) window: Color,
    /// The page's container, seen before a page draws.
    pub(crate) page: Color,
    /// Background for Elaris pages, slightly more opaque than the window tint.
    pub(crate) internal_page: Color,
    /// Soft surface behind cohesive settings groups. It thins with the window tint so glass
    /// reads through it.
    pub(crate) settings_surface: Color,
    /// The settings pane and search field behind the grouped rows.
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
    /// Resting window controls and the cross-platform tab-style preview.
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
    pub(crate) fn window_accent_ink(&self) -> Color {
        let surfaces = [self.window];
        ink_on(self.accent, &surfaces, 4.5)
    }

    /// A number that stands for everything in the theme, for what is kept as drawn until it
    /// changes. Naming every field here leaves none out.
    pub(crate) fn digest(&self) -> u64 {
        let Self {
            dark,
            window,
            page,
            internal_page,
            settings_surface,
            settings_panel,
            separator,
            text,
            text_muted,
            icon,
            accent,
            build_badge_dev_fill,
            build_badge_dev_text,
            build_badge_alpha_fill,
            build_badge_alpha_text,
            build_badge_edge,
            window_control,
            address_field,
            control_border,
            focus,
            danger,
            selection,
            hover,
            press,
            tab_active,
            tab_active_shadow,
            tab_drag,
            tab_drop_indicator,
            overlay_scrim,
            overlay_panel,
            overlay_glass,
            overlay_border,
            overlay_shadow,
            overlay_selected,
            overlay_well,
            overlay_header,
            overlay_control,
            overlay_control_hover,
            disabled_opacity,
        } = self;
        let mut hasher = DefaultHasher::new();
        (dark, disabled_opacity.to_bits()).hash(&mut hasher);
        window_control.hash(&mut hasher);
        [
            window,
            page,
            internal_page,
            settings_surface,
            settings_panel,
            separator,
            text,
            text_muted,
            icon,
            accent,
            build_badge_dev_fill,
            build_badge_dev_text,
            build_badge_alpha_fill,
            build_badge_alpha_text,
            build_badge_edge,
            address_field,
            control_border,
            focus,
            danger,
            selection,
            hover,
            press,
            tab_active,
            tab_active_shadow,
            tab_drag,
            tab_drop_indicator,
            overlay_scrim,
            overlay_panel,
            overlay_glass,
            overlay_border,
            overlay_shadow,
            overlay_selected,
            overlay_well,
            overlay_header,
            overlay_control,
            overlay_control_hover,
        ]
        .hash(&mut hasher);
        hasher.finish()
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
        let mut buttons = ButtonMetrics::kit(&kit);
        buttons.regular.height = ACTION_HEIGHT;
        buttons.regular.radius = FIELD_RADIUS;
        kit.metrics.button = Some(buttons);
        kit.metrics.segmented = Some(SegmentedMetrics {
            height: ACTION_HEIGHT,
            padding_x: 9.0,
            radius: 10.0,
            inset: 3.0,
            gap: 2.0,
        });
        let base = surface.alpha(1.0);
        kit.metrics.segmented_look = Some(SegmentedLook {
            track: base.mix(self.text, if self.dark { 0.02 } else { 0.08 }),
            selection: if self.dark {
                base.mix(self.text, 0.11)
            } else {
                Color::WHITE
            },
            shadow: elaris_ui::Shadow {
                y: 1.0,
                blur: 3.0,
                color: Color::BLACK.alpha(if self.dark { 0.25 } else { 0.13 }),
                ..Default::default()
            },
        });
        kit.c.bg_button_neutral = surface
            .alpha(1.0)
            .mix(self.text, if self.dark { 0.025 } else { 0.10 });
        kit.c.bg_icon_button_contrast = self.text;
        kit.c.submit_fg = self.overlay_panel.alpha(1.0);
        kit.c.submit_icon = kit.c.submit_fg;
        kit.c.submit_highlight = Color::TRANSPARENT;
        let input = kit.elevation.input().to_vec();
        kit.elevation = kit.elevation.with_input(input);
        kit.elevation.button_neutral.clear();
        kit.elevation.button_contrast.clear();
        let mut sizes = elaris_ui_kit::SwitchMetrics::NS_SWITCH;
        sizes.mini = sizes.small;
        kit.metrics.switch = Some(sizes);
        kit.metrics.switch_look = Some(elaris_ui_kit::SwitchLook::flat(&kit));
        kit.elevation.switch_off.clear();
        kit.elevation.switch_on.clear();
        let c = &mut kit.c;
        c.knob = Color::WHITE;
        c.knob_on = Color::WHITE;
        c.bg_accent = c.bg_accent.alpha(1.0);
        c.layer_04 = c
            .bg_base
            .alpha(1.0)
            .mix(c.text_base.alpha(1.0), if kit.dark { 0.14 } else { 0.13 });
        kit.metrics.dialog = Some(elaris_ui_kit::DialogMetrics {
            radius: DIALOG_RADIUS,
            padding: DIALOG_INSET,
            title: Some(DIALOG_TITLE),
        });
        kit
    }

    pub(crate) fn dialog_well(&self) -> Color {
        self.overlay_panel
            .mix(self.text, if self.dark { 0.012 } else { 0.075 })
    }

    pub(crate) fn dialog_kit(&self) -> Kit {
        let mut kit = self.kit(self.overlay_panel);
        if let Some(buttons) = &mut kit.metrics.button {
            buttons.regular.radius = ACTION_HEIGHT / 2.0;
        }
        kit.c.layer_01 = self.overlay_panel;
        kit.c.bg_accent = ink_on(self.accent, &[Color::WHITE], 4.5);
        kit.c.bg_icon_button_contrast = kit.c.bg_accent;
        kit.c.submit_fg = Color::WHITE;
        kit.c.submit_icon = Color::WHITE;
        kit.c.bg_button_neutral = self
            .overlay_panel
            .mix(self.text, if self.dark { 0.018 } else { 0.11 });
        kit.c.scrim = Color::BLACK.alpha(if self.dark { 0.48 } else { 0.28 });
        kit
    }
}

/// The palette for a dark or light interface, as the appearance setting alone makes it.
#[cfg(test)]
pub(crate) fn palette(dark: bool, glass_enabled: bool, tint_opacity: u8) -> Theme {
    let alpha = if glass_enabled {
        f32::from(tint_opacity.min(100)) / 100.0
    } else {
        1.0
    };
    tinted(dark, alpha, glass_enabled, Accent::Named(AccentColor::Blue))
}

pub(crate) fn for_settings(settings: &Settings, system_dark: bool) -> Theme {
    let mut theme = tinted(
        system_dark,
        panel_alpha(settings),
        panel_glass(settings),
        settings.accent(),
    );
    theme.window = theme.window.alpha(window_alpha(settings));
    if INCREASED_CONTRAST.get() {
        theme.with_increased_contrast()
    } else {
        theme
    }
}

/// Glass over a web page can have the opposite contrast to the browser window.
pub(crate) fn toolbar_theme(look: &Settings, background: Color) -> Theme {
    let dark = background.to_oklab()[0] < DARK_BELOW_LIGHTNESS;
    for_settings(look, dark)
}
/// Whether the window draws glass: available on macOS, and on Linux where the compositor blurs
/// behind the window. Elsewhere the window stays opaque whatever the setting says.
pub(crate) fn glass_supported() -> bool {
    cfg!(elaris_ui = "macos") || COMPOSITOR_BLUR.get()
}

pub(crate) fn glass(look: &Settings) -> bool {
    look.glass_enabled && glass_supported() && !REDUCED_TRANSPARENCY.get()
}

pub(crate) fn panel_glass(look: &Settings) -> bool {
    !REDUCED_TRANSPARENCY.get() && (cfg!(elaris_ui = "macos") || glass(look))
}

impl Theme {
    #[cfg(target_os = "macos")]
    pub(super) fn glass_scheme(&self) -> elaris_ui::ColorScheme {
        if self.dark {
            elaris_ui::ColorScheme::Dark
        } else {
            elaris_ui::ColorScheme::Light
        }
    }

    /// Hosts `content` in a native glass surface when `enabled`. Only macOS has one; elsewhere the
    /// authored fill and blur stay, so callers need no platform check.
    pub(super) fn native_glass_panel(
        &self,
        cx: &mut elaris_ui::Cx<crate::app::AppState>,
        enabled: bool,
        key: &'static str,
        radius: f32,
        content: elaris_ui::El,
    ) -> elaris_ui::El {
        #[cfg(target_os = "macos")]
        if enabled {
            return cx.native_glass_with_scheme(
                key,
                radius.round() as u32,
                self.glass_scheme(),
                content,
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (cx, enabled, key, radius);
        content
    }
}

/// How much of the window's tint covers the glass behind it.
pub(crate) fn window_alpha(look: &Settings) -> f32 {
    if glass(look) { panel_alpha(look) } else { 1.0 }
}

fn panel_alpha(look: &Settings) -> f32 {
    if !panel_glass(look) {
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
pub(crate) fn frosts(look: &Settings) -> bool {
    cfg!(elaris_ui = "macos") && glass(look) && look.glass_style == GlassStyle::Liquid
}

fn tinted(dark: bool, alpha: f32, glass: bool, choice: Accent) -> Theme {
    let neutral = |lightness, chroma| oklch(lightness, chroma, HUE);
    let ink = neutral;
    let accent_swatch = accent_of(choice);
    let accent = accent_focus_color(choice, dark);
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
            window: neutral(0.185, 0.004).alpha(alpha),
            page: neutral(0.232, 0.005),
            internal_page: neutral(0.218, 0.005)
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
            window: neutral(0.956, 0.007).alpha(alpha),
            page: oklch(1.0, 0.0, 0.0),
            internal_page: neutral(0.978, 0.005)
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
    // Ladybird takes sRGB bytes; `Color` is linear, so the channels are encoded first.
    let argb = |color: Color| {
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
        let [r, g, b] = [color.r, color.g, color.b].map(elaris_ui::color::srgb_encode);
        channel(color.a) << 24 | channel(r) << 16 | channel(g) << 8 | channel(b)
    };
    let light = swatch.mix(Color::WHITE, PAGE_SELECTION_LIGHT_MIX);
    let dark = Color {
        a: PAGE_SELECTION_DARK_ALPHA,
        ..swatch
    };
    (argb(light), argb(dark))
}

pub(crate) fn accent_of(accent: Accent) -> Color {
    match accent {
        Accent::Named(named) => accent_color(named),
        Accent::Desktop(rgb) => {
            let [r, g, b] =
                rgb.map(|channel| elaris_ui::color::srgb_decode(f32::from(channel) / 255.));
            Color { r, g, b, a: 1. }
        }
    }
}
fn accent_focus_color(accent: Accent, dark: bool) -> Color {
    let lightness = if dark { 0.72 } else { 0.55 };
    let (chroma, hue) = match accent {
        Accent::Named(named) => {
            let (_, chroma, hue) = accent_values(named);
            (chroma, hue)
        }
        Accent::Desktop(_) => {
            let [_, a, b, _] = accent_of(accent).to_oklab();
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
fn ink_on(color: Color, surfaces: &[Color], minimum: f32) -> Color {
    if surfaces
        .iter()
        .all(|&surface| contrast(color, surface) >= minimum)
    {
        return color;
    }
    let [start, a, b, _] = color.to_oklab();
    let (chroma, hue) = (a.hypot(b), b.atan2(a).to_degrees());
    let darken = surfaces.iter().all(|surface| surface.luminance() > 0.18);
    let mut lightness = start;
    loop {
        let ink = oklch(lightness, chroma, hue);
        let legible = surfaces
            .iter()
            .all(|&surface| contrast(ink, surface) >= minimum);
        if legible || !(0.0..=1.0).contains(&lightness) {
            return ink;
        }
        lightness += if darken { -0.01 } else { 0.01 };
    }
}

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
