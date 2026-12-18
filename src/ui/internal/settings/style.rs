// SPDX-License-Identifier: GPL-3.0-only

//! Shared Settings metrics. Keep the page-specific treatment out of global theme defaults.

use elaris_ui::tok::{radius, space};
use elaris_ui_kit::ButtonMetrics;

use crate::ui::internal::PageContext;
use crate::ui::theme;

pub(super) const CARD_RADIUS: f32 = radius::LG + space::S1;

/// Buttons and form fields share a corner treatment. Inline actions are slightly shorter
/// than an editor so focus rings and menus still have breathing room.
pub(super) fn configure_controls(cx: &mut PageContext) {
    let mut buttons = ButtonMetrics::kit(&cx.kit);
    buttons.regular.height = theme::FIELD_HEIGHT - space::S1;
    buttons.regular.radius = theme::FIELD_RADIUS;
    cx.kit.metrics.button = Some(buttons);
    cx.kit.c.bg_button_neutral = cx.theme.overlay_control;
    cx.kit.c.border_base = cx.theme.separator;
    if !cx.reduced_motion {
        cx.kit.motion.hover = Some((theme::HOVER_ENTER, theme::HOVER_EXIT));
    }
}
