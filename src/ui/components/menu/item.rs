// SPDX-License-Identifier: GPL-3.0-only

//! One menu row: its icon slot, label, tick, hover and press.

use std::rc::Rc;

use elaris_ui::tok::type_;
use elaris_ui::{El, Icon, PopupItem, Side, Tx, el, icon, row, text};

use super::highlight;
use crate::app::AppState;
use crate::ui::theme::{self, Theme};

/// What choosing a row does. Shared so a native menu can run it after the platform reports the pick.
pub(crate) type Select = Rc<dyn Fn(&mut AppState, &mut Tx)>;

pub(crate) struct MenuItem {
    label: String,
    icon: Option<&'static Icon>,
    lead: Option<El>,
    checked: Option<bool>,
    disabled: bool,
    /// The keys that do the same, shown at the trailing edge, such as "⌘D".
    shortcut: Option<String>,
    /// The same binding as an AppKit key equivalent on native context menus.
    key_equivalent: Option<elaris_ui::Shortcut>,
    /// Muted text in the shortcut's place, such as a count. Native menus put it after the label.
    hint: Option<String>,
    /// Extra space before the icon slot, for a row nested under the row above.
    indent: f32,
    select: Option<Select>,
}

impl MenuItem {
    pub(crate) fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            lead: None,
            checked: None,
            disabled: false,
            shortcut: None,
            key_equivalent: None,
            hint: None,
            indent: 0.0,
            select: None,
        }
    }

    /// The keys that do the same, shown at the trailing edge.
    /// Shows the chord that runs `shortcut` now, if it has one.
    pub(crate) fn shortcut_of(mut self, shortcut: crate::shortcuts::Shortcut) -> Self {
        self.shortcut = shortcut.hint();
        self.key_equivalent = key_equivalent(shortcut);
        self
    }

    /// Muted text at the trailing edge, in the shortcut's place, such as a count.
    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Nests the row `levels` steps under the rows above it, as a tree does.
    pub(crate) fn indent(mut self, levels: usize) -> Self {
        self.indent = levels as f32 * theme::MENU_INDENT;
        self
    }

    /// A static icon before the label.
    pub(crate) fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Anything before the label, such as a search engine's mark.
    pub(crate) fn lead(mut self, lead: El) -> Self {
        self.lead = Some(lead);
        self
    }

    /// A checkmark row: shows a tick when `on`.
    pub(crate) fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn on_select(mut self, select: impl Fn(&mut AppState) + 'static) -> Self {
        self.select = Some(Rc::new(move |state, _| select(state)));
        self
    }

    pub(crate) fn on_select_tx(
        mut self,
        select: impl Fn(&mut AppState, &mut Tx) + 'static,
    ) -> Self {
        self.select = Some(Rc::new(select));
        self
    }

    /// The row as a platform menu shows it, under `id`.
    pub(super) fn popup_item(&self, id: String) -> PopupItem {
        // Platform menus draw no indent, so a nested row leads with spaces instead.
        let levels = (self.indent / theme::MENU_INDENT).round() as usize;
        let mut title = format!("{}{}", "   ".repeat(levels), self.label);
        if let Some(hint) = &self.hint {
            title = format!("{title} ({hint})");
        }
        let item = PopupItem::new(id, title)
            .enabled(!self.disabled)
            .checked(self.checked == Some(true));
        match self.key_equivalent.clone() {
            Some(shortcut) => item.key_equivalent(shortcut),
            None => item,
        }
    }

    /// What choosing the row does, unless it is disabled.
    pub(super) fn selection(&self) -> Option<Select> {
        self.select.clone().filter(|_| !self.disabled)
    }

    pub(super) fn has_icon(&self) -> bool {
        self.icon.is_some() || self.lead.is_some()
    }

    pub(super) fn build(
        self,
        key: &str,
        index: usize,
        (delay, side): (f32, Side),
        reserve_icon: bool,
        state: &AppState,
        theme: &Theme,
    ) -> El {
        let reduced = state.reduced_motion();
        let owner = format!("{key}-item{index}");
        let disabled = self.disabled;
        let mut entry = row()
            .key(owner.clone())
            .role(if self.checked.is_some() {
                "menuitemcheckbox"
            } else {
                "menuitem"
            })
            .label(self.label.clone())
            .h(theme::MENU_ROW_HEIGHT)
            .px(theme::MENU_ROW_PADDING)
            .pl(theme::MENU_ROW_PADDING + self.indent)
            .gap(theme::MENU_ICON_GAP)
            .center_y()
            .radius(theme::MENU_ITEM_RADIUS)
            .continuous_corners()
            .hover(theme.hover)
            .press(theme.press)
            .focus_highlight(theme.overlay_selected)
            .focusable(!disabled)
            .focus_selected(self.checked == Some(true))
            .disabled(disabled)
            .enter_delay(if reduced { 0.0 } else { delay })
            .transition(theme::overlay_row_transition(reduced, side))
            .animated_changes();
        if disabled {
            entry = entry.opacity(theme.disabled_opacity);
        }
        let row = owner.clone();
        entry = entry.on_hover_change(move |state: &mut AppState, inside, tx| {
            highlight::hover_row(state, &row, inside, tx);
        });

        let ink = if disabled {
            theme.text_muted
        } else {
            theme.text
        };
        if reserve_icon {
            let glyph = match (self.lead, self.icon) {
                (Some(lead), _) => Some(lead),
                (None, Some(icon_glyph)) => {
                    Some(icon(icon_glyph, theme::MENU_ICON).color(theme.icon))
                }
                (None, None) => None,
            };
            entry = entry.child(
                el().key(format!("{key}-{index}-slot"))
                    .size(theme::MENU_ICON, theme::MENU_ICON)
                    .center()
                    .a11y_hidden()
                    .children(glyph),
            );
        }
        entry = entry.child(
            text(self.label)
                .font(type_::BODY)
                .color(ink)
                .single_line()
                .a11y_hidden(),
        );
        if let Some(keys) = self.shortcut.or(self.hint) {
            entry = entry
                .child(el().grow(1.0).min_w(theme::MENU_SHORTCUT_GAP))
                .child(
                    text(keys)
                        .font(type_::LABEL)
                        .color(theme.text_muted)
                        .single_line()
                        .a11y_hidden(),
                );
        }
        if let Some(on) = self.checked {
            entry = entry.checked(on);
            // A growing label measures as no width, so the panel could not widen to it; a spacer
            // pushes the tick to the trailing edge instead.
            entry = entry.child(el().grow(1.0));
            entry = entry.child(
                el().key(format!("{key}-{index}-tick"))
                    .size(theme::MENU_ICON, theme::MENU_ICON)
                    .center()
                    .a11y_hidden()
                    .child(
                        text("✓")
                            .font(type_::BODY)
                            .color(theme.text)
                            .opacity(if on { 1.0 } else { 0.0 }),
                    ),
            );
        }
        match self.select {
            Some(select) if !disabled => {
                entry.on_press_tx(move |state: &mut AppState, tx: &mut Tx| select(state, tx))
            }
            _ => entry,
        }
    }
}

/// The current binding in the UI framework's native menu representation.
fn key_equivalent(shortcut: elaris_commands::Shortcut) -> Option<elaris_ui::Shortcut> {
    let chord = shortcut.binding()?.chord;
    let key = if chord.key == '=' {
        "equal".to_owned()
    } else {
        chord.key.to_string()
    };
    let shift = if chord.shift { "shift+" } else { "" };
    let option = if chord.option { "alt+" } else { "" };
    format!("mod+{option}{shift}{key}").parse().ok()
}
