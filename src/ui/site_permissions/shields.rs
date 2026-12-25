// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::{Cx, El, NativeControlSize, NativeSwitch, NativeValue, col, icon, row, text};
use elaris_ui_kit::Switch;

use super::content::{Apply, note, press, row_icon, title_stack};
use crate::shields::{Action, Site};
use crate::site_controls::{SiteControlEvent, SiteControlPresentation, SiteControlsPage};
use crate::ui::components::rule::hairline;
use crate::ui::theme::{self, Theme};
use crate::ui::{icons, site_control_style as design};

const GAP: f32 = design::SECTION_GAP / 2.0;
const RECENT_HOSTS: usize = 4;

fn status(site: &Site) -> (&'static str, String) {
    if !site.enabled {
        ("Off for all sites", "Turn on in Settings".into())
    } else if site.excluded {
        ("Off for this site", "Site exception".into())
    } else if site.paused {
        ("Paused until restart", "Resume at any time".into())
    } else {
        let mode = if site.aggressive {
            "Aggressive"
        } else {
            "Standard"
        };
        let count = match site.blocked {
            Some(1) => "1 request blocked".into(),
            Some(count) => format!("{count} requests blocked"),
            None => "Count unavailable".into(),
        };
        (mode, count)
    }
}

fn card(theme: &Theme, site: &Site, title: &str, detail: &str) -> El {
    let (ink, well) = if site.enabled && !site.excluded && !site.paused {
        (theme.accent, theme.accent.alpha(0.14))
    } else {
        (theme.icon, theme.overlay_control)
    };
    row()
        .grow(1.0)
        .min_w(0.0)
        .h(design::FOOTER_HEIGHT)
        .gap(design::ICON_GAP)
        .center_y()
        .radius(design::INNER_RADIUS)
        .label(format!("{title}, {detail}"))
        .child(row_icon(&icons::SHIELD, ink, well))
        .child(title_stack(title, detail, theme))
}

fn protection_switch<S: 'static>(
    cx: &mut Cx<S>,
    theme: &Theme,
    presentation: &SiteControlPresentation,
    site: &Site,
    apply: Apply<S>,
) -> El {
    let temporary = presentation.private || (site.paused && !site.excluded);
    let (key, action) = if temporary {
        ("site-shields-session", Action::TogglePause)
    } else {
        ("site-shields-site", Action::ToggleSite)
    };
    let enabled = presentation.allows_shields(action);
    let on = site.enabled && !site.paused && !site.excluded;
    let label = "Elaris Shields for this site";
    let kit = theme.kit(theme.overlay_panel);
    let fallback = Switch::new(on)
        .label(label)
        .hide_label()
        .on_toggle_tx(move |state: &mut S, tx| {
            if enabled {
                apply(state, SiteControlEvent::Shields(action), tx);
            }
        })
        .build(&kit)
        .disabled(!enabled);
    cx.native_view(
        key,
        NativeSwitch::new(on)
            .enabled(enabled)
            .accessibility_label(label)
            .control_size(NativeControlSize::Small)
            .accent(theme.accent)
            .off_track(kit.c.layer_04)
            .fallback(fallback),
    )
    .on_native_value_change_tx(move |state: &mut S, value, tx| {
        if enabled && matches!(value, NativeValue::Boolean(next) if next != on) {
            apply(state, SiteControlEvent::Shields(action), tx);
        }
    })
}

pub(super) fn summary<S: 'static>(
    cx: &mut Cx<S>,
    theme: &Theme,
    presentation: &SiteControlPresentation,
    site: &Site,
    apply: Apply<S>,
) -> El {
    let (status, _) = status(site);
    let detail = match site.blocked {
        Some(count) if site.enabled && !site.excluded && !site.paused => {
            format!("{count} blocked")
        }
        _ if site.enabled && site.paused && !site.excluded => "Paused".into(),
        _ => status.into(),
    };
    let button = card(theme, site, "Elaris Shields", &detail)
        .key("site-shields")
        .pr(design::INSET / 2.0)
        .hover(theme.hover)
        .press(theme.press)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .role("button")
        .focusable(true)
        .child(icon(&icons::CHEVRON_RIGHT, design::ROW_GLYPH).color(theme.icon));
    let details = press(
        button,
        apply,
        SiteControlEvent::Page(SiteControlsPage::Shields),
    );
    row()
        .w_full()
        .center_y()
        .gap(GAP)
        .pr(design::INSET)
        .radius(design::INNER_RADIUS)
        .fill(theme.overlay_control)
        .child(details.pl(design::INSET))
        .child(protection_switch(cx, theme, presentation, site, apply))
}

fn actions(private: bool, hidden: bool) -> impl Iterator<Item = Action> {
    [
        Action::Pick,
        Action::Restore,
        Action::TogglePause,
        Action::ToggleLog,
    ]
    .into_iter()
    .filter(move |a| match a {
        Action::Restore => !private && hidden,
        Action::ToggleLog | Action::Pick => !private,
        _ => true,
    })
}

fn action_row<S: 'static>(
    theme: &Theme,
    presentation: &SiteControlPresentation,
    site: &Site,
    action: Action,
    apply: Apply<S>,
) -> El {
    let (key, glyph, label) = match action {
        Action::ToggleSite => unreachable!("handled by the protection switch"),
        Action::TogglePause => (
            "site-shields-pause",
            if site.paused {
                &icons::RESUME
            } else {
                &icons::PAUSE
            },
            if site.paused {
                "Resume protection"
            } else {
                "Pause until restart"
            },
        ),
        Action::Pick => ("site-shields-pick", &icons::SEARCH, "Block an element…"),
        Action::Restore => (
            "site-shields-restore",
            &icons::HISTORY,
            "Restore hidden elements…",
        ),
        Action::ToggleLog => ("site-shields-log", &icons::ACTIVITY, "Log blocked hosts"),
        Action::Settings => (
            "site-shields-settings",
            &icons::SETTINGS,
            "Settings and rules",
        ),
    };
    let mut button = row()
        .key(key)
        .w_full()
        .h(design::ROW_HEIGHT)
        .px(design::INSET)
        .gap(design::ICON_GAP)
        .center_y()
        .radius(design::INNER_RADIUS)
        .role("button")
        .label(label)
        .child(icon(glyph, design::ROW_GLYPH).color(theme.icon))
        .child(
            text(label)
                .font(design::ROW_TITLE)
                .color(theme.text)
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .truncate(),
        );
    if action == Action::ToggleLog {
        button = button.role("switch").checked(site.logging).child(
            text(if site.logging { "On" } else { "Off" })
                .font(design::SUBTITLE)
                .color(theme.text_muted),
        );
    }
    if action == Action::Settings {
        button = button.child(icon(&icons::OPEN, design::ROW_GLYPH).color(theme.icon));
    }
    if !presentation.allows_shields(action) {
        return button
            .disabled(true)
            .opacity(theme.disabled_opacity)
            .help("Unavailable on this page");
    }
    press(
        button
            .hover(theme.hover)
            .press(theme.press)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .focusable(true),
        apply,
        SiteControlEvent::Shields(action),
    )
}

fn log_lines(site: &Site) -> impl Iterator<Item = &str> {
    site.log
        .iter()
        .take(RECENT_HOSTS)
        .map(String::as_str)
        .chain(site.log.is_empty().then_some("No blocked hosts yet"))
}

pub(super) fn body<S: 'static>(
    cx: &mut Cx<S>,
    theme: &Theme,
    presentation: &SiteControlPresentation,
    apply: Apply<S>,
) -> El {
    let Some(site) = &presentation.shields else {
        return note("Shields are unavailable on this page.", theme);
    };
    let (status, detail) = status(site);
    let active = site.enabled && !site.excluded && !site.paused;
    let (title, subtitle) = if active {
        (detail.as_str(), status)
    } else {
        (status, detail.as_str())
    };
    let action = |a| action_row(theme, presentation, site, a, apply);
    let mut body = col()
        .w_full()
        .gap(0.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(GAP)
                .key("site-shields-status")
                .px(design::INSET)
                .py(GAP)
                .radius(design::INNER_RADIUS)
                .fill(if active {
                    theme.accent.alpha(0.09)
                } else {
                    theme.overlay_control
                })
                .child(card(theme, site, title, subtitle))
                .child(protection_switch(cx, theme, presentation, site, apply)),
        )
        .child(
            col()
                .w_full()
                .mt(GAP)
                .gap(design::ROW_GAP)
                .children(actions(presentation.private, site.hidden).map(action)),
        );
    if !presentation.private && site.logging {
        body = body.child(
            col()
                .key("site-shields-hosts")
                .w_full()
                .mt(GAP)
                .px(design::INSET)
                .py(GAP)
                .radius(design::INNER_RADIUS)
                .fill(theme.overlay_control)
                .gap(design::ROW_GAP)
                .children(log_lines(site).map(|line| {
                    text(line.to_owned())
                        .font(design::SUBTITLE)
                        .h(design::SUBTITLE.line_height)
                        .color(theme.text_muted)
                        .help(line.to_owned())
                        .single_line()
                        .truncate_middle()
                })),
        );
    }
    body.child(hairline(theme.overlay_border).my(GAP))
        .child(action(Action::Settings))
}

#[cfg(any(elaris_ui = "macos", test))]
pub(super) fn height(presentation: &SiteControlPresentation) -> f32 {
    let Some(site) = &presentation.shields else {
        return design::NOTE_HEIGHT;
    };
    let rows = |count: usize, height: f32| {
        count as f32 * height + count.saturating_sub(1) as f32 * design::ROW_GAP
    };
    let log = if !presentation.private && site.logging {
        GAP * 3.0 + rows(log_lines(site).count(), design::SUBTITLE.line_height)
    } else {
        0.0
    };
    design::FOOTER_HEIGHT
        + GAP * 3.0
        + rows(
            actions(presentation.private, site.hidden).count(),
            design::ROW_HEIGHT,
        )
        + log
        + crate::ui::components::rule::HAIRLINE
        + GAP * 2.0
        + design::ROW_HEIGHT
}
