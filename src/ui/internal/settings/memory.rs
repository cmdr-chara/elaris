// SPDX-License-Identifier: GPL-3.0-only

//! Performance: Memory Saver, its mode and the sites it always keeps awake.

use elaris_ui::tok::{space, type_};
use elaris_ui::{El, Key, col, icon, row, text, text_input};
use elaris_ui_kit::Button;

use crate::app::AppState;
use crate::ui::components::controls;
use crate::ui::components::widgets::{row_title, setting};
use crate::ui::icons;
use crate::ui::internal::PageContext;
use crate::ui::theme;
use elaris_memory_saver::MemorySaver;

use super::entry::Entry;
use super::row::{marked, with_detail};
use super::section;

const MEMORY_SAVER: Entry = Entry::new(
    "memory-saver",
    "Memory Saver",
    "Hibernates background tabs to free memory. They pick up where they left off when you return.",
)
.keywords(&["hibernate", "sleep", "ram", "memory", "tabs", "performance"]);
const KEEP_AWAKE: Entry = Entry::new(
    "keep-awake-sites",
    "Never hibernate these sites",
    "Tabs on these sites, and their subdomains, never hibernate.",
)
.keywords(&["exclude", "allow list", "memory saver"])
.when(saver_on);

/// With Memory Saver off no tab sleeps, so there is nothing to keep awake.
fn saver_on(state: &AppState) -> bool {
    state.browser.supports_sleep() && state.settings.memory_saver != MemorySaver::Off
}

pub(super) const ENTRIES: &[&Entry] = &[&MEMORY_SAVER, &KEEP_AWAKE];

const SITE_FIELD: &str = "keep-awake-site";

/// Memory Saver's sections: its mode, then the sites it always keeps awake.
pub(super) fn sections(cx: &mut PageContext) -> Vec<El> {
    if !cx.state.browser.supports_sleep() {
        return vec![section(
            "Memory Saver",
            cx.theme,
            [text("This browser engine cannot hibernate tabs.")
                .font(type_::BODY)
                .color(cx.theme.text_muted)
                .wrap()],
        )];
    }
    let mode = cx.state.settings.memory_saver;
    let mut sections = vec![mode_section(mode, cx)];
    if saver_on(cx.state) {
        let mut rows = vec![keep_awake(cx)];
        for site in &cx.state.settings.keep_awake_sites {
            rows.push(kept_site(site, cx));
        }
        sections.push(section("Never hibernate", cx.theme, rows));
    }
    sections
}

/// The mode list under a heading, with what Memory Saver does and has freed as its caption.
fn mode_section(mode: MemorySaver, cx: &PageContext) -> El {
    let theme = cx.theme;
    super::section_content(
        "Memory Saver",
        theme,
        None,
        col()
            .w_full()
            .gap(theme::PAGE_SECTION_TITLE_GAP)
            .child(marked(cx, MEMORY_SAVER.key(), caption(cx)))
            .child(super::settings_rows(theme, modes(mode, cx))),
    )
}

/// What Memory Saver does, and what sleeping tabs have freed once any have slept.
fn caption(cx: &PageContext) -> El {
    let theme = cx.theme;
    let mut caption = col()
        .px(theme::PAGE_GROUP_PADDING)
        .gap(theme::PAGE_ROW_COPY_GAP)
        .child(
            text(MEMORY_SAVER.description)
                .font(type_::BODY)
                .color(theme.text_muted)
                .wrap(),
        );
    if let Some(freed) = freed() {
        caption = caption.child(
            row()
                .key("memory-freed")
                .gap(space::S1)
                .center_y()
                .child(
                    icon(&icons::BED, theme::ICON)
                        .color(theme.icon)
                        .a11y_hidden(),
                )
                .child(text(freed).font(type_::BODY).color(theme.text).wrap()),
        );
    }
    caption
}

/// The modes as a list of radio rows, each saying when tabs sleep. The chosen one carries a tick.
fn modes(mode: MemorySaver, cx: &PageContext) -> Vec<El> {
    let theme = cx.theme;
    let count = MemorySaver::ALL.len();
    MemorySaver::ALL
        .into_iter()
        .enumerate()
        .map(|(index, choice)| {
            let selected = choice == mode;
            let tick = elaris_ui::canvas(
                elaris_ui::Shape::new()
                    .stroke(icons::TICK.to_vec(), theme::TICK_STROKE, theme.accent)
                    .view_box(theme::ICON, theme::ICON),
            )
            .size(theme::ICON, theme::ICON)
            .opacity(if selected { 1.0 } else { 0.0 })
            .a11y_hidden();
            setting(cx, choice.label(), choice.description(), tick)
                .key(format!("memory-saver-{}", choice.label().to_lowercase()))
                .role("radio")
                .label(choice.label())
                .description(choice.description())
                .checked(selected)
                .position_in_set(index + 1, count)
                .focusable(true)
                .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
                .on_press(move |state: &mut AppState| state.set_memory_saver(choice))
        })
        .collect()
}

/// What sleeping tabs have freed since Elaris started, once any have slept.
fn freed() -> Option<String> {
    match crate::app::memory_saver_freed() {
        (_, 0) => None,
        (0, tabs) => Some(format!(
            "{} hibernated since Elaris started.",
            tabs_label(tabs)
        )),
        (bytes, tabs) => Some(format!(
            "{} freed by hibernating {} since Elaris started.",
            elaris_core::processes::format_memory(bytes),
            tabs_label(tabs)
        )),
    }
}

fn tabs_label(tabs: u64) -> String {
    if tabs == 1 {
        "1 tab".to_owned()
    } else {
        format!("{tabs} tabs")
    }
}

fn keep_awake(cx: &mut PageContext) -> El {
    let theme = cx.theme;
    let input = &cx.state.memory_saver.site_input;
    let field = text_input(input, type_::BODY)
        .key(SITE_FIELD)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .placeholder("mail.example.com", theme.text_muted)
        .label("Site to never hibernate")
        .on_edit(|state: &mut AppState| &mut state.memory_saver.site_input)
        .on_input_key(|state: &mut AppState, event, _| {
            if event.key == Key::Enter {
                state.add_keep_awake_site();
                true
            } else {
                false
            }
        });
    let field = row()
        .grow(1.0)
        .min_w(0.0)
        .h(theme::FIELD_HEIGHT)
        .center_y()
        .px(theme::FIELD_PADDING)
        .radius(theme::FIELD_RADIUS)
        .fill(theme.address_field)
        .border(1.0, theme.control_border)
        .focus_within_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .child(field);
    let add = Button::new("Add")
        .disabled(input.text.trim().is_empty())
        .on_press(|state: &mut AppState| state.add_keep_awake_site())
        .build(&cx.kit);
    let control = row()
        .w(theme::PAGE_CONTROL_WIDTH)
        .gap(space::S2)
        .center_y()
        .child(field)
        .child(add);
    let detail = cx.state.memory_saver.site_error.map_or_else(
        || {
            text(KEEP_AWAKE.description)
                .font(type_::BODY)
                .color(theme.text_muted)
                .wrap()
        },
        |error| {
            text(error)
                .font(type_::BODY)
                .color(theme.text)
                .wrap()
                .role("alert")
        },
    );
    with_detail(cx, &KEEP_AWAKE, detail, control)
}

fn kept_site(site: &str, cx: &PageContext) -> El {
    let removed = site.to_owned();
    let remove = controls::icon_button(
        &format!("keep-awake-remove-{site}"),
        &format!("Let {site} hibernate"),
        &icons::CLOSE,
        theme::CLOSE_BUTTON,
        cx.theme,
    )
    .focusable(true)
    .on_press(move |state: &mut AppState| state.remove_keep_awake_site(&removed));
    row()
        .key(format!("keep-awake-{site}"))
        .w_full()
        .justify_between()
        .center_y()
        .child(
            row()
                .gap(space::S2)
                .center_y()
                .min_w(0.0)
                .child(
                    icon(&icons::PAGE, theme::ICON)
                        .color(cx.theme.icon)
                        .a11y_hidden(),
                )
                .child(row_title(site, cx.theme)),
        )
        .child(remove)
}
