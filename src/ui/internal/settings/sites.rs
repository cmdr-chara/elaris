// SPDX-License-Identifier: GPL-3.0-only

//! Site settings: how pages load by default, and the exceptions saved for individual sites.

use elaris_ui::El;
use elaris_ui::text;
use elaris_ui::tok::type_;
use elaris_ui_kit::{Button, ButtonVariant, SegmentedControl};

use crate::app::AppState;
use crate::ui::components::widgets::setting_with;
use crate::ui::internal::PageContext;
use elaris_core::permissions::AutoplayPolicy;

use super::entry::Entry;
use super::row::{described, marked, setting};
use super::section;

const ZOOM: Entry = Entry::new(
    "page-zoom",
    "Default page zoom",
    "Sites with saved zoom keep their own level.",
)
.keywords(&["scale", "size", "magnify"]);
const AUTOPLAY: Entry = Entry::new(
    "autoplay",
    "Autoplay",
    "Whether pages may start media on their own. Individual sites can differ.",
)
.keywords(&["video", "audio", "media", "sound"]);
const EXCEPTIONS: Entry = Entry::new(
    "site-exceptions",
    "Saved site settings",
    "Permissions, autoplay, zoom and dark mode saved for individual sites.",
)
.keywords(&[
    "exceptions",
    "camera",
    "microphone",
    "location",
    "notifications",
    "permissions",
    "reset",
    "remove",
]);

pub(super) const ENTRIES: &[&Entry] = &[&ZOOM, &AUTOPLAY, &EXCEPTIONS];

pub(super) fn sections(cx: &mut PageContext) -> Vec<El> {
    vec![defaults(cx), saved(cx)]
}

fn defaults(cx: &mut PageContext) -> El {
    const ZOOM_OPTIONS: [u16; 5] = [75, 90, 100, 125, 150];
    let current = cx.state.settings.page_zoom;
    let selected = ZOOM_OPTIONS.iter().position(|&zoom| zoom == current);
    let zoom = SegmentedControl::new(&["75%", "90%", "100%", "125%", "150%"], selected)
        .fit()
        .label("Default page zoom")
        .on_pick(|state: &mut AppState, index, _| state.set_page_zoom(ZOOM_OPTIONS[index]))
        .build(&cx.kit);
    let autoplay = SegmentedControl::new(
        &AutoplayPolicy::ALL.map(AutoplayPolicy::label),
        AutoplayPolicy::ALL
            .iter()
            .position(|policy| *policy == cx.state.settings.autoplay),
    )
    .fit()
    .label("Autoplay")
    .on_pick(|state: &mut AppState, index, _| {
        state.set_autoplay_default(AutoplayPolicy::ALL[index]);
    })
    .build(&cx.kit);
    section(
        "Defaults",
        cx.theme,
        [
            described(
                cx,
                &ZOOM,
                &format!("Currently {current}%. {}", ZOOM.description),
                zoom,
            ),
            setting(cx, &AUTOPLAY, autoplay),
        ],
    )
}

/// The sites with saved settings, filtered by host, each with a reset.
fn saved(cx: &mut PageContext) -> El {
    // A private window keeps no site settings of its own, and leaves the saved ones alone.
    if cx.state.browser.private {
        return section(
            "Saved sites",
            cx.theme,
            [
                text("Saved site settings aren\u{2019}t shown in private windows.")
                    .font(type_::BODY)
                    .color(cx.theme.text_muted)
                    .wrap(),
            ],
        );
    }
    let filter = super::row::filter(
        cx,
        &cx.state.site_filter,
        "site-filter",
        "Filter saved sites",
        |state| &mut state.site_filter,
        |state, _| state.site_filter.clear(),
    );
    let query = cx.state.site_filter.text.trim().to_lowercase();
    let all = cx.state.site_exceptions();
    let total = all.len();
    let mut rows = vec![marked(cx, EXCEPTIONS.key(), filter)];
    let shown = all
        .into_iter()
        .filter(|site| site.host.contains(&query))
        .map(|site| {
            let detail = text(site.notes.join(" · "))
                .font(type_::BODY)
                .color(cx.theme.text_muted)
                .wrap();
            let host = site.host.clone();
            let reset = Button::new("Reset")
                .variant(ButtonVariant::Neutral)
                .on_press(move |state: &mut AppState| state.reset_site_exceptions(&host))
                .build(&cx.kit);
            setting_with(cx, &site.host, detail, reset).key(format!("site-{}", site.host))
        });
    rows.extend(shown);
    if rows.len() == 1 {
        let message = if total == 0 {
            "No sites have saved settings."
        } else {
            "No saved site matches the filter."
        };
        rows.push(
            text(message)
                .font(type_::BODY)
                .color(cx.theme.text_muted)
                .wrap(),
        );
    }
    section("Saved sites", cx.theme, rows)
}
