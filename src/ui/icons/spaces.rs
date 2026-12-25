// SPDX-License-Identifier: GPL-3.0-only

use super::icon;
use elaris_ui::Icon;

pub(crate) static SPACE_PHOTOS: Icon = icon(
    "space-photos",
    r#"<g fill="none" stroke="currentColor" stroke-width="1.15" stroke-linejoin="round"><path d="M3.5 11.7Q2.2 12 2 10.7L.9 6.1Q.6 4.6 2.1 4.2L9 2.5Q10.8 2 11.1 4L11.4 5.5"/><rect x="4" y="5.6" width="11" height="8.4" rx="1.6"/></g><g fill="currentColor"><circle cx="8" cy="8.6" r="1.1"/><path d="M4.3 12.7 7 10.4 9 11.9 11.8 9.4 14.8 12.2 14 14H5Z"/></g>"#,
);

pub(crate) static SPACES: Icon = icon(
    "layers",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3 3 8l9 5 9-5-9-5Z"/><path d="m3 13 9 5 9-5"/></g>"#,
);
