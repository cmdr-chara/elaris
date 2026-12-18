// SPDX-License-Identifier: GPL-3.0-only

//! Inspector window layout, section navigation and shared presentation helpers.

mod activity;
mod controls;
mod frames;
mod overview;
mod resources;

use elaris_core::settings::Settings;
use elaris_ui::performance::Metric;
use elaris_ui::tok::{space, type_};
use elaris_ui::{Align, Cx, El, ScrollSpec, col, el, row, text};
use elaris_ui_kit::{Button, ButtonVariant, Kit};

use crate::ui::theme::{self, Theme};

use super::{Section, State, model};

pub(super) fn view(state: &State, cx: &mut Cx<State>) -> El {
    let theme = theme::for_settings(&Settings::default(), cx.system_dark());
    let kit = theme.kit(theme.page);
    let mut overlays = Vec::new();
    col()
        .key("performance-inspector")
        .w_full()
        .h_full()
        .fill(theme.page)
        .child(controls::header(state, &theme, &kit, &mut overlays))
        .child(section_nav(state, &theme, &kit))
        .child(
            col()
                .key("performance-inspector-content-scroll")
                .w_full()
                .grow(1.0)
                .padding(space::S6)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(section_view(state, &theme, &kit)),
        )
        .children(overlays)
}

fn section_nav(state: &State, theme: &Theme, kit: &Kit) -> El {
    let sections = [
        (Section::Overview, "Overview"),
        (Section::Frames, "Frames"),
        (Section::Invalidation, "Invalidation"),
        (Section::Animations, "Animations"),
        (Section::Resources, "Resources"),
    ];
    row()
        .key("performance-inspector-sections")
        .w_full()
        .gap(space::S1)
        .py(space::S2)
        .px(space::S6)
        .border_sides([0.0, 0.0, 0.5, 0.0], theme.separator)
        .children(sections.into_iter().map(|(section, label)| {
            choice_button(kit, label, state.section == section, move |state| {
                state.section = section;
            })
        }))
}

fn section_view(state: &State, theme: &Theme, kit: &Kit) -> El {
    match state.section {
        Section::Overview => overview::view(state, theme),
        Section::Frames => frames::view(state, theme, kit),
        Section::Invalidation => activity::invalidation(state, theme),
        Section::Animations => activity::animations(state, theme),
        Section::Resources => resources::view(state, theme, kit),
    }
}

fn choice_button(
    kit: &Kit,
    label: &'static str,
    selected: bool,
    choose: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(label)
        .variant(if selected {
            ButtonVariant::GhostMuted
        } else {
            ButtonVariant::GhostFaint
        })
        .pressed(selected)
        .on_press(choose)
        .build(kit)
}

fn stat_label(state: &State, metric: Metric) -> Option<String> {
    model::statistics(state, metric).map(|statistics| {
        format!(
            "mean {} · p50 {} · p95 {} · p99 {} · n={}",
            model::format_ms(statistics.mean_ms),
            model::format_ms(statistics.median_ms),
            model::format_ms(statistics.p95_ms),
            model::format_ms(statistics.p99_ms),
            statistics.sample_count,
        )
    })
}

fn metric_row(label: &str, value: Option<String>, theme: &Theme) -> El {
    row()
        .w_full()
        .min_h(25.0)
        .center_y()
        .gap(space::S3)
        .border_sides([0.0, 0.0, 0.5, 0.0], theme.separator)
        .child(
            text(label)
                .grow(1.0)
                .font(type_::LABEL)
                .color(theme.text_muted),
        )
        .child(
            text(value.unwrap_or_else(|| "Unavailable".to_owned()))
                .min_w(190.0)
                .align(Align::End)
                .font(type_::MONO_CAPTION.mono())
                .color(theme.text),
        )
}

fn section_title(label: &str, theme: &Theme) -> El {
    text(label).font(type_::TITLE).color(theme.text)
}

fn note(theme: &Theme, message: &str) -> El {
    el().w_full()
        .padding(space::S3)
        .fill(theme.window)
        .border(0.5, theme.separator)
        .radius(space::S2)
        .child(
            text(message)
                .font(type_::LABEL)
                .color(theme.text_muted)
                .wrap()
                .w_full(),
        )
}
