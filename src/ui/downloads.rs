// SPDX-License-Identifier: GPL-3.0-only

//! Downloads: a sidebar trigger, a window-wide panel that shares the omnibox's glass surface and
//! lists running transfers above the saved history, and a slim progress strip that stands in for
//! the panel in the sidebar while files arrive.

use std::time::{Duration, SystemTime};

use elaris_ui::tok::{space, type_};
use elaris_ui::{Cx, El, LoopSpec, MotionSource, ScrollSpec, Transition, col, el, icon, row, text};

use crate::app::AppState;
use crate::ui::components::animated_icon;
use crate::ui::components::controls;
use crate::ui::components::hover_highlight;
use crate::ui::theme::{self, Theme};
use elaris_core::downloads::{Download, DownloadId, Status};

/// Whether the toolbar shows its Downloads button, which the idle setting can hide.
pub(crate) fn trigger_visible(state: &AppState) -> bool {
    !state.settings.hide_idle_downloads_button || state.browser.has_session_downloads()
}

/// The Downloads button, with a count of running transfers.
pub(crate) fn trigger(state: &AppState, theme: &Theme) -> El {
    let active = state.browser.active_download_count();
    let reduced = state.reduced_motion();
    let frame =
        controls::icon_button_frame("downloads-button", "Downloads", theme::ICON_BUTTON, theme);
    let mut button = hover_highlight::attach(frame)
        .child(animated_icon::glyph(
            state,
            &animated_icon::DOWNLOAD,
            "downloads-button",
            "downloads-glyph",
            theme::ICON,
            theme.icon,
            reduced,
        ))
        .on_hover_change({
            let icon = animated_icon::hover_change("downloads-button", &animated_icon::DOWNLOAD);
            move |state: &mut AppState, inside, tx| {
                icon(state, inside, tx);
                let shelf = &mut state.downloads_shelf;
                if shelf.button_hovered != inside {
                    shelf.button_hovered = inside;
                    // A moment to cross the gap to the shelf before it hides.
                    shelf.grace_until = (!inside).then(|| tx.clock() + theme::DOWNLOAD_SHELF_GRACE);
                    if !inside {
                        tx.wake_after(Duration::from_secs_f64(theme::DOWNLOAD_SHELF_GRACE));
                    }
                    tx.animated();
                }
            }
        })
        .on_drag(animated_icon::press_change("downloads-button"))
        .on_press_tx(|state: &mut AppState, tx| toggle(state, tx));
    if active > 0 {
        let count = if active > 9 {
            "9+".to_owned()
        } else {
            active.to_string()
        };
        let badge_width = if active > 9 { 18.0 } else { 14.0 };
        button = button.child(
            col()
                .key("downloads-active-count")
                .absolute(theme::ICON_BUTTON - badge_width + 2.0, -2.0)
                .size(badge_width, 14.0)
                .center()
                .radius(7.0)
                .fill(theme.icon)
                .child(text(count).font(type_::LABEL).color(theme.page)),
        );
    }
    button
}

/// Shows or hides the Downloads panel.
pub(crate) fn toggle(state: &mut AppState, tx: &mut elaris_ui::Tx) {
    state.downloads_open = !state.downloads_open;
    if state.downloads_open {
        state.omnibox.close();
        state.downloads_shelf.selected = Some(0);
    }
    tx.animated();
}

fn close(state: &mut AppState, tx: &mut elaris_ui::Tx) {
    state.downloads_open = false;
    tx.focus(super::viewport::focus_key(&state.browser), false);
}

/// The Downloads panel over the window, or `None` while it is closed.
pub(crate) fn view(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    height: f32,
    reduced: bool,
    frontmost: bool,
) -> Option<El> {
    if !state.downloads_open {
        return None;
    }
    let (downloads, active) = state.browser.download_rows(usize::MAX);
    let available = (height - 2.0 * theme::FIELD_PADDING).min(theme::OMNIBOX_MAX_HEIGHT);
    let list_limit = (available - theme::DOWNLOADS_HEADER_HEIGHT - 2.0 * theme::OMNIBOX_PADDING)
        .min(theme::DOWNLOADS_MAX_HEIGHT);
    let native_glass = (!cfg!(target_os = "macos") || frontmost)
        && theme::glass(&state.look())
        && !cx.system_reduced_transparency();
    let panel =
        super::omnibox::surface_with_glass(state, theme, "downloads-panel", reduced, native_glass)
            .modal_tx(true, |state: &mut AppState, tx| close(state, tx))
            .focusable(true)
            .autofocus()
            .on_key(on_key)
            .role("dialog")
            .label("Downloads")
            .diagnostic_animation_source(MotionSource::Downloads)
            .child(header(state, active, theme))
            .child(if downloads.is_empty() {
                empty(state, theme)
            } else {
                list(state, &downloads, active, theme, list_limit, reduced)
            });
    let panel = super::omnibox::host_modal(
        cx,
        native_glass,
        "downloads-panel",
        state.chrome_radius() + theme::OMNIBOX_PADDING,
        panel,
    );
    let scrim = if native_glass {
        super::omnibox::centered_native_glass_scrim("downloads-scrim", theme, panel)
    } else {
        super::omnibox::centered_scrim("downloads-scrim", theme, panel)
    };
    Some(scrim.diagnostic_animation_source(MotionSource::Downloads))
}

fn header(state: &AppState, active: usize, theme: &Theme) -> El {
    let summary = match (active, state.browser.private) {
        (0, true) => Some("Not saved in private windows".to_owned()),
        (0, false) => None,
        (1, _) => Some("1 in progress".to_owned()),
        (count, _) => Some(format!("{count} in progress")),
    };
    row()
        .key("downloads-header")
        .w_full()
        .h(theme::DOWNLOADS_HEADER_HEIGHT)
        .px(theme::ROW_PADDING)
        .gap(theme::ROW_GAP + 4.0)
        .center_y()
        .child(icon(&super::icons::DOWNLOAD, theme::OMNIBOX_SEARCH_ICON).color(theme.icon))
        .child(
            text("Downloads")
                .font(theme::OMNIBOX_INPUT_TEXT)
                .color(theme.text)
                .single_line()
                .grow(1.0),
        )
        .children(summary.map(|summary| {
            text(summary)
                .key("downloads-summary")
                .font(type_::LABEL)
                .color(theme.text_muted)
                .single_line()
                .transition(Transition::opacity())
        }))
}

fn empty(state: &AppState, theme: &Theme) -> El {
    let message = if state.browser.private {
        "Files you download in this private window appear here until it closes."
    } else {
        "Files you download appear here."
    };
    super::components::widgets::message(&super::icons::DOWNLOAD, "No downloads yet", message, theme)
        .key("downloads-empty")
}

/// ↑ and ↓ move the selection as in the omnibox; Return runs the selected row's main action and
/// Delete cancels it or takes it off the list.
fn on_key(state: &mut AppState, event: &elaris_ui::KeyEvent, tx: &mut elaris_ui::Tx) -> bool {
    use elaris_ui::Key;
    let (rows, _) = state.browser.download_rows(usize::MAX);
    let selected = state.downloads_shelf.selected;
    match &event.key {
        Key::Up | Key::Down if !rows.is_empty() => {
            let count = rows.len();
            let next = match (selected, event.key == Key::Up) {
                (None, true) => count - 1,
                (None, false) => 0,
                (Some(index), true) => (index + count - 1) % count,
                (Some(index), false) => (index + 1) % count,
            };
            state.downloads_shelf.selected = Some(next);
            tx.scroll_into_view(format!("download-row-{}", rows[next].id.get()));
            tx.animated();
            true
        }
        Key::Enter => {
            let Some(download) = selected.and_then(|index| rows.get(index)) else {
                return false;
            };
            let id = download.id;
            let _ = match download.status {
                // Opening a file hands off to its app, as choosing an omnibox result does.
                Status::Completed => {
                    let opened = state.browser.open_download(id);
                    close(state, tx);
                    opened
                }
                Status::Paused => state.browser.resume_download(id),
                Status::Failed | Status::Cancelled if !download.private => {
                    state.browser.retry_download(id).map(drop)
                }
                _ => return false,
            };
            true
        }
        Key::Backspace | Key::Delete => {
            let Some(download) = selected.and_then(|index| rows.get(index)) else {
                return false;
            };
            let id = download.id;
            if download.status.is_active() {
                let _ = state.browser.cancel_download(id);
            } else if state.browser.remove_download(id).is_ok() {
                state.downloads_shelf.selected = Some(
                    selected
                        .unwrap_or_default()
                        .min(rows.len().saturating_sub(2)),
                );
                state.toasts.show(tx, "Download removed from list");
            }
            tx.animated();
            true
        }
        _ => false,
    }
}

/// Running transfers first, then the history, newest first. Private windows keep only their
/// session's files, so their history reads as this session.
fn list(
    state: &AppState,
    downloads: &[Download],
    active_count: usize,
    theme: &Theme,
    limit: f32,
    reduced: bool,
) -> El {
    let (active, finished) = downloads.split_at(active_count);
    let history = if state.browser.private {
        "This session"
    } else {
        "History"
    };
    let mut rows = Vec::new();
    let mut index = 0;
    for (label, section) in [("In progress", active), (history, finished)] {
        if section.is_empty() {
            continue;
        }
        rows.push(
            row()
                .key(format!("downloads-section-{label}"))
                .h(theme::OMNIBOX_LABEL_HEIGHT)
                .pl(theme::ROW_PADDING)
                .center_y()
                .transition(theme::overlay_row_transition(
                    reduced,
                    elaris_ui::Side::Bottom,
                ))
                .enter_delay(theme::overlay_row_delay(index, reduced))
                .child(text(label).font(type_::LABEL).color(theme.text_muted)),
        );
        for download in section {
            let row_index = index;
            index += 1;
            rows.push(
                download_row(
                    state,
                    download,
                    theme,
                    reduced,
                    state.downloads_shelf.selected == Some(row_index),
                )
                .on_hover_change(move |state: &mut AppState, inside, tx| {
                    if inside && state.downloads_shelf.selected != Some(row_index) {
                        state.downloads_shelf.selected = Some(row_index);
                        tx.animated();
                    } else {
                        tx.live_only();
                    }
                })
                .transition(theme::overlay_row_transition(
                    reduced,
                    elaris_ui::Side::Bottom,
                ))
                .enter_delay(theme::overlay_row_delay(index, reduced)),
            );
        }
    }
    let rows = col()
        .key("downloads-rows")
        .w_full()
        .gap(theme::TAB_GAP)
        .children(rows);
    col()
        .key("downloads-list")
        .w_full()
        .max_h(limit.max(0.0))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .role("list")
        .label("Downloads")
        .child(rows)
}

/// What keeps the sidebar's recent-downloads shelf on screen.
#[derive(Debug, Default)]
pub(crate) struct Shelf {
    pub(crate) button_hovered: bool,
    hovered: bool,
    /// When the shelf hides after the pointer left the Downloads button without reaching it.
    grace_until: Option<f64>,
    /// The shelf item under the pointer, which shows its controls.
    hovered_item: Option<DownloadId>,
    /// When the shelf hides after the last transfer finished, on the frame clock.
    linger_until: Option<f64>,
    /// The panel's hovered button. Liquid Glass draws the panel from an inert copy that shows no
    /// pointer state, so hover is painted from here instead.
    hovered_button: Option<String>,
    /// The panel row the keyboard or pointer last picked, as the omnibox selects a result.
    selected: Option<usize>,
}

#[cfg(test)]
impl Shelf {
    pub(crate) fn selected_index(&self) -> Option<usize> {
        self.selected
    }
}

/// Paints a button's hover from state so the panel's glass copy shows it too.
fn hoverable(element: El, state: &AppState, key: String, theme: &Theme) -> El {
    let element = if state.downloads_shelf.hovered_button.as_deref() == Some(key.as_str()) {
        element.fill(theme.hover)
    } else {
        element
    };
    element.on_hover_change(move |state: &mut AppState, inside, tx| {
        let slot = &mut state.downloads_shelf.hovered_button;
        if inside {
            *slot = Some(key.clone());
        } else if slot.as_deref() == Some(key.as_str()) {
            *slot = None;
        } else {
            return;
        }
        tx.animated();
    })
}

/// Holds the shelf while transfers run and for a while after the last one ends.
pub(crate) fn settle_shelf(state: &mut AppState, clock: f64, tx: &mut elaris_ui::Tx) -> bool {
    let shelf = &mut state.downloads_shelf;
    let graced = match shelf.grace_until {
        Some(until) if shelf.hovered || clock >= until => {
            shelf.grace_until = None;
            tx.animated();
            true
        }
        _ => false,
    };
    if state.browser.has_unfinished_downloads() {
        if shelf.linger_until.is_none() {
            tx.animated();
        }
        shelf.linger_until = Some(clock + theme::DOWNLOAD_SHELF_LINGER);
        tx.wake_after(Duration::from_secs_f64(theme::DOWNLOAD_SHELF_LINGER));
        return graced;
    }
    match shelf.linger_until {
        Some(until) if clock >= until => {
            shelf.linger_until = None;
            tx.animated();
            true
        }
        _ => graced,
    }
}

/// The sidebar's shelf above its bottom controls: running transfers while they last and a little
/// after, or the latest few while the Downloads button is hovered. Pressing one opens the panel.
pub(crate) fn strip(state: &AppState, theme: &Theme, reduced: bool) -> Option<El> {
    let shelf = &state.downloads_shelf;
    if state.downloads_open
        || !(shelf.button_hovered
            || shelf.hovered
            || shelf.grace_until.is_some()
            || shelf.linger_until.is_some())
    {
        return None;
    }
    let (items, active) = state.browser.download_rows(theme::DOWNLOAD_SHELF_ITEMS);
    let active_more = active.saturating_sub(theme::DOWNLOAD_SHELF_ITEMS);
    if items.is_empty() {
        return None;
    }
    let mut shelf = col()
        .key("downloads-strip")
        .w_full()
        .gap(theme::TAB_GAP)
        .role("list")
        .label("Recent downloads")
        .on_hover_change(|state: &mut AppState, inside, tx| {
            let shelf = &mut state.downloads_shelf;
            if shelf.hovered != inside {
                shelf.hovered = inside;
                if inside {
                    shelf.grace_until = None;
                } else {
                    shelf.hovered_item = None;
                }
                tx.animated();
            }
        })
        .transition(if reduced {
            Transition::none()
        } else {
            Transition::offset(0.0, theme::DOWNLOAD_STRIP_ENTER_OFFSET)
                .combined(Transition::opacity())
        })
        .token_motion(if reduced {
            elaris_ui::Spring::NONE
        } else {
            theme::OMNIBOX_MOTION
        });
    for (index, download) in items.iter().enumerate() {
        shelf = shelf.child(
            shelf_item(state, download, theme, reduced)
                .transition(theme::overlay_row_transition(
                    reduced,
                    elaris_ui::Side::Bottom,
                ))
                .enter_delay(theme::overlay_row_delay(index, reduced)),
        );
    }
    if active_more > 0 {
        let label = format!("{active_more} more downloading");
        shelf = shelf.child(
            row()
                .key("downloads-strip-more")
                .w_full()
                .px(theme::DOWNLOAD_STRIP_PADDING)
                .py(space::S1)
                .radius(state.chrome_radius())
                .hover(theme.hover)
                .press(theme.press)
                .role("button")
                .focusable(true)
                .transition(theme::overlay_row_transition(
                    reduced,
                    elaris_ui::Side::Bottom,
                ))
                .on_press_tx(|state: &mut AppState, tx| toggle(state, tx))
                .child(text(label).font(type_::LABEL).color(theme.text_muted)),
        );
    }
    Some(shelf)
}

fn shelf_item(state: &AppState, download: &Download, theme: &Theme, reduced: bool) -> El {
    let status = status_text(download);
    let id = download.id;
    let hovered = state.downloads_shelf.hovered_item == Some(id);
    let trailing = match (download.status, progress(download)) {
        _ if hovered => None,
        (Status::Paused, _) => Some("Paused".to_owned()),
        (_, Some(progress)) => Some(format!("{:.0}%", progress * 100.0)),
        _ => None,
    };
    let mut details = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(theme::DOWNLOAD_STRIP_GAP / 2.0)
        .child(
            row()
                .w_full()
                .gap(theme::DOWNLOAD_STRIP_GAP)
                .center_y()
                .child(
                    text(download.filename.clone())
                        .font(type_::LABEL)
                        .color(theme.text)
                        .single_line()
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(trailing.map(|trailing| {
                    text(trailing)
                        .font(type_::LABEL)
                        .color(theme.text_muted)
                        .single_line()
                })),
        );
    details = if download.status.is_active() {
        details.child(progress_bar(download, theme, reduced, "downloads-strip"))
    } else {
        details.child(
            text(&status)
                .font(type_::LABEL)
                .color(theme.text_muted)
                .single_line()
                .truncate(),
        )
    };
    row()
        .key(format!("downloads-strip-item-{}", id.get()))
        .w_full()
        .px(theme::DOWNLOAD_STRIP_PADDING)
        .py(space::S1)
        .gap(theme::DOWNLOAD_STRIP_GAP + space::S1)
        .center_y()
        .radius(state.chrome_radius())
        .continuous_corners()
        .hover(theme.hover)
        .press(theme.press)
        .focus_ring(theme::FOCUS_WIDTH, 1.0, theme.focus)
        .focusable(true)
        .role("button")
        .label(format!("{}, {}", download.filename, status))
        .help(if download.status == Status::Completed {
            "Open file"
        } else {
            "Show downloads"
        })
        .on_press_tx(move |state: &mut AppState, tx| {
            if state.browser.open_download(id).is_err() {
                toggle(state, tx);
            }
        })
        .on_hover_change(move |state: &mut AppState, inside, tx| {
            let item = &mut state.downloads_shelf.hovered_item;
            if inside && *item != Some(id) {
                *item = Some(id);
            } else if !inside && *item == Some(id) {
                *item = None;
            } else {
                return;
            }
            tx.animated();
        })
        .child(file_tile(download, theme::DOWNLOAD_STRIP_TILE, theme))
        .child(details)
        .children(hovered.then(|| {
            actions(state, download, theme).transition(if reduced {
                Transition::none()
            } else {
                Transition::scale(theme::OMNIBOX_SCOPE_SCALE).combined(Transition::opacity())
            })
        }))
}

/// A thin track whose fill springs toward the transfer's progress, or sweeps while its size is
/// unknown.
fn progress_bar(download: &Download, theme: &Theme, reduced: bool, scope: &str) -> El {
    let id = download.id.get();
    let fill = match progress(download) {
        Some(progress) => el()
            .key(format!("{scope}-fill-{id}"))
            .h_full()
            .w_frac(progress)
            .radius(theme::DOWNLOAD_PROGRESS_HEIGHT / 2.0)
            .fill(theme.icon)
            .token_motion(if reduced {
                elaris_ui::Spring::NONE
            } else {
                theme::DOWNLOAD_PROGRESS_MOTION
            }),
        None => {
            let fill = el()
                .key(format!("{scope}-indeterminate-{id}"))
                .h_full()
                .w_frac(0.25)
                .radius(theme::DOWNLOAD_PROGRESS_HEIGHT / 2.0)
                .fill(theme.icon);
            if reduced || download.status == Status::Paused {
                fill
            } else {
                fill.looping(LoopSpec::slide(
                    theme::DOWNLOAD_INDETERMINATE_PERIOD,
                    [-1.0, 0.0],
                    [4.0, 0.0],
                ))
            }
        }
    };
    el().key(format!("{scope}-progress-{id}"))
        .w_full()
        .h(theme::DOWNLOAD_PROGRESS_HEIGHT)
        .clip_soft(0.0)
        .radius(theme::DOWNLOAD_PROGRESS_HEIGHT / 2.0)
        .fill(theme.overlay_border)
        .child(fill)
}

/// A rounded tile naming the file's type by its extension.
fn file_tile(download: &Download, size: f32, theme: &Theme) -> El {
    let extension = download
        .filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.chars().take(4).collect::<String>().to_uppercase())
        .filter(|extension| !extension.is_empty())
        .unwrap_or_else(|| "FILE".to_owned());
    col()
        .key(format!("download-icon-{}", download.id.get()))
        .size(size, size)
        .center()
        .radius(theme::MENU_ITEM_RADIUS)
        .continuous_corners()
        .fill(theme.overlay_well)
        .child(text(extension).font(type_::LABEL).color(theme.text_muted))
}

pub(crate) fn download_row(
    state: &AppState,
    download: &Download,
    theme: &Theme,
    reduced: bool,
    selected: bool,
) -> El {
    let file_icon = file_tile(download, theme::DOWNLOAD_TILE, theme);

    let status = status_text(download);
    let mut details = col()
        .key(format!("download-details-{}", download.id.get()))
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S1 / 2.0)
        .child(
            text(download.filename.clone())
                .font(type_::BODY)
                .color(theme.text)
                .single_line()
                .truncate(),
        )
        .child(
            text(&status)
                .font(type_::LABEL)
                .color(theme.text_muted)
                .single_line()
                .truncate(),
        );
    if download.status.is_active() {
        details = details.child(progress_bar(download, theme, reduced, "download"));
    }

    controls::result_row(theme, selected, state.chrome_radius())
        .key(format!("download-row-{}", download.id.get()))
        .h(theme::DOWNLOAD_ROW_HEIGHT)
        .px(theme::ROW_PADDING)
        .gap(theme::ROW_GAP + 4.0)
        .role("listitem")
        .label(format!("{}, {}", download.filename, status))
        .child(file_icon)
        .child(details)
        .child(actions(state, download, theme))
}

fn actions(state: &AppState, download: &Download, theme: &Theme) -> El {
    let mut actions = row()
        .key(format!("download-actions-{}", download.id.get()))
        .gap(2.0);
    match download.status {
        Status::Pending | Status::Downloading | Status::Paused => {
            if download.status == Status::Paused {
                actions = actions.child(action_button(
                    state,
                    download.id,
                    "Resume download",
                    &super::icons::RESUME,
                    theme,
                    |browser, id| browser.resume_download(id),
                ));
            } else if download.can_resume {
                actions = actions.child(action_button(
                    state,
                    download.id,
                    "Pause download",
                    &super::icons::PAUSE,
                    theme,
                    |browser, id| browser.pause_download(id),
                ));
            }
            actions = actions.child(action_button(
                state,
                download.id,
                "Cancel download",
                &super::icons::CLOSE,
                theme,
                |browser, id| browser.cancel_download(id),
            ));
        }
        Status::Completed => {
            actions = actions
                .child(action_button(
                    state,
                    download.id,
                    "Open file",
                    &super::icons::OPEN,
                    theme,
                    |browser, id| browser.open_download(id),
                ))
                .child(action_button(
                    state,
                    download.id,
                    "Reveal in file manager",
                    &super::icons::FOLDER,
                    theme,
                    |browser, id| browser.reveal_download(id),
                ))
                .child(remove_button(state, download.id, theme));
        }
        Status::Failed | Status::Cancelled => {
            if !download.private {
                actions = actions.child(action_button(
                    state,
                    download.id,
                    "Retry download",
                    &super::icons::RELOAD,
                    theme,
                    |browser, id| browser.retry_download(id).map(drop),
                ));
            }
            actions = actions.child(remove_button(state, download.id, theme));
        }
        _ => {}
    }

    actions
}

fn action_button(
    state: &AppState,
    id: DownloadId,
    label: &'static str,
    glyph: &'static elaris_ui::Icon,
    theme: &Theme,
    action: impl Fn(&mut crate::browser::Browser, DownloadId) -> Result<(), crate::browser::Error>
    + 'static,
) -> El {
    let key = format!("download-action-{}-{label}", id.get());
    let button = controls::icon_button_style(&key, label, glyph, theme::DOWNLOAD_ACTION, theme)
        .on_press(move |state: &mut AppState| {
            let _ = action(&mut state.browser, id);
        });
    hoverable(button, state, key, theme)
}

/// Forgets a finished download from the list; the file stays where it is.
fn remove_button(state: &AppState, id: DownloadId, theme: &Theme) -> El {
    let key = format!("download-action-{}-Remove from list", id.get());
    let button = controls::icon_button_style(
        &key,
        "Remove from list",
        &super::icons::CLOSE,
        theme::DOWNLOAD_ACTION,
        theme,
    )
    .on_press_tx(move |state: &mut AppState, tx| {
        if state.browser.remove_download(id).is_ok() {
            state.toasts.show(tx, "Download removed from list");
        }
    });
    hoverable(button, state, key, theme)
}

fn status_text(download: &Download) -> String {
    match download.status {
        Status::Pending => "Starting…".to_owned(),
        Status::Downloading if download.retrying => "Connection lost · retrying…".to_owned(),
        Status::Downloading => match download.total_bytes {
            Some(total) => format!(
                "{} of {}",
                format_bytes(download.bytes_downloaded),
                format_bytes(total)
            ),
            None => format!("{} downloaded", format_bytes(download.bytes_downloaded)),
        },
        Status::Completed => match &download.error {
            Some(error) => error.clone(),
            None => finished(download, &format_bytes(download.bytes_downloaded)),
        },
        Status::Failed => format!(
            "Failed · {}",
            download.error.as_deref().unwrap_or("unknown error")
        ),
        Status::Cancelled => finished(download, "Cancelled"),
        Status::Paused => match download.total_bytes {
            Some(total) => format!(
                "Paused · {} of {}",
                format_bytes(download.bytes_downloaded),
                format_bytes(total)
            ),
            None => format!("Paused · {}", format_bytes(download.bytes_downloaded)),
        },
        _ => "Download status unavailable".to_owned(),
    }
}

/// `lead` followed by how long ago the download started, once it is history.
fn finished(download: &Download, lead: &str) -> String {
    match SystemTime::now().duration_since(download.started_at) {
        Ok(elapsed) => format!("{lead} · {}", ago(elapsed)),
        Err(_) => lead.to_owned(),
    }
}

fn ago(elapsed: Duration) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    match elapsed.as_secs() {
        seconds if seconds < MINUTE => "Just now".to_owned(),
        seconds if seconds < HOUR => format!("{} min ago", seconds / MINUTE),
        seconds if seconds < DAY => format!("{} h ago", seconds / HOUR),
        seconds if seconds < 2 * DAY => "Yesterday".to_owned(),
        seconds => format!("{} days ago", seconds / DAY),
    }
}

fn progress(download: &Download) -> Option<f32> {
    if !download.status.is_active() {
        return None;
    }
    let total = download.total_bytes.filter(|total| *total > 0)?;
    Some((download.bytes_downloaded as f64 / total as f64).clamp(0.0, 1.0) as f32)
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut amount = bytes as f64;
    let mut unit = 0;
    while amount >= 1024.0 && unit < UNITS.len() - 1 {
        amount /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{amount:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::ago;
    use std::time::Duration;

    #[test]
    fn elapsed_time_reads_naturally() {
        assert_eq!(ago(Duration::from_secs(5)), "Just now");
        assert_eq!(ago(Duration::from_secs(5 * 60)), "5 min ago");
        assert_eq!(ago(Duration::from_secs(3 * 3600)), "3 h ago");
        assert_eq!(ago(Duration::from_secs(30 * 3600)), "Yesterday");
        assert_eq!(ago(Duration::from_secs(5 * 86_400)), "5 days ago");
    }
}
