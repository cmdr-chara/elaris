// SPDX-License-Identifier: GPL-3.0-only

//! Interface icons, one module per icon. Lune SVG paths use a 24-unit grid scaled onto Rune's 16-unit canvas.
//! Add each icon in its own file and register it with the module macro below.

use elaris_ui::Icon;

macro_rules! icon_module {
    ($module:ident, $($name:ident),+ $(,)?) => {
        mod $module;
        pub(crate) use $module::{$($name),+};
    };
}

icon_module!(activity, ACTIVITY);
icon_module!(tab_corner, TAB_CORNER_LEFT, TAB_CORNER_RIGHT);
icon_module!(arrow_down, ARROW_DOWN);
icon_module!(arrow_return, ARROW_RETURN);
icon_module!(autoplay, AUTOPLAY);
icon_module!(back, BACK);
icon_module!(bed, BED);
icon_module!(camera, CAMERA);
icon_module!(chevron_down, CHEVRON_DOWN);
icon_module!(chevron_right, CHEVRON_RIGHT);
icon_module!(chevron_up, CHEVRON_UP);
icon_module!(check, CHECK);
icon_module!(close, CLOSE);
icon_module!(contrast, CONTRAST);
icon_module!(copy, COPY);
icon_module!(download, DOWNLOAD, DOWNLOAD_MOTION);

icon_module!(duplicate, DUPLICATE);
icon_module!(folder, FOLDER, FOLDER_MOTION);
icon_module!(feedback, FEEDBACK);
icon_module!(folder_style, folder_icon);
icon_module!(forward, FORWARD);
icon_module!(gear, SETTINGS);
icon_module!(extension, EXTENSION, PIN, PIN_FILLED);
icon_module!(grip, GRIP);
icon_module!(grid, GRID);
icon_module!(history, HISTORY);
icon_module!(info, INFO);
icon_module!(keyboard, KEYBOARD);
icon_module!(link, LINK);
icon_module!(loading, LOADING);
icon_module!(location, LOCATION);
icon_module!(lock, LOCK);
#[cfg(elaris_ui = "linux")]
mod maximize;
#[cfg(elaris_ui = "linux")]
pub(crate) use maximize::MAXIMIZE;
icon_module!(microphone, MICROPHONE);
icon_module!(minimize, MINIMIZE);
icon_module!(more, MORE);
icon_module!(muted, MUTED);
icon_module!(notifications, NOTIFICATIONS);
icon_module!(open, OPEN);
icon_module!(open_tab, OPEN_TAB);
icon_module!(page, PAGE);
icon_module!(palette, PALETTE);
icon_module!(passkey, PASSKEY);
icon_module!(pause, PAUSE);
icon_module!(playback, PLAY, PAUSE_FILLED, PREVIOUS_TRACK, NEXT_TRACK);
icon_module!(person, PERSON);
icon_module!(plus, PLUS);
icon_module!(reload, RELOAD);
icon_module!(resume, RESUME);
icon_module!(return_back, RETURN);
icon_module!(search, SEARCH);
icon_module!(security_key, SECURITY_KEY);
icon_module!(sidebar, SIDEBAR);
icon_module!(site_controls, SITE_CONTROLS, SHIELD);
#[cfg(not(elaris_ui = "macos"))]
mod site_popover_arrow;
#[cfg(not(elaris_ui = "macos"))]
pub(crate) use site_popover_arrow::SITE_POPOVER_ARROW;
icon_module!(spaces, SPACES, SPACE_PHOTOS);
icon_module!(split_view, SPLIT_VIEW);
icon_module!(star, STAR, STAR_FILLED);
icon_module!(system, SYSTEM);
mod tick;
icon_module!(translate, TRANSLATE);

pub(crate) use tick::TICK;

const fn icon(name: &'static str, body: &'static str) -> Icon {
    Icon {
        name,
        view: 16.0,
        body,
    }
}
