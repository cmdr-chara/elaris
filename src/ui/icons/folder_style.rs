// SPDX-License-Identifier: GPL-3.0-only

//! Icons a user can give a tab folder, from Lunicons on the 24-unit grid.

use super::icon;
use elaris_ui::Icon;
use elaris_session::folder_style::FolderIcon;

/// The artwork for a folder's chosen icon.
pub(crate) fn folder_icon(choice: FolderIcon) -> &'static Icon {
    match choice {
        FolderIcon::Work => &WORK,
        FolderIcon::Code => &CODE,
        FolderIcon::Book => &BOOK,
        FolderIcon::Globe => &GLOBE,
        FolderIcon::Star => &STAR,
        FolderIcon::Heart => &HEART,
        FolderIcon::Music => &MUSIC,
        FolderIcon::Shopping => &SHOPPING,
        FolderIcon::Game => &GAME,
        FolderIcon::School => &SCHOOL,
        FolderIcon::Home => &HOME,
    }
}

static WORK: Icon = icon(
    "folder-work",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6V5a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v1"/><rect x="3" y="6" width="18" height="15" rx="4"/><path d="M3 10C5.3 11.5 7.6 12.5 10 13"/><path d="M21 10C18.7 11.5 16.4 12.5 14 13"/><rect x="10" y="11" width="4" height="4" rx="1.5"/></g>"#,
);

static CODE: Icon = icon(
    "folder-code",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 8L3 12L7 16"/><path d="M17 8L21 12L17 16"/><path d="M13.5 5L10.5 19"/></g>"#,
);

static BOOK: Icon = icon(
    "folder-book",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 6C10.5 4.7 8.4 4 6 4H5A2 2 0 0 0 3 6V16A2 2 0 0 0 5 18H6C8.4 18 10.5 18.7 12 20"/><path d="M12 6C13.5 4.7 15.6 4 18 4H19A2 2 0 0 1 21 6V16A2 2 0 0 1 19 18H18C15.6 18 13.5 18.7 12 20"/><path d="M12 6V20"/></g>"#,
);

static GLOBE: Icon = icon(
    "folder-globe",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3a4 9 0 0 1 0 18a4 9 0 0 1 0-18Z"/><path d="M3 12H21"/></g>"#,
);

static STAR: Icon = icon(
    "folder-star",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13.16 4.82L14.77 8.01A1 1 0 0 0 15.51 8.55L19.04 9.09A1.3 1.3 0 0 1 19.76 11.3L17.22 13.81A1 1 0 0 0 16.93 14.69L17.52 18.21A1.3 1.3 0 0 1 15.64 19.58L12.46 17.94A1 1 0 0 0 11.54 17.94L8.36 19.58A1.3 1.3 0 0 1 6.48 18.21L7.07 14.69A1 1 0 0 0 6.78 13.81L4.24 11.3A1.3 1.3 0 0 1 4.96 9.09L8.49 8.55A1 1 0 0 0 9.23 8.01L10.84 4.82A1.3 1.3 0 0 1 13.16 4.82Z"/></g>"#,
);

static HEART: Icon = icon(
    "folder-heart",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5.67A4.5 4.5 0 1 0 5 11.33L10.62 18.29Q12 20 13.38 18.29L19 11.33A4.5 4.5 0 1 0 12 5.67Z"/></g>"#,
);

static MUSIC: Icon = icon(
    "folder-music",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="7" cy="17" r="2"/><circle cx="17" cy="15" r="2"/><path d="M9 17V7l10-2V15"/></g>"#,
);

static SHOPPING: Icon = icon(
    "folder-shopping",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="8" width="18" height="13" rx="3"/><path d="M8 12V7a4 4 0 0 1 8 0v5"/></g>"#,
);

static GAME: Icon = icon(
    "folder-game",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="6" width="18" height="12" rx="6"/><path d="M9 10V14"/><path d="M7 12H11"/><path d="M15 10h0"/><path d="M15 14h0"/></g>"#,
);

static SCHOOL: Icon = icon(
    "folder-school",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.49 3.27L19.43 7.13A1 1 0 0 1 19.43 8.87L12.49 12.73A1 1 0 0 1 11.51 12.73L4.57 8.87A1 1 0 0 1 4.57 7.13L11.51 3.27A1 1 0 0 1 12.49 3.27Z"/><path d="M7 10.22V15c0 1.66 2.24 3 5 3s5-1.34 5-3V10.22"/><path d="M21 8V14"/><path d="M12 8h0"/></g>"#,
);

static HOME: Icon = icon(
    "folder-home",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 17V11A2 2 0 0 1 4.8 9.4L10.2 5.35A3 3 0 0 1 13.8 5.35L19.2 9.4A2 2 0 0 1 20 11V17A3 3 0 0 1 17 20H7A3 3 0 0 1 4 17Z"/><path d="M12 13V16"/></g>"#,
);
