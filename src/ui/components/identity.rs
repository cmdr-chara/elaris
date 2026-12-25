// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::tok::space;
use elaris_ui::{El, Icon, el, icon, row};

use crate::app::AppState;
use crate::ui::icons;
use crate::ui::theme::{self, Theme};

/// The icons profiles may use, with the token the registry stores and the name shown to people.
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

pub(in crate::ui) struct Resolved {
    pub(in crate::ui) icon: Option<&'static Icon>,
}

pub(in crate::ui) fn resolve(icon: Option<&str>) -> Resolved {
    Resolved {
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
    pub(in crate::ui) icon: Option<&'static Icon>,
    /// The room the rows have, when it is less than they would take: the choices shrink to fit.
    pub(in crate::ui) room: Option<f32>,
}

pub(in crate::ui) fn pickers(
    subject: Subject,
    theme: &Theme,
    reduced: bool,
    pick_icon: Pick,
) -> El {
    let Subject {
        prefix,
        label,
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
    let cell = fit(ICONS.len());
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
    icons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_tokens_fall_back_to_no_icon() {
        let look = resolve(Some("unknown"));
        assert!(look.icon.is_none());
    }

    #[test]
    fn each_picker_token_resolves_to_its_own_glyph() {
        for (token, _, glyph) in ICONS {
            assert!(std::ptr::eq(resolve(Some(token)).icon.unwrap(), glyph));
        }
    }
}
