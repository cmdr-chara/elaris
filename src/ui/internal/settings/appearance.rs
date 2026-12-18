// SPDX-License-Identifier: GPL-3.0-only

//! Appearance: the page style, colour, the window's material, font and motion. Where the tabs and
//! the address bar sit is in Tabs & sidebar.

mod background;
#[cfg(test)]
mod tests;
mod themes;

use elaris_ui::tok::type_;
use elaris_ui::{Drag, El, Key, Phase, col, el, row, text, text_input};

use crate::app::AppState;
use crate::platform::haptics::{self, Haptic};
use crate::ui::components::menu::Dropdown;
use crate::ui::components::widgets::switch_kit;
use crate::ui::internal::PageContext;
use crate::ui::theme::{self, Theme};
use elaris_core::settings::PageStyle;

use super::entry::Entry;
use super::row::{preference, setting, toggle};
use super::section;
use super::visual;

const SLIDER_HEIGHT: f32 = 22.0;
const SLIDER_TRACK: f32 = 4.0;
const SLIDER_KNOB: f32 = 16.0;
const SLIDER_TRAVEL: f32 = theme::PAGE_CONTROL_WIDTH - SLIDER_KNOB;

const PAGE_STYLE: Entry = Entry::new(
    "page-style",
    "Page style",
    "Show the page as a card with rounded corners, or edge to edge.",
)
.keywords(&["card", "rounded", "corners", "frame"]);
const FORCE_DARK: Entry = Entry::new(
    "force-dark",
    "Force dark mode",
    "Darken web pages that don\u{2019}t provide a dark theme of their own.",
)
.keywords(&["night", "dark", "theme", "invert"]);
const THEME: Entry = Entry::new(
    "theme",
    "Theme",
    "Pick a look, or choose Custom to mix your own. Spaces can have their own.",
)
.keywords(&[
    "preset", "colour", "color", "gradient", "dark", "light", "midnight", "nord", "aurora", "arc",
]);
const THEME_FILE: Entry = Entry::new(
    "theme-file",
    "Theme file",
    "Write your own themes in theme.toml, then reload.",
)
.keywords(&["toml", "custom", "edit", "reload", "preset"]);
const ACCENT: Entry = Entry::new(
    "accent-colour",
    "Accent colour",
    "Used for selection, focus rings and controls.",
)
.keywords(&["color", "highlight", "blue", "theme"])
.when(custom_theme);
const WINDOW_COLOUR: Entry = Entry::new("window-colour", "Window colour", "Mix your own colour.")
    .keywords(&[
        "background",
        "color",
        "tint",
        "hex",
        "rgb",
        "palette",
        "preset",
        "opacity",
        "customize",
    ])
    .when(custom_theme);
const GLASS: Entry = Entry::new(
    "glass",
    "Glass",
    if cfg!(elaris_ui = "linux") {
        "Blur the desktop behind Elaris when your compositor supports it."
    } else {
        "Blur the background behind the tabs and window frame."
    },
)
.keywords(&["blur", "translucent", "transparent", "vibrancy"]);
#[cfg(not(elaris_ui = "linux"))]
const GLASS_STYLE: Entry = Entry::new(
    "glass-style",
    "Glass style",
    "Frosted, or the Mac\u{2019}s Liquid Glass.",
)
.keywords(&["frosted", "liquid"])
.when(glass_on);
const TRANSPARENCY: Entry = Entry::new(
    "glass-transparency",
    "Transparency",
    "Higher values let more of the desktop show through.",
)
.keywords(&["opacity", "tint", "glass"])
.when(glass_on);
const GRAIN: Entry = Entry::new("grain", "Grain", "Add a fine texture to the window.")
    .keywords(&["noise", "texture"]);
const GRAIN_INTENSITY: Entry = Entry::new(
    "grain-intensity",
    "Grain intensity",
    "Adjust the strength of the texture.",
)
.keywords(&["noise", "strength"])
.when(grain_on);
const FONT: Entry = Entry::new(
    "font",
    "Interface font",
    "Used for tabs, menus, and settings.",
)
.keywords(&["typeface", "text", "family"]);
const REDUCE_MOTION: Entry = Entry::new(
    "reduce-motion",
    "Reduce motion",
    "Minimise animations and transitions throughout Elaris.",
)
.keywords(&["animation", "transitions", "accessibility"]);

/// Whether the look is the user's own, which the colour pickers edit. Any other theme decides
/// its own colours.
fn custom_theme(state: &AppState) -> bool {
    state.settings.themes.effective(None).is_blank()
}

fn glass_on(state: &AppState) -> bool {
    state.settings.glass_enabled
}

fn grain_on(state: &AppState) -> bool {
    state.settings.grain_enabled
}

pub(super) const ENTRIES: &[&Entry] = &[
    &THEME,
    &THEME_FILE,
    &WINDOW_COLOUR,
    &ACCENT,
    &GLASS,
    #[cfg(not(elaris_ui = "linux"))]
    &GLASS_STYLE,
    &TRANSPARENCY,
    &GRAIN,
    &GRAIN_INTENSITY,
    &PAGE_STYLE,
    &FORCE_DARK,
    &FONT,
    &REDUCE_MOTION,
];

pub(super) fn sections(cx: &mut PageContext) -> Vec<El> {
    vec![themes::section(cx), material(cx), page(cx), interface(cx)]
}

/// How the page sits in the window, drawn as miniature windows.
fn page(cx: &mut PageContext) -> El {
    let state = cx.state;
    let theme = cx.theme;
    let styles = PageStyle::ALL.iter().enumerate().map(|(index, &style)| {
        visual::option(
            theme,
            format!("page-style-{}", style.config_key()),
            style.label(),
            state.settings.page_style == style,
            (index, PageStyle::ALL.len()),
            visual::page_style_sketch(theme, style),
        )
        .on_press_tx(move |state: &mut AppState, tx| {
            state.set_page_style(style);
            tx.animated();
        })
    });
    let styles = visual::group("page-style-options", "Page style", styles);
    section(
        "Web pages",
        theme,
        [
            visual::setting(cx, &PAGE_STYLE, None, styles),
            preference(
                cx,
                &FORCE_DARK,
                |s| s.settings.force_dark,
                AppState::set_force_dark,
            ),
        ],
    )
}

/// Glass and its style and transparency. Elaris draws glass on macOS and on Linux compositors that
/// blur behind windows.
fn glass_rows(cx: &PageContext, kit: &elaris_ui_kit::Kit) -> Vec<El> {
    let state = cx.state;
    let glass = elaris_ui_kit::Switch::new(state.settings.glass_enabled)
        .standard()
        .label("Glass")
        .hide_label()
        .on_toggle_tx(|state: &mut AppState, tx| {
            state.set_glass_enabled(!state.settings.glass_enabled);
            tx.animated();
        })
        .build(kit);
    let mut rows = vec![toggle(cx, &GLASS, glass)];
    // The other glass settings only show through glass, so their rows leave while it is off.
    if glass_on(state) {
        // Compositor blur has one look, so the style choice is the Mac's alone.
        #[cfg(not(elaris_ui = "linux"))]
        rows.push(setting(cx, &GLASS_STYLE, glass_style(cx)));
        rows.push(setting(
            cx,
            &TRANSPARENCY,
            percent_slider(
                state,
                cx.theme,
                "transparency-slider",
                "Transparency",
                |state| 100u8.saturating_sub(state.settings.tint_opacity),
                |state, value| state.set_tint_opacity(100u8.saturating_sub(value)),
            ),
        ));
    }
    rows
}

/// Frosted or Liquid Glass.
#[cfg(not(elaris_ui = "linux"))]
fn glass_style(cx: &PageContext) -> El {
    use elaris_core::appearance::GlassStyle;

    elaris_ui_kit::SegmentedControl::new(
        &GlassStyle::ALL.map(GlassStyle::label),
        GlassStyle::ALL
            .iter()
            .position(|style| *style == cx.state.settings.glass_style),
    )
    .width(Some(theme::PAGE_CONTROL_WIDTH))
    .label("Glass style")
    .on_pick(|state: &mut AppState, index, _| state.set_glass_style(GlassStyle::ALL[index]))
    .build(&cx.kit)
}

/// What the window is made of: glass and grain, each with its strength while on.
fn material(cx: &mut PageContext) -> El {
    let state = cx.state;
    let kit = switch_kit(&cx.kit);
    let mut rows = glass_rows(cx, &kit);
    let grain = elaris_ui_kit::Switch::new(state.settings.grain_enabled)
        .standard()
        .label("Grain")
        .hide_label()
        .on_toggle_tx(|state: &mut AppState, tx| {
            state.set_grain_enabled(!state.settings.grain_enabled);
            tx.animated();
        })
        .build(&kit);
    rows.push(toggle(cx, &GRAIN, grain));
    if grain_on(state) {
        rows.push(setting(
            cx,
            &GRAIN_INTENSITY,
            percent_slider(
                state,
                cx.theme,
                "grain-slider",
                "Intensity",
                |state| state.settings.grain,
                |state, value| state.set_grain(value),
            ),
        ));
    }
    section("Material", cx.theme, rows)
}

const FONT_SEARCH: &str = "settings-font-search";

fn interface(cx: &mut PageContext) -> El {
    let state = cx.state;
    let input = text_input(&state.font_search, type_::BODY)
        .key(FONT_SEARCH)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(cx.theme.text)
        .caret(cx.theme.text, cx.theme.selection)
        .no_focus_ring()
        .placeholder("Search fonts", cx.theme.text_muted)
        .label("Search fonts")
        .on_edit(|state: &mut AppState| &mut state.font_search)
        .on_input_key(|state: &mut AppState, event, _| {
            if event.key == Key::Escape {
                state.open_dropdown = None;
                true
            } else {
                false
            }
        });
    let search = row()
        .h(theme::FIELD_HEIGHT)
        .min_h(theme::FIELD_HEIGHT)
        .center_y()
        .px(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .continuous_corners()
        .fill(cx.theme.overlay_control)
        .child(input);
    let families = if state.open_dropdown == Some(AppState::FONT_PICKER) {
        state.font_choices()
    } else {
        vec![state.settings.font.clone()]
    };
    let font = Dropdown::new(AppState::FONT_PICKER, "Interface font")
        .options(families.into_iter().map(|family| (family.clone(), family)))
        .current(state.settings.font.clone())
        .search(search)
        .on_open(|state, tx| {
            state.prepare_font_picker();
            tx.focus_when_shown(FONT_SEARCH, false);
        })
        .on_choose(|state, family: String| state.set_font(&family))
        .build(state, cx.theme, cx.overlays);
    section(
        "Interface",
        cx.theme,
        [
            setting(cx, &FONT, font),
            preference(
                cx,
                &REDUCE_MOTION,
                |s| s.settings.reduce_motion,
                AppState::set_reduce_motion,
            ),
        ],
    )
}

/// Writes a slider value, snapping once as it reaches either end.
fn set_with_haptic(
    state: &mut AppState,
    value: u8,
    get: fn(&AppState) -> u8,
    set: fn(&mut AppState, u8),
) {
    let before = get(state);
    set(state, value);
    if before != value && matches!(value, 0 | 100) {
        haptics::play(Haptic::Snap);
    }
}

/// A 0 through 100 slider for the value `get` reads from the state and `set` writes back.
fn percent_slider(
    state: &AppState,
    theme: &Theme,
    key: &'static str,
    label: &'static str,
    get: fn(&AppState) -> u8,
    set: fn(&mut AppState, u8),
) -> El {
    let value = get(state).min(100);
    let position = SLIDER_KNOB / 2.0 + f32::from(value) / 100.0 * SLIDER_TRAVEL;
    let slider = el()
        .key(key)
        .role("slider")
        .focusable(true)
        .label(label)
        .range_value(f64::from(value), 0.0, 100.0)
        .range_step(1.0)
        .a11y_value(format!("{value}%"))
        .size(theme::PAGE_CONTROL_WIDTH, SLIDER_HEIGHT)
        .radius(SLIDER_HEIGHT / 2.0)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .on_step_limit(move |state: &mut AppState, end, _| {
            set_with_haptic(state, if end { 100 } else { 0 }, get, set);
        })
        .on_step(move |state: &mut AppState, steps, _| {
            let next = (i16::from(get(state)) + steps as i16).clamp(0, 100) as u8;
            set_with_haptic(state, next, get, set);
        })
        .on_drag(
            move |state: &mut AppState, drag: &mut Drag, _| match drag.phase {
                Phase::Down => {
                    drag.data = f32::from(get(state));
                    set(state, slider_value_at(drag.x));
                }
                Phase::Move => set_with_haptic(state, slider_value_at(drag.x), get, set),
                Phase::Up if drag.cancelled() => set(state, drag.data.clamp(0.0, 100.0) as u8),
                Phase::Up => {}
            },
        )
        .child(
            el().key("track")
                .absolute(0.0, (SLIDER_HEIGHT - SLIDER_TRACK) / 2.0)
                .size(theme::PAGE_CONTROL_WIDTH, SLIDER_TRACK)
                .radius(SLIDER_TRACK / 2.0)
                .fill(theme.control_border),
        )
        .child(
            el().key("fill")
                .absolute(0.0, (SLIDER_HEIGHT - SLIDER_TRACK) / 2.0)
                .size(position, SLIDER_TRACK)
                .radius(SLIDER_TRACK / 2.0)
                .fill(theme.focus),
        )
        .child(
            el().key("knob")
                .absolute(
                    position - SLIDER_KNOB / 2.0,
                    (SLIDER_HEIGHT - SLIDER_KNOB) / 2.0,
                )
                .size(SLIDER_KNOB, SLIDER_KNOB)
                .radius(SLIDER_KNOB / 2.0)
                .fill(theme.icon),
        );
    col().gap(theme::PAGE_ROW_COPY_GAP).child(slider).child(
        row().w_full().justify_end().child(
            text(format!("{value}%"))
                .font(type_::LABEL)
                .color(theme.text_muted)
                .a11y_hidden(),
        ),
    )
}

/// The 0 through 100 value under a pointer `x` points from the slider's left edge.
fn slider_value_at(x: f32) -> u8 {
    (((x - SLIDER_KNOB / 2.0) / SLIDER_TRAVEL).clamp(0.0, 1.0) * 100.0).round() as u8
}
