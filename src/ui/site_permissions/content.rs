// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::tok::type_;
use elaris_ui::{El, PopupItem, PopupMenu, Shape, Transition, Tx, col, el, icon, row, text};

use crate::app::AppState;
use crate::site_controls::{
    SiteControlAction, SiteControlEvent, SiteControlPresentation, SiteControlsPage,
};
use crate::ui::components::controls;
use crate::ui::components::rule::hairline;
use crate::ui::icons;
use crate::ui::site_control_style as design;
use crate::ui::theme::{self, Theme};
use elaris_core::permissions::{AutoplayPolicy, PermissionKind, PermissionState};
use elaris_core::settings::SiteForceDark;

/// The overflow button's key, which its menu anchors to.
const MORE_KEY: &str = "site-controls-overflow";

/// Where the controls send their edits, so the same panel drives the app's state or a native
/// popover's copy of it.
pub(crate) type Apply<S> = fn(&mut S, SiteControlEvent, &mut Tx);

/// What the panel draws.
pub(crate) struct Panel<'a> {
    pub(crate) site: &'a SiteControlPresentation,
    pub(crate) page: SiteControlsPage,
    /// The action showing its confirmation.
    pub(crate) done: Option<SiteControlAction>,
    pub(crate) theme: &'a Theme,
    pub(crate) reduced: bool,
}

/// `child` on the panel the Rune popover draws; a native popover draws its own.
#[cfg(not(elaris_ui = "macos"))]
pub(super) fn shell(theme: &Theme, reduced_motion: bool, child: El) -> El {
    let frame = crate::ui::components::widgets::block_pointer(col())
        .key("site-controls-popover")
        .w(design::WIDTH)
        .padding(design::PADDING)
        .gap(0.0);
    crate::ui::components::surface::popover(frame, design::OUTER_RADIUS, theme.overlay_panel, theme)
        .transition(theme::overlay_reveal(reduced_motion))
        .token_motion(if reduced_motion {
            elaris_ui::Spring::NONE
        } else {
            theme::OMNIBOX_MOTION
        })
        .child(child)
}

/// The page the panel is on. Its width is the popover's less its padding.
pub(crate) fn content<S: 'static>(panel: &Panel, apply: Apply<S>) -> El {
    let Panel {
        site, page, theme, ..
    } = *panel;
    let transition = if panel.reduced {
        Transition::none()
    } else {
        Transition::opacity()
    };
    match page {
        SiteControlsPage::Main => main_page(panel, apply),
        SiteControlsPage::Security => security_page(theme, site, apply),
        SiteControlsPage::Extension(serial) => subpage(
            theme,
            site,
            "Extension",
            apply,
            choices_list(
                theme,
                "extension-menu",
                vec![(
                    "Remove Extension".into(),
                    false,
                    SiteControlEvent::RemoveExtension(serial),
                )],
                apply,
            ),
        ),
        SiteControlsPage::More => more_page(theme, site, apply),
    }
    .key(format!("site-controls-page-{}", page_key(page)))
    .transition(transition)
}

fn page_key(page: SiteControlsPage) -> &'static str {
    match page {
        SiteControlsPage::Main => "main",
        SiteControlsPage::Security => "security",
        SiteControlsPage::More => "more",
        SiteControlsPage::Extension(_) => "extension",
    }
}

fn main_page<S: 'static>(panel: &Panel, apply: Apply<S>) -> El {
    let Panel { site, theme, .. } = *panel;
    let main = col().w_full().gap(0.0).child(action_tiles(panel, apply));
    let main = match &site.extensions {
        Some(buttons) => main.child(extensions(theme, buttons, apply)),
        None => main,
    };
    if site.origin.is_none() {
        let message = if site.url.is_some() {
            "Elaris pages do not use website permissions."
        } else {
            "Open a website to manage its permissions."
        };
        return main.child(note(message, theme).mt(design::SECTION_GAP));
    }

    let permissions = if site.permissions_ready {
        control_group().children(
            listed_permissions(site)
                .map(|(kind, permission)| permission_row(theme, kind, permission, apply)),
        )
    } else {
        note(
            "Private permissions are available when the page is ready.",
            theme,
        )
    };
    let mut page_preferences = control_group().child(force_dark_row(theme, site, apply));
    if !site.private {
        page_preferences = page_preferences.child(autoplay_row(theme, site, apply));
    }

    let heading = if site.private {
        "Private site settings"
    } else {
        "Settings"
    };
    main.child(section_title("site-controls-heading", heading, theme))
        .child(permissions)
        .child(page_preferences.mt(design::SECTION_GAP / 2.0))
        .child(separator(theme).my(design::SECTION_GAP / 2.0))
        .child(site_footer(theme, site, apply))
}

fn section_title(key: &'static str, title: &'static str, theme: &Theme) -> El {
    row()
        .key(key)
        .h(design::CAPTION_HEIGHT)
        .px(design::INSET / 2.0)
        .mt(design::SECTION_GAP / 2.0)
        .center_y()
        .child(
            text(title)
                .font(design::CAPTION)
                .color(theme.text)
                .role("heading"),
        )
}

fn control_group() -> El {
    col().w_full().gap(design::ROW_GAP)
}

/// `button` sending `event` when pressed.
fn press<S: 'static>(button: El, apply: Apply<S>, event: SiteControlEvent) -> El {
    button.on_press_tx(move |state: &mut S, tx: &mut Tx| apply(state, event, tx))
}

/// The browser's committed origin and connection status, separate from page content.
fn site_footer<S: 'static>(
    theme: &Theme,
    presentation: &SiteControlPresentation,
    apply: Apply<S>,
) -> El {
    let (status, glyph, icon_color) = connection(presentation, theme);
    let origin = origin_label(presentation);
    // Keep the host and port legible in the compact row. The scheme stays in the full
    // accessible label, tooltip, and Security page.
    let authority = origin
        .split_once("://")
        .map_or(origin, |(_, authority)| authority);
    let badge = if presentation.https_scheme {
        "Secure"
    } else {
        "Not secure"
    };
    let chip = row()
        .key("site-security-chip")
        .h_full()
        .grow(1.0)
        .max_w(design::CONNECTION_MAX_WIDTH)
        .min_w(0.0)
        .px(design::INSET)
        .gap(design::ICON_GAP)
        .center_y()
        .radius(design::INNER_RADIUS)
        .fill(theme.overlay_control)
        .hover(theme.hover)
        .press(theme.press)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .label(format!("{origin}, {status}"))
        .help(origin.to_owned())
        .role("button")
        .focusable(true)
        .child(icon(glyph, design::ROW_GLYPH).color(icon_color))
        .child(title_stack(badge, authority, theme));
    let more = header_button(
        MORE_KEY,
        "More site actions",
        &icons::MORE,
        design::OVERFLOW_SIZE,
        theme,
    )
    .radius(design::OVERFLOW_SIZE / 2.0)
    .fill(theme.overlay_control);
    row()
        .key("site-controls-footer")
        .w_full()
        .h(design::FOOTER_HEIGHT)
        .center_y()
        .justify_between()
        .child(press(
            chip,
            apply,
            SiteControlEvent::Page(SiteControlsPage::Security),
        ))
        .child(more.on_press_tx({
            let site = presentation.clone();
            move |state: &mut S, tx: &mut Tx| open_more(tx, &site, apply, state)
        }))
}

/// An icon button for the panel. The panel also runs in the native popover, whose state is not the
/// app's, so it can't take the shared hover highlight, whose handler needs the app's state.
fn header_button(
    key: &str,
    label: &str,
    glyph: &'static elaris_ui::Icon,
    size: f32,
    theme: &Theme,
) -> El {
    controls::icon_button_style(key, label, glyph, size, theme)
        .hover(theme.overlay_control_hover)
        .role("button")
        .focusable(true)
}

/// A subpage's header: a way back, the title and the site, and a way to close the controls.
fn page_header<S: 'static>(theme: &Theme, title: &str, subtitle: &str, apply: Apply<S>) -> El {
    let back = header_button(
        "site-controls-back",
        "Back to site settings",
        &icons::BACK,
        theme::ICON_BUTTON,
        theme,
    );
    let close = header_button(
        "site-controls-close",
        "Close site controls",
        &icons::CLOSE,
        theme::ICON_BUTTON,
        theme,
    );
    row()
        .key("site-controls-header")
        .w_full()
        .h(design::HEADER_HEIGHT)
        .gap(design::ROW_GAP)
        .center_y()
        .child(press(
            back,
            apply,
            SiteControlEvent::Page(SiteControlsPage::Main),
        ))
        .child(title_stack(title, subtitle, theme).px(design::ROW_GAP))
        .child(press(close, apply, SiteControlEvent::Close))
}

/// A subpage: its header, then `body` beneath a separator.
fn subpage<S: 'static>(
    theme: &Theme,
    presentation: &SiteControlPresentation,
    title: &str,
    apply: Apply<S>,
    body: El,
) -> El {
    elaris_ui::col()
        .w_full()
        .gap(0.0)
        .child(page_header(theme, title, origin_label(presentation), apply))
        .child(separator(theme).my(design::SECTION_GAP / 2.0))
        .child(body)
}

fn security_page<S: 'static>(
    theme: &Theme,
    presentation: &SiteControlPresentation,
    apply: Apply<S>,
) -> El {
    let (status, glyph, icon_color) = connection(presentation, theme);
    let description = if presentation.https_scheme {
        "Your information, such as passwords and payment details, is encrypted when sent to this site."
    } else {
        "Avoid sending passwords or payment information to this site."
    };
    let body = row()
        .key("site-security-status")
        .w_full()
        .radius(design::INNER_RADIUS)
        .fill(theme.overlay_control)
        .px(design::INSET)
        .py(design::SECTION_GAP)
        .gap(design::ICON_GAP)
        .items_start()
        .child(icon(glyph, design::ROW_GLYPH).color(icon_color))
        .child(
            elaris_ui::col()
                .grow(1.0)
                .min_w(0.0)
                .gap(design::ROW_GAP * 2.0)
                .child(text(status).font(design::TITLE).color(theme.text))
                .child(
                    text(description)
                        .font(design::SUBTITLE.lh(16.0))
                        .color(theme.text_muted)
                        .wrap()
                        .h(design::EXPLANATION_HEIGHT),
                ),
        );
    subpage(theme, presentation, "Security", apply, body)
}

/// The actions behind the overflow button, in groups the native menu separates.
fn more_groups(site: &SiteControlPresentation) -> Vec<Vec<(String, bool, SiteControlEvent)>> {
    let choice = |label: &str, event| (label.to_owned(), false, event);
    let mut site_actions = Vec::new();
    if !site.private || site.permissions_ready {
        let label = if site.private {
            "Reset private permissions for this site"
        } else {
            "Reset settings for this site"
        };
        site_actions.push(choice(label, SiteControlEvent::Reset));
    }
    if site.url.is_some() {
        site_actions.push(choice("Copy page address", SiteControlEvent::CopyAddress));
    }
    vec![
        vec![choice("Clear Cache", SiteControlEvent::ClearCache)],
        site_actions,
        vec![choice(
            "All Site Settings",
            SiteControlEvent::Action(SiteControlAction::Settings),
        )],
    ]
}

/// The actions on the more page.
fn more_choices(site: &SiteControlPresentation) -> Vec<(String, bool, SiteControlEvent)> {
    more_groups(site).into_iter().flatten().collect()
}

/// Opens the overflow actions as the platform's menu below the overflow button. Where the
/// platform has none, it opens the more page.
fn open_more<S: 'static>(
    tx: &mut Tx,
    site: &SiteControlPresentation,
    apply: Apply<S>,
    state: &mut S,
) {
    if cfg!(test) || !elaris_ui::popup_menu_supported() {
        apply(state, SiteControlEvent::Page(SiteControlsPage::More), tx);
        return;
    }
    let mut menu = PopupMenu::new();
    let mut events = Vec::new();
    for group in more_groups(site)
        .into_iter()
        .filter(|group| !group.is_empty())
    {
        if !events.is_empty() {
            menu = menu.separator();
        }
        for (label, _, event) in group {
            menu = menu.item(PopupItem::new(events.len().to_string(), label));
            events.push(event);
        }
    }
    tx.popup_menu(
        menu,
        MORE_KEY,
        move |state: &mut S, picked: Option<&str>, tx: &mut Tx| {
            let event = picked
                .and_then(|id| id.parse::<usize>().ok())
                .and_then(|index| events.get(index).copied());
            if let Some(event) = event {
                apply(state, event, tx);
            }
        },
    );
}

/// The permissions the main page lists: a private window lists only those it can change.
fn listed_permissions(
    site: &SiteControlPresentation,
) -> impl Iterator<Item = (PermissionKind, PermissionState)> {
    let private = site.private;
    site.permissions
        .into_iter()
        .filter(move |(kind, _)| !private || crate::engine::PRIVATE_PERMISSION_KINDS.contains(kind))
}

/// The height of `page`'s content, inside the popover's padding: what its elements add up to,
/// for a native popover that is given its size.
#[cfg(any(elaris_ui = "macos", test))]
pub(crate) fn height(site: &SiteControlPresentation, page: SiteControlsPage) -> f32 {
    use crate::ui::components::rule::HAIRLINE;

    let rows = |count: usize, row_height: f32| {
        count as f32 * row_height + count.saturating_sub(1) as f32 * design::ROW_GAP
    };
    let extensions = site.extensions.as_ref().map_or(0.0, |buttons| {
        let rows = (buttons.len() + 1).div_ceil(design::EXTENSION_COLUMNS);
        design::SECTION_GAP / 2.0
            + design::CAPTION_HEIGHT
            + rows as f32 * design::EXTENSION_HEIGHT
            + (rows - 1) as f32 * design::ACTION_GAP
    });
    let rule = HAIRLINE + design::SECTION_GAP;
    let subpage = |body: f32| design::HEADER_HEIGHT + rule + body;
    match page {
        SiteControlsPage::Main if site.origin.is_none() => {
            design::ACTION_HEIGHT + extensions + design::SECTION_GAP + design::NOTE_HEIGHT
        }
        SiteControlsPage::Main => {
            let permissions = if site.permissions_ready {
                rows(listed_permissions(site).count(), design::CYCLE_ROW_HEIGHT)
            } else {
                design::NOTE_HEIGHT
            };
            let preferences = rows(if site.private { 1 } else { 2 }, design::CYCLE_ROW_HEIGHT);
            design::ACTION_HEIGHT
                + extensions
                + design::SECTION_GAP / 2.0
                + design::CAPTION_HEIGHT
                + permissions
                + design::SECTION_GAP / 2.0
                + preferences
                + rule
                + design::FOOTER_HEIGHT
        }
        SiteControlsPage::Security => subpage(
            design::SECTION_GAP * 2.0
                + design::TITLE.line_height
                + design::ROW_GAP * 2.0
                + design::EXPLANATION_HEIGHT,
        ),
        SiteControlsPage::Extension(_) => subpage(design::ROW_HEIGHT),
        SiteControlsPage::More => subpage(rows(more_choices(site).len(), design::ROW_HEIGHT)),
    }
}

fn more_page<S: 'static>(
    theme: &Theme,
    presentation: &SiteControlPresentation,
    apply: Apply<S>,
) -> El {
    let actions = more_choices(presentation);
    subpage(
        theme,
        presentation,
        "More",
        apply,
        choices_list(theme, "site-more-action", actions, apply),
    )
}

/// One row for each choice, with a tick beside the selected one.
fn choices_list<S: 'static>(
    theme: &Theme,
    key: &str,
    choices: impl IntoIterator<Item = (String, bool, SiteControlEvent)>,
    apply: Apply<S>,
) -> El {
    elaris_ui::col()
        .w_full()
        .gap(design::ROW_GAP)
        .children(
            choices
                .into_iter()
                .enumerate()
                .map(|(index, (label, selected, event))| {
                    press(
                        choice_row(theme, format!("{key}-{index}"), &label, selected),
                        apply,
                        event,
                    )
                }),
        )
}

fn choice_row(theme: &Theme, key: String, label: &str, selected: bool) -> El {
    let mut choice = row()
        .key(key)
        .w_full()
        .h(design::ROW_HEIGHT)
        .px(design::INSET)
        .center_y()
        .radius(design::INNER_RADIUS)
        .hover(theme.hover)
        .press(theme.press)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .child(
            text(label.to_owned())
                .font(design::ROW_TITLE)
                .color(theme.text)
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .truncate(),
        );
    if selected {
        choice = choice.child(
            elaris_ui::canvas(
                Shape::new()
                    .stroke(icons::TICK.to_vec(), theme::TICK_STROKE, theme.accent)
                    .view_box(theme::ICON, theme::ICON),
            )
            .size(design::ROW_GLYPH, design::ROW_GLYPH),
        );
    }
    choice
}

/// A bold line above a muted one, truncated to the space beside them.
fn title_stack(title: &str, subtitle: &str, theme: &Theme) -> El {
    elaris_ui::col()
        .grow(1.0)
        .min_w(0.0)
        .gap(design::ROW_GAP)
        .child(
            text(title.to_owned())
                .font(design::TITLE)
                .color(theme.text)
                .single_line()
                .truncate(),
        )
        .child(
            text(subtitle.to_owned())
                .font(design::SUBTITLE)
                .color(theme.text_muted)
                .single_line()
                .truncate(),
        )
}

fn note(message: &str, theme: &Theme) -> El {
    text(message.to_owned())
        .w_full()
        .font(type_::BODY.lh(design::NOTE_LINE_HEIGHT))
        .color(theme.text_muted)
        .wrap()
        .px(design::INSET)
        .py(design::SECTION_GAP / 2.0)
        .h(design::NOTE_HEIGHT)
}

fn origin_label(presentation: &SiteControlPresentation) -> &str {
    presentation.origin.as_deref().unwrap_or("This site")
}

fn connection(
    presentation: &SiteControlPresentation,
    theme: &Theme,
) -> (&'static str, &'static elaris_ui::Icon, elaris_ui::Color) {
    if presentation.https_scheme {
        ("Connection is secure", &icons::LOCK, theme.icon)
    } else {
        ("Connection is not secure", &icons::INFO, theme.danger)
    }
}

fn action_tiles<S: 'static>(panel: &Panel, apply: Apply<S>) -> El {
    let Panel {
        done,
        theme,
        reduced,
        ..
    } = *panel;
    let mut actions = row()
        .key("site-control-actions")
        .w_full()
        .gap(design::ACTION_GAP);
    for action in SiteControlAction::ALL {
        let confirmed = done == Some(action);
        let glyph = match action {
            SiteControlAction::CopyUrl => controls::confirm_glyph(
                "site-action-copy",
                &icons::LINK,
                design::ACTION_GLYPH,
                confirmed,
                theme,
                reduced,
            ),
            SiteControlAction::DuplicateTab => {
                icon(&icons::DUPLICATE, design::ACTION_GLYPH).color(theme.text)
            }
            SiteControlAction::Reload => {
                icon(&icons::RELOAD, design::ACTION_GLYPH).color(theme.text)
            }
            SiteControlAction::Settings => {
                icon(&icons::SITE_CONTROLS, design::ACTION_GLYPH).color(theme.text)
            }
        };
        let tile = el()
            .key(format!("site-action-{}", action as usize))
            .grow(1.0)
            .h(design::ACTION_HEIGHT)
            .center()
            .radius(design::INNER_RADIUS)
            .fill(design::action_surface(theme))
            .border(1.0, theme.overlay_border)
            .shadow(
                theme::ACTIVE_SHADOW_Y,
                theme::ACTIVE_SHADOW_BLUR,
                theme.tab_active_shadow,
            )
            .hover(theme.hover)
            .press(theme.press)
            .press_scale(if reduced { 1.0 } else { theme::PRESS_SCALE })
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .label(action.label())
            .help(if confirmed {
                action.confirmation().unwrap_or(action.label())
            } else {
                action.label()
            })
            .help_side(elaris_ui::Side::Right)
            .help_open(confirmed)
            .role("button")
            .focusable(true)
            .child(glyph);
        actions = actions.child(press(tile, apply, SiteControlEvent::Action(action)));
    }
    actions
}

/// Returns the action tiles to their glyphs once their confirmation has shown long enough.
pub(crate) fn settle_site_action(state: &mut AppState, clock: f64) -> bool {
    match state.site_action_done {
        Some((_, until)) if clock >= until => {
            state.site_action_done = None;
            true
        }
        _ => false,
    }
}

/// How a cycling row's glyph and value are coloured.
#[derive(Clone, Copy)]
enum Tone {
    Neutral,
    Accent,
    Danger,
}

/// The item after `current` in `all`, wrapping to the first.
fn next<T: Copy + PartialEq>(all: &[T], current: T) -> T {
    let index = all
        .iter()
        .position(|item| *item == current)
        .map_or(0, |i| i + 1);
    all[index % all.len()]
}

/// A glyph, title and current value. Pressing the row moves the setting to its next value.
fn cycle_row<S: 'static>(
    theme: &Theme,
    key: String,
    glyph: &'static elaris_ui::Icon,
    title: &str,
    (value, tone): (&str, Tone),
    apply: Apply<S>,
    event: SiteControlEvent,
) -> El {
    let glyph_color = match tone {
        Tone::Neutral => theme.icon,
        Tone::Accent => theme.accent,
        Tone::Danger => theme.danger,
    };

    let row = row()
        .key(key)
        .w_full()
        .h(design::CYCLE_ROW_HEIGHT)
        .px(design::INSET / 2.0)
        .gap(design::ICON_GAP)
        .center_y()
        .radius(design::INNER_RADIUS)
        .hover(theme.hover)
        .press(theme.press)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .child(
            el().size(design::ROW_ICON_WELL, design::ROW_ICON_WELL)
                .radius(design::ROW_ICON_WELL / 2.0)
                .fill(theme.overlay_control)
                .center()
                .child(icon(glyph, design::ROW_GLYPH).color(glyph_color)),
        )
        .child(title_stack(title, value, theme))
        .role("button")
        .label(format!("{title}, {value}"))
        .focusable(true);
    press(row, apply, event)
}

fn permission_row<S: 'static>(
    theme: &Theme,
    kind: PermissionKind,
    permission: PermissionState,
    apply: Apply<S>,
) -> El {
    let glyph = match kind {
        PermissionKind::Microphone => &icons::MICROPHONE,
        PermissionKind::Camera => &icons::CAMERA,
        PermissionKind::Location => &icons::LOCATION,
        PermissionKind::Notifications => &icons::NOTIFICATIONS,
    };
    let (label, tone) = match permission {
        PermissionState::Ask => ("Default", Tone::Neutral),
        PermissionState::Allow => ("Allowed", Tone::Accent),
        PermissionState::Block => ("Blocked", Tone::Danger),
    };
    let all = [
        PermissionState::Ask,
        PermissionState::Allow,
        PermissionState::Block,
    ];
    cycle_row(
        theme,
        format!("site-permission-{}", kind.key()),
        glyph,
        kind.label(),
        (label, tone),
        apply,
        SiteControlEvent::Permission(kind, next(&all, permission)),
    )
}

fn autoplay_row<S: 'static>(
    theme: &Theme,
    presentation: &SiteControlPresentation,
    apply: Apply<S>,
) -> El {
    let (label, tone) = match presentation.autoplay {
        None => ("Default".to_owned(), Tone::Neutral),
        Some(AutoplayPolicy::Allow) => ("Allowed".to_owned(), Tone::Accent),
        Some(policy) => (policy.label().to_owned(), Tone::Danger),
    };
    let all = std::iter::once(None)
        .chain(AutoplayPolicy::ALL.map(Some))
        .collect::<Vec<_>>();
    cycle_row(
        theme,
        "site-autoplay".to_owned(),
        &icons::AUTOPLAY,
        "Autoplay",
        (&label, tone),
        apply,
        SiteControlEvent::Autoplay(next(&all, presentation.autoplay)),
    )
}

fn force_dark_row<S: 'static>(
    theme: &Theme,
    presentation: &SiteControlPresentation,
    apply: Apply<S>,
) -> El {
    let (label, tone) = match presentation.force_dark {
        SiteForceDark::FollowGlobal => ("Default", Tone::Neutral),
        SiteForceDark::ForceOn => ("On", Tone::Accent),
        SiteForceDark::ForceOff => ("Off", Tone::Neutral),
    };
    cycle_row(
        theme,
        "site-force-dark".to_owned(),
        &icons::CONTRAST,
        "Force dark mode",
        (label, tone),
        apply,
        SiteControlEvent::ForceDark(next(&SiteForceDark::ALL, presentation.force_dark)),
    )
}

fn separator(theme: &Theme) -> El {
    hairline(theme.overlay_border).key("site-controls-separator")
}

fn extensions<S: 'static>(
    theme: &Theme,
    buttons: &[std::sync::Arc<crate::tab::TabExtensionButton>],
    apply: Apply<S>,
) -> El {
    let tile = |label: &str| {
        el().size(design::EXTENSION_WIDTH, design::EXTENSION_HEIGHT)
            .center()
            .radius(design::INNER_RADIUS)
            .fill(theme.hover)
            .hover(theme.press)
            .press(theme.press)
            .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
            .label(label)
            .help(label)
            .role("button")
            .focusable(true)
    };
    let mut section = col().w_full().gap(0.0).child(section_title(
        "site-extensions-heading",
        "Extensions",
        theme,
    ));
    let mut tiles = row().gap(design::ACTION_GAP);
    for (index, button) in buttons.iter().enumerate() {
        let serial = button.serial;
        let installed = serial == elaris::ladybird::ExtensionButton::INSTALLED;
        let key = if installed {
            format!("extension-installed-{index}")
        } else {
            format!("extension-{serial}")
        };
        let glyph = match &button.icon {
            Some(icon) => el()
                .size(design::ACTION_GLYPH, design::ACTION_GLYPH)
                .pixels(icon),
            None => text(button.name.chars().next().unwrap_or('?').to_string())
                .font(design::TITLE)
                .color(theme.text),
        };
        let item = tile(&button.name).key(key.clone()).child(glyph);
        let item = if installed {
            item
        } else {
            item.on_secondary_press(move |state: &mut S, _, tx| {
                if cfg!(test) || !elaris_ui::popup_menu_supported() {
                    apply(
                        state,
                        SiteControlEvent::Page(SiteControlsPage::Extension(serial)),
                        tx,
                    );
                    return;
                }
                let menu = PopupMenu::new().item(PopupItem::new("remove", "Remove Extension"));
                tx.popup_menu(menu, key.clone(), move |state: &mut S, picked, tx| {
                    if picked == Some("remove") {
                        apply(state, SiteControlEvent::RemoveExtension(serial), tx);
                    }
                });
            })
        };
        tiles = tiles.child(if button.enabled {
            press(item, apply, SiteControlEvent::OpenExtension(serial))
        } else {
            item.opacity(theme.disabled_opacity)
        });
        if (index + 1).is_multiple_of(design::EXTENSION_COLUMNS) {
            section = section.child(tiles);
            tiles = row().gap(design::ACTION_GAP).mt(design::ACTION_GAP);
        }
    }
    section.child(
        tiles.child(press(
            tile("Manage extensions")
                .key("site-extensions-add")
                .child(icon(&icons::PLUS, design::ROW_GLYPH).color(theme.text)),
            apply,
            SiteControlEvent::ManageExtensions,
        )),
    )
}
