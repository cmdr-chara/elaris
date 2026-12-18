// SPDX-License-Identifier: GPL-3.0-only

use super::icon;
use elaris_ui::Icon;

/// Three blocks and a fourth set at an angle: parts that plug together.
pub(crate) static EXTENSION: Icon = icon(
    "extension",
    r#"<g transform="scale(0.6666667)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="13" width="8" height="8" rx="1.5"/><rect x="13" y="13" width="8" height="8" rx="1.5"/><rect x="3" y="3" width="8" height="8" rx="1.5"/><path d="M17 2.5 21.5 7 17 11.5 12.5 7Z"/></g>"#,
);
