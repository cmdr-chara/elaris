// SPDX-License-Identifier: GPL-3.0-only

//! Reusable surface treatments. Callers keep their layout, native material and input handling.

use elaris_ui::{Color, El};

use crate::ui::theme::{self, Theme};

/// Only the outer tab rises. A focused pane inside a split keeps its own, flatter treatment.
pub(in crate::ui) fn current_tab(tab: El, theme: &Theme) -> El {
    tab.fill(theme.tab_active)
        .border(1.0, theme.separator)
        .shadow(
            theme::ACTIVE_SHADOW_Y,
            theme::ACTIVE_SHADOW_BLUR,
            theme.tab_active_shadow,
        )
}

/// Splits in the rail, the favourites grid and the horizontal strip share one silhouette.
pub(in crate::ui) fn split_tab(group: El, shown: bool, theme: &Theme) -> El {
    if shown {
        current_tab(group, theme)
    } else {
        group.fill(theme.address_field)
    }
}

/// A single elevation for anchored utility panels. The caller can still opt into native glass.
pub(in crate::ui) fn popover(frame: El, radius: f32, fill: Color, theme: &Theme) -> El {
    frame
        .radius(radius)
        .continuous_corners()
        .fill(fill)
        .border(1.0, theme.overlay_border)
        .shadow(
            theme::MENU_SHADOW_Y,
            theme::MENU_SHADOW_BLUR,
            theme.overlay_shadow,
        )
}
