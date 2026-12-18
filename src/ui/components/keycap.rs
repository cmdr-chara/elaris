// SPDX-License-Identifier: GPL-3.0-only

//! A shortcut drawn as a row of keycaps.

use elaris_ui::tok::{radius, space, type_};
use elaris_ui::{El, row, text};

use crate::ui::theme::{self, Theme};

/// One cap per label, such as `["⇧", "⌘", "T"]` or `["Ctrl", "Shift", "T"]`.
pub(in crate::ui) fn keycaps(theme: &Theme, caps: &[String]) -> El {
    row()
        .gap(space::S1)
        .center_y()
        .a11y_hidden()
        .children(caps.iter().map(|cap| {
            row()
                .min_w(theme::KEYCAP_SIZE)
                .h(theme::KEYCAP_SIZE)
                .px(space::S1 + 1.0)
                .center()
                .radius(radius::SM)
                .fill(theme.overlay_control)
                .continuous_corners()
                .border(1.0, theme.overlay_border)
                .child(
                    text(cap.as_str())
                        .font(type_::LABEL)
                        .color(theme.text)
                        .single_line(),
                )
        }))
}
