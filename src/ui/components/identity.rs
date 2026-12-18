// SPDX-License-Identifier: GPL-3.0-only

//! The colour and icon choosers profiles and spaces share: one row of accent swatches and one of
//! glyphs, each a radio group that applies a choice as a token the caller stores.

use elaris_core::appearance::AccentColor;
use elaris_ui::tok::space;
use elaris_ui::{El, Icon, el, icon, row};

use crate::app::AppState;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

/// The icons profiles and spaces may use, with the token the registry stores and the name shown to people.
const ICONS: [(&str, &str, &Icon); 8] = [
    ("person", "Person", &icons::PERSON),
    ("star", "Star", &icons::STAR),
    ("folder", "Folder", &icons::FOLDER),
    ("lock", "Lock", &icons::LOCK),
    ("location", "Place", &icons::LOCATION),
    ("palette", "Palette", &icons::PALETTE),
    ("camera", "Camera", &icons::CAMERA),
    ("activity", "Activity", &icons::ACTIVITY),
];

/// How much of its colour a badge's disc keeps, so the glyph reads on it in both appearances.
pub(in crate::ui) const DISC_ALPHA: f32 = 0.22;

/// A saved colour and icon token resolved: an unknown or unset colour is the palette's
/// `ordinal`th, and an unknown or unset icon is `None`, for the caller's own default.
pub(in crate::ui) struct Resolved {
    pub(in crate::ui) accent: AccentColor,
    pub(in crate::ui) icon: Option<&'static Icon>,
}

pub(in crate::ui) fn resolve(color: Option<&str>, icon: Option<&str>, ordinal: usize) -> Resolved {
    Resolved {
        accent: color
            .and_then(AccentColor::from_config_key)
            .unwrap_or(AccentColor::ALL[ordinal % AccentColor::ALL.len()]),
        icon: icon.and_then(icon_for),
    }
}

fn icon_for(token: &str) -> Option<&'static Icon> {
    ICONS
        .iter()
        .find(|(known, _, _)| *known == token)
        .map(|(_, _, glyph)| *glyph)
}

/// Stores a chosen token on the state.
pub(in crate::ui) type Pick = fn(&mut AppState, &'static str);

/// What the pickers choose for: keyed `prefix`, named `label`, with its current choices marked.
/// `icon` is `None` when it has no glyph of its own yet.
pub(in crate::ui) struct Subject<'a> {
    pub(in crate::ui) prefix: &'a str,
    pub(in crate::ui) label: &'a str,
    pub(in crate::ui) accent: AccentColor,
    pub(in crate::ui) icon: Option<&'static Icon>,
    /// The room the rows have, when it is less than they would take: the choices shrink to fit.
    pub(in crate::ui) room: Option<f32>,
}

/// Both rows of choices for `subject`.
pub(in crate::ui) fn pickers(
    subject: Subject,
    theme: &Theme,
    reduced: bool,
    pick_colour: Pick,
    pick_icon: Pick,
) -> El {
    let Subject {
        prefix,
        label,
        accent,
        icon: chosen_icon,
        room,
    } = subject;
    // Each row is as wide as its choices and the gaps between them.
    let fit = |count: usize| {
        let wanted = theme::ICON_BUTTON;
        room.map_or(wanted, |room| {
            wanted.min((room - space::S2 * (count - 1) as f32) / count as f32)
        })
    };
    let swatch = fit(AccentColor::ALL.len());
    let cell = fit(ICONS.len());
    let mut colours = row()
        .key(format!("{prefix}-colours"))
        .focus_group()
        .directional_focus()
        .role("radiogroup")
        .label(format!("{label} colour"))
        .gap(space::S2)
        .center_y();
    for (index, candidate) in AccentColor::ALL.into_iter().enumerate() {
        let chosen = accent == candidate;
        let mut swatch = el()
            .key(format!("{prefix}-colour-{}", candidate.config_key()))
            .focusable(true)
            .role("radio")
            .label(candidate.label())
            .help(candidate.label())
            .checked(chosen)
            .focus_selected(chosen)
            .position_in_set(index + 1, AccentColor::ALL.len())
            .size(swatch, swatch)
            .radius(swatch / 2.0)
            .center()
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .hover(theme.hover)
            .press(theme.press)
            .on_press(move |state: &mut AppState| pick_colour(state, candidate.config_key()))
            .child(
                el().key(format!("selected-{chosen}"))
                    .transition(theme::glyph_morph(reduced))
                    .animated_changes()
                    .size(theme::ICON, theme::ICON)
                    .radius(theme::ICON / 2.0)
                    .fill(theme::accent_color(candidate))
                    .a11y_hidden(),
            );
        if chosen {
            swatch = swatch.border(2.0, theme::accent_color(candidate));
        }
        colours = colours.child(swatch);
    }
    let mut icons = row()
        .key(format!("{prefix}-icons"))
        .focus_group()
        .directional_focus()
        .role("radiogroup")
        .label(format!("{label} icon"))
        .gap(space::S2)
        .center_y();
    for (index, (token, name, glyph)) in ICONS.into_iter().enumerate() {
        let chosen = chosen_icon.is_some_and(|icon| std::ptr::eq(icon, glyph));
        let mut choice = el()
            .key(format!("{prefix}-icon-{token}"))
            .focusable(true)
            .role("radio")
            .label(name)
            .help(name)
            .checked(chosen)
            .focus_selected(chosen)
            .position_in_set(index + 1, ICONS.len())
            .size(cell, cell)
            .radius(theme::ICON_BUTTON_RADIUS.min(cell / 2.0))
            .center()
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .hover(theme.hover)
            .press(theme.press)
            .on_press(move |state: &mut AppState| pick_icon(state, token))
            .child(
                icon(glyph, theme::ICON)
                    .key(format!("selected-{chosen}"))
                    .transition(theme::glyph_morph(reduced))
                    .animated_changes()
                    .color(if chosen { theme.text } else { theme.icon })
                    .a11y_hidden(),
            );
        if chosen {
            choice = choice.fill(theme.press);
        }
        icons = icons.child(choice);
    }
    elaris_ui::col()
        .w_full()
        .gap(space::S2)
        .child(colours)
        .child(icons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_tokens_fall_back_to_a_stable_colour_and_no_icon() {
        let look = resolve(Some("unknown"), Some("unknown"), AccentColor::ALL.len() + 1);
        assert_eq!(look.accent, AccentColor::ALL[1]);
        assert!(look.icon.is_none());
    }

    #[test]
    fn each_picker_token_resolves_to_its_own_glyph() {
        for (token, _, glyph) in ICONS {
            assert!(std::ptr::eq(
                resolve(None, Some(token), 0).icon.unwrap(),
                glyph
            ));
        }
    }
}
