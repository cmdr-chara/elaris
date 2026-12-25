// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::tok::type_;
use elaris_ui::{El, PopupItem, PopupMenu, icon, row, text};

use super::{Menu, MenuItem};
use crate::app::AppState;
use crate::ui::theme::{self, Theme};

/// A dropdown: a field showing the current choice, which opens a menu of every choice with the
/// current one ticked.
pub(crate) struct Dropdown<T> {
    key: &'static str,
    label: String,
    width: f32,
    pill: bool,
    current: Option<T>,
    options: Vec<(T, String)>,
    on_open: Option<fn(&mut AppState, &mut elaris_ui::Tx)>,
    choose: Option<fn(&mut AppState, T)>,
    search: Option<El>,
}

impl<T: Clone + PartialEq + 'static> Dropdown<T> {
    pub(crate) fn new(key: &'static str, label: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            width: theme::PAGE_CONTROL_WIDTH,
            pill: false,
            current: None,
            options: Vec::new(),
            on_open: None,
            choose: None,
            search: None,
        }
    }

    pub(crate) fn options<L: Into<String>>(
        mut self,
        options: impl IntoIterator<Item = (T, L)>,
    ) -> Self {
        self.options = options
            .into_iter()
            .map(|(value, label)| (value, label.into()))
            .collect();
        self
    }

    /// How wide the closed control is, where a page's usual width does not fit.
    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub(crate) fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    pub(crate) fn current(mut self, current: T) -> Self {
        self.current = Some(current);
        self
    }

    pub(crate) fn on_open(mut self, on_open: fn(&mut AppState, &mut elaris_ui::Tx)) -> Self {
        self.on_open = Some(on_open);
        self
    }

    pub(crate) fn search(mut self, field: El) -> Self {
        self.search = Some(field);
        self
    }

    pub(crate) fn on_choose(mut self, choose: fn(&mut AppState, T)) -> Self {
        self.choose = Some(choose);
        self
    }

    fn field(&self, state: &AppState, theme: &Theme) -> El {
        let open = state.open_dropdown == Some(self.key);
        let shown = self
            .options
            .iter()
            .find(|(value, _)| Some(value) == self.current.as_ref())
            .map_or("", |(_, label)| label.as_str());
        let field = if self.pill {
            row()
                .h(40.0)
                .px(14.0)
                .radius(20.0)
                .fill(theme.dialog_well())
        } else {
            row()
                .h(theme::FIELD_HEIGHT)
                .px(theme::FIELD_PADDING)
                .radius(theme::FIELD_RADIUS)
                .continuous_corners()
                .border(1.0, theme.control_border)
        };
        field
            .key(format!("{}-field", self.key))
            .w(self.width)
            .gap(theme::MENU_ICON_GAP)
            .center_y()
            .hover(theme.hover)
            .press(theme.press)
            .focusable(true)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .role("combobox")
            .expanded(open)
            .a11y_value(shown)
            .label(self.label.clone())
            .child(
                text(shown)
                    .font(type_::BODY)
                    .color(theme.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .single_line()
                    .truncate()
                    .a11y_hidden(),
            )
            .child(
                icon(&crate::ui::icons::CHEVRON_DOWN, theme::ICON)
                    .color(theme.icon)
                    .a11y_hidden(),
            )
    }

    /// A plain picker above independently hosted native material. AppKit tracks it in front of
    /// the window; it is not painted into the Metal layer beneath the glass.
    pub(crate) fn build_platform_popup(self, state: &AppState, theme: &Theme) -> El {
        debug_assert!(
            self.search.is_none(),
            "a platform picker has no search field"
        );
        let key = self.key;
        let anchor = format!("{key}-field");
        let field = self.field(state, theme);
        field.on_press_tx(move |state: &mut AppState, tx| {
            if state.open_dropdown == Some(key) {
                return;
            }
            let generation = state.open_keyed_dropdown(key);
            if let Some(on_open) = self.on_open {
                on_open(state, tx);
            }
            let menu = PopupMenu::new().items(self.options.iter().enumerate().map(
                |(index, (value, label))| {
                    PopupItem::new(index.to_string(), label.clone())
                        .checked(Some(value) == self.current.as_ref())
                },
            ));
            let values = self
                .options
                .iter()
                .map(|(value, _)| value.clone())
                .collect::<Vec<_>>();
            tx.popup_menu(
                menu,
                anchor.clone(),
                move |state: &mut AppState, picked, _| {
                    // A late answer must not close or edit a subsequently opened picker.
                    if !state.finish_keyed_dropdown(key, generation) {
                        return;
                    }
                    if let (Some(choose), Some(value)) = (
                        self.choose,
                        picked
                            .and_then(|id| id.parse::<usize>().ok())
                            .and_then(|index| values.get(index)),
                    ) {
                        choose(state, value.clone());
                    }
                },
            );
        })
    }

    pub(crate) fn build(self, state: &AppState, theme: &Theme, layer: &mut Vec<El>) -> El {
        let key = self.key;
        let open = state.open_dropdown == Some(key);
        let field = self.field(state, theme);
        let field = field.on_press_tx(move |state: &mut AppState, tx| {
            if state.open_dropdown == Some(key) {
                state.open_dropdown = None;
            } else {
                state.open_keyed_dropdown(key);
                if let Some(on_open) = self.on_open {
                    on_open(state, tx);
                }
            }
        });
        let mut menu = Menu::new(key)
            .trigger(field)
            .open(open)
            .on_close(move |state| {
                state.open_dropdown.take_if(|current| *current == key);
            })
            .min_width(self.width);
        if let Some(field) = self.search {
            menu = menu.search(field);
        }
        for (value, label) in self.options {
            let mut item = MenuItem::new(label).checked(Some(&value) == self.current.as_ref());
            if let Some(choose) = self.choose {
                item = item.on_select(move |state: &mut AppState| {
                    state.open_dropdown = None;
                    choose(state, value.clone());
                });
            }
            menu = menu.item(item);
        }
        menu.build(state, theme, layer)
    }
}
