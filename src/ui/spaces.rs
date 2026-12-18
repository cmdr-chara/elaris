// SPDX-License-Identifier: GPL-3.0-only

//! How a space looks: the colour and icon it stores as tokens, resolved against the theme, and
//! the round badge the dock and the editor show. A space with no colour or icon of its own is
//! drawn in a palette colour chosen by its place, with its name's first letter in place of an
//! icon, so it never changes look because another space came or went.

use elaris_core::appearance::AccentColor;
use elaris_session::spaces::Space;
use elaris_ui::tok::type_;
use elaris_ui::{Color, El, el, icon, text};

mod creator;
mod editor;
mod fields;

pub(super) use creator::view as creator;
pub(super) use editor::view as editor;

use super::components::identity::{DISC_ALPHA, Resolved, resolve};
use super::theme;

/// How much stronger the badge of the space on screen is tinted than the others.
const ACTIVE_DISC_ALPHA: f32 = 0.38;
/// The glyph's share of the badge.
const GLYPH_SHARE: f32 = 0.58;

/// `ordinal` is the space's place in the window's list, which picks its default colour.
pub(super) fn look_of(space: &Space, ordinal: usize) -> Resolved {
    resolve(space.color.as_deref(), space.icon.as_deref(), ordinal)
}

/// The colour a space tints the window with, if it was given one.
pub(super) fn tint_color(color: Option<&str>) -> Option<Color> {
    let accent = AccentColor::from_config_key(color?)?;
    Some(theme::accent_color(accent))
}

/// The space's first letter, uppercased, for a space with no icon.
fn initial(space: &Space) -> String {
    space
        .name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "•".into())
}

/// A round badge `size` wide. The space on screen is ringed and tinted more. Hidden from
/// assistive technology: the button or field around it carries the name.
fn badge(space: &Space, ordinal: usize, active: bool, reduced: bool, size: f32) -> El {
    let look = look_of(space, ordinal);
    let color = theme::accent_color(look.accent);
    let tint = if active {
        ACTIVE_DISC_ALPHA
    } else {
        DISC_ALPHA
    };
    let mut disc = el()
        .key(format!("space-badge-{}", space.id.raw()))
        .size(size, size)
        .radius(size / 2.0)
        .fill(color.alpha(tint))
        .center()
        .a11y_hidden();
    if active {
        disc = disc.border(theme::SPACE_RING_WIDTH, color);
    }
    let glyph = match look.icon {
        Some(glyph) => icon(glyph, size * GLYPH_SHARE).color(color),
        None => text(initial(space))
            .font(type_::TITLE)
            .color(color)
            .single_line(),
    };
    disc.child(
        glyph
            .key(format!(
                "glyph-{}-{}",
                space.icon.as_deref().unwrap_or("initial"),
                look.accent.config_key()
            ))
            .transition(theme::glyph_morph(reduced))
            .animated_changes(),
    )
}
