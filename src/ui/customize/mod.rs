// SPDX-License-Identifier: GPL-3.0-only

//! The Customize popover: what fills the window behind the interface. On macOS it is a native
//! popover beside the sidebar (`platform::macos::customize`); elsewhere a Rune panel in the same
//! place. Both draw [`panel`].

mod controls;

use std::f32::consts::FRAC_PI_2;

use elaris_ui::tok::type_;
use elaris_ui::{Color, El, Side, TextEdit, Transition, Tx, col, el, icon, row, text, text_input};

use controls::{labelled, percent, slider, square, to_percent};

use crate::app::AppState;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};
use elaris_core::appearance::BackgroundColor;
use elaris_core::settings::Settings;

/// The controls the popover shows. Glass and colour apply together; a page only chooses which
/// to tune.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Glass,
    Color,
}

/// The open popover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Customize {
    pub(crate) page: Page,
    /// The anchor in global screen points, once laid out, for the native popover.
    pub(crate) screen_anchor: Option<[f32; 4]>,
}

/// The text field and its platform-specific state callbacks.
pub(crate) struct ColorInput<'a, S> {
    pub(crate) text: &'a TextEdit,
    pub(crate) edit: fn(&mut S) -> &mut TextEdit,
    pub(crate) changed: fn(&mut S, &mut Tx),
}

/// One edit from the popover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    /// Shows the other controls; changes no setting.
    Page(Page),
    /// Glass tint, 0 through 100. On macOS this also blends in the frosted material.
    Blur(u8),
    /// The window's colour, or `None` for the default theme.
    Color(Option<BackgroundColor>),
    /// How strongly the colour shows. Picks the default picker colour if there's none yet.
    Opacity(u8),
}

impl Change {
    /// Applies the change to `settings`.
    pub(crate) fn apply(self, settings: &mut Settings) {
        match self {
            Change::Page(_) => {}
            Change::Blur(blur) => settings.set_tint_opacity(blur),
            Change::Color(color) => settings.set_background_color(color),
            Change::Opacity(opacity) => {
                let color = settings.background_color.unwrap_or_default();
                settings.set_background_color(Some(color));
                settings.set_background_opacity(opacity);
            }
        }
    }
}

/// The popover offers glass on macOS and on Linux, where the compositor draws the blur.
const GLASS: bool = cfg!(any(elaris_ui = "macos", elaris_ui = "linux"));

/// Platforms without glass only offer colour.
fn shown(page: Page) -> Page {
    if GLASS { page } else { Page::Color }
}

/// The popover's content size on `page`: the colour page is taller than the glass one.
pub(crate) fn size(page: Page) -> (f32, f32) {
    let inner = inner_width();
    let header = theme::CUSTOMIZE_LABEL_HEIGHT + theme::CUSTOMIZE_GAP;
    let tiles = if GLASS {
        theme::CUSTOMIZE_TILE_HEIGHT + theme::CUSTOMIZE_GAP
    } else {
        0.0
    };
    let labelled = theme::CUSTOMIZE_LABEL_GAP + theme::CUSTOMIZE_LABEL_HEIGHT;
    let body = match shown(page) {
        Page::Glass => theme::CUSTOMIZE_THUMB + labelled,
        Page::Color => {
            inner
                + (theme::CUSTOMIZE_GAP + theme::CUSTOMIZE_THUMB) * 2.0
                + labelled
                + theme::CUSTOMIZE_GAP
                + theme::FIELD_HEIGHT
        }
    };
    (
        theme::CUSTOMIZE_WIDTH,
        theme::CUSTOMIZE_PADDING * 2.0 + header + tiles + body,
    )
}

/// The width inside the popover's padding, which every control spans.
pub(crate) fn inner_width() -> f32 {
    theme::CUSTOMIZE_WIDTH - theme::CUSTOMIZE_PADDING * 2.0
}

/// The rect the popover points at in window points, and the side it opens on.
pub(crate) fn anchor(state: &AppState, window: [f32; 2]) -> ([f32; 4], Side) {
    let rect = if crate::ui::sidebar::floating(state) {
        let [x, y, width, height] = state.sidebar.peek_rect;
        let edge = if state.sidebar_on_right() {
            x - 1.0
        } else {
            x + width
        };
        [edge, y, 1.0, height]
    } else if state.sidebar_on_right() {
        [window[0] - state.sidebar.width - 1.0, 0.0, 1.0, window[1]]
    } else {
        [state.sidebar.width, 0.0, 1.0, window[1]]
    };
    (rect, side(state))
}

/// The side of its anchor the popover opens on: over the page, away from the sidebar.
pub(crate) fn side(state: &AppState) -> Side {
    if state.sidebar_on_right() {
        Side::Left
    } else {
        Side::Right
    }
}

/// Lays out an empty element over the anchor, so the native popover learns where it is on screen.
#[cfg(elaris_ui = "macos")]
pub(crate) fn screen_anchor(state: &AppState, layer: &mut Vec<El>, window: [f32; 2]) {
    if state.customize.is_none() {
        return;
    }
    let ([x, y, w, h], _) = anchor(state, window);
    layer.push(
        el().key("customize-anchor")
            .absolute(x, y)
            .size(w, h)
            .a11y_hidden()
            .on_screen_layout(|state: &mut AppState, rect| {
                if let Some(open) = &mut state.customize
                    && open.screen_anchor != Some(rect)
                {
                    open.screen_anchor = Some(rect);
                    crate::engine::wake_all_windows();
                }
            }),
    );
}

/// The popover as a Rune panel beside its anchor, for platforms without a native one.
#[cfg(not(elaris_ui = "macos"))]
pub(crate) fn view(
    state: &AppState,
    theme: &Theme,
    layer: &mut Vec<El>,
    window: [f32; 2],
    reduced: bool,
) {
    use crate::ui::components::menu::{dismissal, origin, reveal, surface};
    let Some(open) = state.customize else { return };
    let ([ax, ay, aw, ah], side) = anchor(state, window);
    let (w, h) = size(open.page);
    let gap = theme::CUSTOMIZE_ANCHOR_GAP;
    let (x, y) = match side {
        Side::Right => (ax + aw + gap, ay + ah / 2.0 - h / 2.0),
        Side::Left => (ax - gap - w, ay + ah / 2.0 - h / 2.0),
        Side::Bottom => (ax + aw / 2.0 - w / 2.0, ay + ah + gap),
        Side::Top => (ax + aw / 2.0 - w / 2.0, ay - gap - h),
    };
    let inset = theme::VIEWPORT_INSET;
    let x = x.clamp(inset, (window[0] - w - inset).max(inset));
    let y = y.clamp(inset, (window[1] - h - inset).max(inset));
    let close = |state: &mut AppState| state.customize = None;
    let (scrim, escape) = dismissal("customize", close);
    let content = panel(
        &state.settings,
        ColorInput {
            text: &state.customize_color_input,
            edit: |state: &mut AppState| &mut state.customize_color_input,
            changed: |state: &mut AppState, tx| {
                if let Some(color) = parse_color_code_live(&state.customize_color_input.text) {
                    tx.animated();
                    state.apply_customize(Change::Color(Some(color)));
                }
            },
        },
        open.page,
        theme,
        theme::CUSTOMIZE_PADDING - theme::MENU_INSET,
        reduced,
        |state: &mut AppState, change, _| state.apply_customize(change),
    );
    let panel = surface(
        "customize",
        "dialog",
        theme::CUSTOMIZE_WIDTH,
        reveal(reduced, origin(side, elaris_ui::Align::Center)),
        theme.overlay_panel,
        theme,
        content,
    )
    .label("Customize")
    .absolute(x, y);
    layer.push(scrim);
    layer.push(escape(panel));
}

/// The popover's content: the background tiles and the section for the chosen one. Edits go to
/// `apply`, so the same panel drives the app's state or a native popover's copy of it.
pub(crate) fn panel<S: 'static>(
    settings: &Settings,
    color_input: ColorInput<'_, S>,
    page: Page,
    theme: &Theme,
    padding: f32,
    reduced: bool,
    apply: fn(&mut S, Change, &mut Tx),
) -> El {
    let shown = shown(page);
    let swap = if reduced {
        Transition::none()
    } else {
        Transition::opacity().springs(theme::CUSTOMIZE_SWAP)
    };
    let mut content = col()
        .key("customize")
        .w(theme::CUSTOMIZE_WIDTH - (theme::CUSTOMIZE_PADDING - padding) * 2.0)
        .padding(padding)
        .gap(theme::CUSTOMIZE_GAP)
        .items_start()
        .child(header(settings, shown, theme, apply));
    if GLASS {
        content = content.child(
            row()
                .key("customize-tiles")
                .role("radiogroup")
                .label("Background")
                .w(inner_width())
                .gap(theme::CUSTOMIZE_TILE_GAP)
                .child(tile(
                    "Glass",
                    &icons::DROP,
                    Page::Glass,
                    shown,
                    theme,
                    apply,
                ))
                .child(tile(
                    "Color",
                    &icons::PALETTE,
                    Page::Color,
                    shown,
                    theme,
                    apply,
                )),
        );
    }
    let body = match shown {
        Page::Glass => glass(settings, theme, apply),
        Page::Color => color(
            settings,
            color_input.text,
            theme,
            apply,
            color_input.edit,
            color_input.changed,
        ),
    };
    content.child(body.transition(swap))
}

/// The title, and on the colour page a way back to the default theme once a colour is set.
fn header<S: 'static>(
    settings: &Settings,
    page: Page,
    theme: &Theme,
    apply: fn(&mut S, Change, &mut Tx),
) -> El {
    let reset = (page == Page::Color && settings.background_color.is_some()).then(|| {
        text("Reset")
            .key("customize-reset")
            .font(type_::LABEL)
            .color(theme.text_muted)
            .role("button")
            .label("Reset to the default theme")
            .focusable(true)
            .press_scale(theme::PRESS_SCALE)
            .on_press_tx(move |state: &mut S, tx| {
                tx.animated();
                apply(state, Change::Color(None), tx);
            })
    });
    row()
        .key("customize-header")
        .w(inner_width())
        .h(theme::CUSTOMIZE_LABEL_HEIGHT)
        .center_y()
        .child(
            text("Background")
                .key("customize-title")
                .font(type_::LABEL)
                .color(theme.text_muted)
                .role("heading"),
        )
        .child(el().grow(1.0))
        .children(reset)
}

fn tile<S: 'static>(
    label: &'static str,
    glyph: &'static elaris_ui::Icon,
    page: Page,
    shown: Page,
    theme: &Theme,
    apply: fn(&mut S, Change, &mut Tx),
) -> El {
    let selected = page == shown;
    let ink = if selected {
        theme.text
    } else {
        theme.text_muted
    };
    col()
        .key(match page {
            Page::Glass => "customize-tile-glass",
            Page::Color => "customize-tile-color",
        })
        .role("radio")
        .label(label)
        .checked(selected)
        .w((inner_width() - theme::CUSTOMIZE_TILE_GAP) / 2.0)
        .h(theme::CUSTOMIZE_TILE_HEIGHT)
        .center()
        .gap(theme::CUSTOMIZE_LABEL_GAP)
        .radius(theme::CUSTOMIZE_TILE_RADIUS)
        .continuous_corners()
        .fill(if selected {
            theme.overlay_control_hover
        } else {
            theme.overlay_control
        })
        .press(theme.press)
        .press_scale(theme::PRESS_SCALE)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .on_press_tx(move |state: &mut S, tx| {
            tx.animated();
            apply(state, Change::Page(page), tx);
        })
        .child(icon(glyph, theme::CUSTOMIZE_TILE_ICON).color(ink))
        .child(
            text(label)
                .font(if selected { type_::TITLE } else { type_::BODY })
                .color(ink),
        )
}

fn glass<S: 'static>(settings: &Settings, theme: &Theme, apply: fn(&mut S, Change, &mut Tx)) -> El {
    let tint = settings.tint_opacity;
    let label = if cfg!(elaris_ui = "linux") {
        "Glass tint"
    } else {
        "Blur"
    };
    let track = el().fill(theme.overlay_control).linear_gradient(
        FRAC_PI_2,
        [(0.0, theme.overlay_control), (1.0, theme.text_muted)],
    );
    labelled(
        "customize-glass",
        slider(
            "customize-blur",
            label,
            percent(tint),
            track,
            theme.overlay_panel,
            move |state: &mut S, fraction, tx| apply(state, Change::Blur(to_percent(fraction)), tx),
        ),
        label,
        tint,
        theme,
    )
}

/// The colour controls: the picker square above the hue and opacity sliders.
fn color<S: 'static>(
    settings: &Settings,
    input: &TextEdit,
    theme: &Theme,
    apply: fn(&mut S, Change, &mut Tx),
    edit_input: fn(&mut S) -> &mut TextEdit,
    input_changed: fn(&mut S, &mut Tx),
) -> El {
    col()
        .key("customize-color")
        .w(inner_width())
        .gap(theme::CUSTOMIZE_GAP)
        .child(color_square(settings, inner_width(), apply))
        .child(color_sliders(settings, theme, apply))
        .child(color_code_input(
            input,
            theme,
            "customize-color-input",
            edit_input,
            input_changed,
        ))
}

pub(crate) fn color_code_input<S: 'static>(
    input: &TextEdit,
    theme: &Theme,
    key: &'static str,
    edit: fn(&mut S) -> &mut TextEdit,
    changed: fn(&mut S, &mut Tx),
) -> El {
    row()
        .key("customize-color-code")
        .w_full()
        .h(theme::FIELD_HEIGHT)
        .center_y()
        .px(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .fill(theme.address_field)
        .border(1.0, theme.control_border)
        .focus_within_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .child(
            text_input(input, type_::BODY)
                .key(key)
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(theme.text)
                .caret(theme.text, theme.selection)
                .no_focus_ring()
                .placeholder("#rrggbb or 255, 128, 0", theme.text_muted)
                .label("Background color as hex or RGB")
                .on_edit(edit)
                .on_input_change(changed),
        )
}

/// Accepts `#rrggbb`, `r, g, b`, or `rgb(r, g, b)`.
pub(crate) fn parse_color_code(input: &str) -> Option<BackgroundColor> {
    let input = input.trim();
    if input.starts_with('#') {
        return BackgroundColor::from_hex(input);
    }
    let channels = input
        .strip_prefix("rgb(")
        .and_then(|value| value.strip_suffix(')'))
        .unwrap_or(input);
    let [red, green, blue]: [u8; 3] = channels
        .split(',')
        .map(|channel| channel.trim().parse::<u8>().ok())
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()?;
    BackgroundColor::from_hex(&format!("#{red:02x}{green:02x}{blue:02x}"))
}

/// Parses complete color codes and partial hex values while the user types. Incomplete six-digit
/// hex values are completed with zeroes so each newly entered digit updates the preview.
pub(crate) fn parse_color_code_live(input: &str) -> Option<BackgroundColor> {
    if let Some(color) = parse_color_code(input) {
        return Some(color);
    }

    let digits = input.trim().strip_prefix('#')?;
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }

    BackgroundColor::from_hex(&format!("#{digits:0<6}"))
}

/// The picked colour with its hue, and the colour it shows at full strength.
fn picked(settings: &Settings) -> (BackgroundColor, f32, f32, f32, Color, Color) {
    let picked = settings.background_color.unwrap_or_default();
    let (hue, saturation, value) = picked.hsv();
    let shown = theme::background_color(picked);
    let pure = theme::background_color(BackgroundColor::from_hsv(hue, 1.0, 1.0));
    (picked, hue, saturation, value, pure, shown)
}

/// Every saturation and brightness of the colour's hue, `height` tall. The settings page lays
/// it out beside [`color_sliders`].
pub(crate) fn color_square<S: 'static>(
    settings: &Settings,
    height: f32,
    apply: fn(&mut S, Change, &mut Tx),
) -> El {
    let (picked, _, _, _, pure, shown) = picked(settings);
    square(picked, pure, shown, height, apply)
}

/// The hue and opacity sliders.
pub(crate) fn color_sliders<S: 'static>(
    settings: &Settings,
    theme: &Theme,
    apply: fn(&mut S, Change, &mut Tx),
) -> El {
    let (_, hue, saturation, value, pure, shown) = picked(settings);
    let hues: Vec<(f32, Color)> = (0..=6)
        .map(|i| {
            let hue = i as f32 * 60.0;
            (
                i as f32 / 6.0,
                theme::background_color(BackgroundColor::from_hsv(hue, 1.0, 1.0)),
            )
        })
        .collect();
    let opacity = settings.background_opacity;
    col()
        .key("customize-sliders")
        .w_full()
        .gap(theme::CUSTOMIZE_GAP)
        .child(slider(
            "customize-hue",
            "Hue",
            hue / 360.0,
            el().linear_gradient(FRAC_PI_2, hues),
            pure,
            move |state: &mut S, fraction, tx| {
                let color = BackgroundColor::from_hsv(fraction * 359.9, saturation, value);
                apply(state, Change::Color(Some(color)), tx);
            },
        ))
        .child(labelled(
            "customize-opacity",
            slider(
                "customize-opacity-slider",
                "Opacity",
                percent(opacity),
                el().fill(theme.overlay_control)
                    .linear_gradient(FRAC_PI_2, [(0.0, shown.alpha(0.0)), (1.0, shown)]),
                shown,
                move |state: &mut S, fraction, tx| {
                    apply(state, Change::Opacity(to_percent(fraction)), tx);
                },
            ),
            "Opacity",
            opacity,
            theme,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use elaris_ui::{
        Cx, Env, Runtime,
        render::cpu_boot::{CpuPainter, Scene, Target},
    };

    #[derive(Clone, Copy)]
    enum Sample {
        Picker { dark: bool },
        Reference { dark: bool },
    }

    impl Sample {
        fn dark(self) -> bool {
            match self {
                Sample::Picker { dark } | Sample::Reference { dark } => dark,
            }
        }
    }

    fn sample_view(sample: &Sample, _: &mut Cx<Sample>) -> El {
        let dark = sample.dark();
        let background = if dark {
            Color {
                r: 24.0 / 255.0,
                g: 24.0 / 255.0,
                b: 24.0 / 255.0,
                a: 1.0,
            }
        } else {
            Color {
                r: 240.0 / 255.0,
                g: 240.0 / 255.0,
                b: 240.0 / 255.0,
                a: 1.0,
            }
        };
        let pure = theme::background_color(BackgroundColor::from_hsv(215.0, 1.0, 1.0));
        let square = match sample {
            Sample::Picker { .. } => {
                let picked = BackgroundColor::from_hsv(215.0, 0.5, 0.5);
                controls::square(
                    picked,
                    pure,
                    theme::background_color(picked),
                    80.0,
                    |_: &mut Sample, _: Change, _: &mut Tx| {},
                )
                .size(80.0, 80.0)
                .absolute(20.0, 20.0)
            }
            Sample::Reference { .. } => {
                let layer = |key| {
                    el().key(key)
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .a11y_hidden()
                };
                // Keep the overlays in one raster, then apply the rounded mask to that composite.
                let gradient = layer("reference-gradient")
                    .fill(pure)
                    .child(layer("reference-whites").linear_gradient(
                        FRAC_PI_2,
                        [(0.0, Color::WHITE), (1.0, Color::WHITE.alpha(0.0))],
                    ))
                    .child(
                        layer("reference-blacks").gradient(Color::BLACK.alpha(0.0), Color::BLACK),
                    )
                    .cache();
                el().key("customize-square")
                    .size(80.0, 80.0)
                    .absolute(20.0, 20.0)
                    .clip_rounded(theme::CUSTOMIZE_SQUARE_RADIUS)
                    .continuous_corners()
                    .child(gradient)
            }
        };
        el().size(120.0, 120.0).fill(background).child(square)
    }

    fn render_square(sample: Sample, scale: f32) -> (Vec<u8>, u32) {
        let mut runtime = Runtime::new(
            sample,
            sample_view,
            (120.0, 120.0),
            Env::new(sample.dark(), scale),
        );
        runtime.frame(0.0);
        let side = (120.0 * scale).round() as u32;
        let mut pixels = vec![0; (side * side * 4) as usize];
        let scene = Scene::new(
            &runtime.instances,
            &runtime.text.atlas,
            &runtime.images,
            (side, side),
            runtime.clear_color(),
        );
        CpuPainter::new(1)
            .paint(&scene, &mut Target::new(&mut pixels, side, side))
            .expect("CPU renderer paints the colour square");
        (pixels, side)
    }

    fn rgb_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
        let offset = ((y * width + x) * 4) as usize;
        [pixels[offset + 2], pixels[offset + 1], pixels[offset]]
    }

    #[test]
    fn colour_square_corners_match_one_rounded_gradient_mask() {
        for dark in [false, true] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let (actual, width) = render_square(Sample::Picker { dark }, scale);
                let (reference, _) = render_square(Sample::Reference { dark }, scale);
                let origin = (20.0 * scale).round() as u32;
                let size = (80.0 * scale).round() as u32;
                let edge = (theme::CUSTOMIZE_SQUARE_RADIUS * scale).ceil() as u32 + 2;

                for y_distance in 0..=edge {
                    for x_distance in 0..=edge {
                        for (x, y) in [
                            (origin + x_distance, origin + y_distance),
                            (origin + size - 1 - x_distance, origin + y_distance),
                            (origin + x_distance, origin + size - 1 - y_distance),
                            (
                                origin + size - 1 - x_distance,
                                origin + size - 1 - y_distance,
                            ),
                        ] {
                            let got = rgb_at(&actual, width, x, y);
                            let want = rgb_at(&reference, width, x, y);
                            for channel in 0..3 {
                                assert!(
                                    got[channel].abs_diff(want[channel]) <= 1,
                                    "appearance dark={dark}, scale={scale}, pixel=({x},{y}), channel={channel}: got {got:?}, expected {want:?}"
                                );
                            }
                        }
                    }
                }

                let black_edge_y = origin + size - 1;
                let black_edge_x = origin + edge;
                for x in [black_edge_x, origin + size - 1 - edge] {
                    let pixel = rgb_at(&actual, width, x, black_edge_y);
                    assert!(
                        pixel.iter().all(|channel| *channel <= 24),
                        "near-black gradient corner leaked a pale pixel: dark={dark}, scale={scale}, pixel=({x},{black_edge_y})={pixel:?}"
                    );
                }
            }
        }
    }

    #[cfg(elaris_ui = "linux")]
    #[test]
    fn linux_customize_exposes_glass_tint_and_colour() {
        let mut state = AppState::new(None);
        state.open_customize();
        let mut runtime = Runtime::new(state, crate::ui::view, (1000.0, 720.0), Env::default());
        runtime.set_system_reduced_motion(true);
        runtime.frame(0.016);
        runtime.frame(0.016);

        let element = |runtime: &Runtime<AppState>, key: &str| {
            runtime
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        assert_eq!(
            element(&runtime, "customize-blur").label.as_deref(),
            Some("Glass tint")
        );
        let press = |runtime: &mut Runtime<AppState>, key: &str| {
            let [x, y, w, h] = element(runtime, key).rect;
            let (x, y) = (x + w / 2.0, y + h / 2.0);
            runtime.pointer_move(x, y);
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
            runtime.frame(0.016);
            runtime.frame(0.016);
        };
        let before = runtime.state.settings.tint_opacity;
        press(&mut runtime, "customize-blur");
        assert!(runtime.state.settings.tint_opacity > before);
        press(&mut runtime, "customize-tile-color");
        assert_eq!(runtime.state.customize.unwrap().page, Page::Color);
        element(&runtime, "customize-color-input");
    }

    #[test]
    fn glass_and_colour_edits_apply_together() {
        let mut settings = Settings::default();
        Change::Blur(30).apply(&mut settings);
        Change::Page(Page::Color).apply(&mut settings);
        assert_eq!(settings.tint_opacity, 30);
        assert_eq!(settings.background_color, None);
        Change::Opacity(40).apply(&mut settings);
        assert_eq!(settings.background_color, Some(BackgroundColor::default()));
        assert_eq!(settings.background_opacity, 40);
        assert_eq!(settings.tint_opacity, 30);
        Change::Color(None).apply(&mut settings);
        assert_eq!(settings.background_color, None);
    }

    #[test]
    fn the_colour_page_is_taller_than_the_glass_one() {
        assert_eq!(size(Page::Glass).0, theme::CUSTOMIZE_WIDTH);
        assert!(size(Page::Color).1 > size(Page::Glass).1 || !GLASS);
    }

    #[test]
    fn parses_hex_and_rgb_color_codes() {
        let expected = BackgroundColor::from_hex("#ff8000").unwrap();
        assert_eq!(parse_color_code("#FF8000"), Some(expected));
        assert_eq!(parse_color_code("255, 128, 0"), Some(expected));
        assert_eq!(parse_color_code("rgb(255, 128, 0)"), Some(expected));
        assert_eq!(parse_color_code("256, 0, 0"), None);
        assert_eq!(parse_color_code("#fff"), None);
    }

    #[test]
    fn parses_partial_hex_codes_while_typing() {
        assert_eq!(
            parse_color_code_live("#f"),
            BackgroundColor::from_hex("#f00000")
        );
        assert_eq!(
            parse_color_code_live("#ff8"),
            BackgroundColor::from_hex("#ff8000")
        );
        assert_eq!(
            parse_color_code_live("#abcd"),
            BackgroundColor::from_hex("#abcd00")
        );
        assert_eq!(
            parse_color_code_live("#fff"),
            BackgroundColor::from_hex("#fff000")
        );
        assert_eq!(parse_color_code_live("#"), None);
        assert_eq!(parse_color_code_live("#gg"), None);
    }

    #[cfg(not(elaris_ui = "macos"))]
    #[test]
    fn customize_opens_beside_the_floating_sidebar_and_keeps_it_up() {
        use elaris_core::settings::SidebarSide;
        for side in [SidebarSide::Left, SidebarSide::Right] {
            let mut runtime = Runtime::new(
                AppState::new(Some("https://one.example/")),
                crate::ui::view,
                (1280.0, 800.0),
                Env::new(false, 1.0),
            );
            runtime.update(|state, _| {
                state.set_sidebar_side(side);
                state.sidebar.collapsed = true;
            });
            runtime.frame(0.0);
            let edge = if side == SidebarSide::Left {
                2.0
            } else {
                1278.0
            };
            runtime.pointer_move(edge, 320.0);
            runtime.frame(1.0);
            runtime.frame(1.0);
            let tab = runtime.state.browser.active_tab().unwrap().id();
            let [tx, ty, tw, th] = runtime.presented(&format!("tab-{}", tab.raw())).unwrap().0;
            let [_, py, _, ph] = runtime.presented("sidebar-peek").unwrap().0;
            // Right-click empty sidebar space below the tab to open the sidebar menu.
            let (x, y) = (tx + tw / 2.0, ((ty + th) + (py + ph)) / 2.0);
            runtime.secondary_down(x, y);
            runtime.secondary_up(x, y);
            runtime.frame(0.016);
            runtime.frame(0.3);
            let [x, y, w, h] = runtime
                .elements()
                .into_iter()
                .find(|element| {
                    element.role == "menuitem" && element.label.as_deref() == Some("Customize…")
                })
                .expect("Customize in the sidebar menu")
                .rect;
            let (x, y) = (x + w / 2.0, y + h / 2.0);
            runtime.pointer_move(x, y);
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
            runtime.frame(0.016);
            runtime.frame(0.3);

            // Off the sidebar onto the page, past the hide delay.
            runtime.pointer_move(640.0, 700.0);
            for _ in 0..2 {
                runtime.frame(1.0);
                runtime
                    .update_if(|state, tx| crate::ui::settle_sidebar_peek(state, tx.clock(), tx));
                runtime.frame(0.0);
                runtime.frame(1.0);
            }
            let panel = runtime
                .presented("sidebar-peek")
                .expect("floating sidebar")
                .0;
            let picker = runtime.presented("customize-menu").expect("Customize").0;
            let gap = theme::CUSTOMIZE_ANCHOR_GAP;
            if side == SidebarSide::Left {
                assert_eq!(picker[0], panel[0] + panel[2] + 1.0 + gap, "{side:?}");
            } else {
                assert_eq!(picker[0] + picker[2], panel[0] - 1.0 - gap, "{side:?}");
            }
            assert_eq!(
                picker[1] + picker[3] / 2.0,
                panel[1] + panel[3] / 2.0,
                "{side:?}"
            );
        }
    }
}
