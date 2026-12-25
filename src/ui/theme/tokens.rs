// SPDX-License-Identifier: GPL-3.0-only

//! Shared measurements, typography and motion for browser controls.

use elaris_ui::tok::{motion, radius, space};
use elaris_ui::{Anim, Color, Curve, Easing, Side, Spring, SpringPair, Transition};

/// The sidebar left of the page: its width at launch, and the range dragging its edge keeps it
/// in.
pub(crate) const SIDEBAR_WIDTH: f32 = 260.0;
/// The sidebar opens, closes, and glides at its edge on one smooth, bounce-free spring.
pub(crate) const SIDEBAR_PEEK_MOTION: SpringPair = SpringPair::new(SIDEBAR_TOGGLE, SIDEBAR_TOGGLE);
/// Never narrower than the header, whose buttons must all fit.
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = HEADER_MIN_WIDTH;
pub(crate) const SIDEBAR_MAX_WIDTH: f32 = 400.0;
/// How the sidebar slides away and back: quick, smooth and without bounce.
pub(crate) const SIDEBAR_TOGGLE: Spring = Spring::new(0.25, 0.0);
/// The header's narrowest: room for the window controls, the sidebar toggle and the navigation
/// buttons.
pub(crate) const HEADER_MIN_WIDTH: f32 = 220.0;
pub(crate) const SETUP_SIZE: (f32, f32) = (WINDOW_MIN_SIZE.0, 470.0);
pub(crate) const SETUP_EXIT_SECONDS: f32 = 0.94;
/// The spring a chosen browser's logo flies on into the setup transfer stage.
pub(crate) const SETUP_TRANSFER_FLIGHT: Spring = Spring::new(0.5, 0.18);
/// How far a setup control sinks while pressed.
pub(crate) const SETUP_PRESS_SCALE: f32 = 0.97;
/// A setup step's entrance.
pub(crate) const SETUP_STEP_SECONDS: f32 = 0.5;
/// Setup's browser tiles and the import hand-over stage.
pub(crate) const SETUP_CONTENT_WIDTH: f32 = 420.0;
pub(crate) const SETUP_TILE_WIDTH: f32 = 304.0;
pub(crate) const SETUP_TILE_HEIGHT: f32 = 64.0;
pub(crate) const SETUP_TILE_LOGO: f32 = 34.0;
pub(crate) const SETUP_TRANSFER_LOGO: f32 = 84.0;
pub(crate) const SETUP_TRANSFER_GAP: f32 = 150.0;
pub(crate) const SETUP_TRANSFER_DOTS: usize = 7;
/// A new browser window's size.
pub(crate) const WINDOW_SIZE: (f32, f32) = (960.0, 640.0);
/// A mini window opens tall and narrow, like a phone-sized reader, and shrinks to a sliver of one.
pub(crate) const MINI_WINDOW_SIZE: (f32, f32) = (480.0, 640.0);
pub(crate) const MINI_WINDOW_MIN_SIZE: (f32, f32) = (320.0, 240.0);
/// The window's smallest size: the widest sidebar beside a page still worth reading.
pub(crate) const WINDOW_MIN_SIZE: (f32, f32) = (SIDEBAR_MAX_WIDTH + 320.0, 360.0);
/// The invisible strip over the sidebar's edge that drags it.
pub(crate) const RESIZE_HANDLE: f32 = 8.0;
/// How far past its limits the edge can be pulled, however hard.
pub(crate) const RUBBER_BAND_REACH: f32 = 44.0;
/// How the edge springs back once released: quick, with a lively overshoot.
pub(crate) const SIDEBAR_SETTLE: Spring = Spring::new(0.32, 0.42);
pub(crate) const SIDEBAR_PADDING: f32 = space::S2 + space::S1 / 2.0;
/// The docked sidebar's padding on both sides, so the gap between its rows and the window edge
/// and the page matches the page's inset.
pub(crate) const SIDEBAR_PAGE_PADDING: f32 = VIEWPORT_INSET;
pub(crate) const SIDEBAR_GAP: f32 = space::S2;
/// Space above and below a sidebar divider, so the divider sits close to the sections it separates.
pub(crate) const SIDEBAR_DIVIDER_PADDING: f32 = space::S1;
/// The "Clear" button at the end of the regular tabs' divider.
pub(crate) const SIDEBAR_CLEAR_GAP: f32 = space::S1;
pub(crate) const SIDEBAR_CLEAR_ICON: f32 = 12.0;
pub(crate) const TOOLBAR_FIELD_HEIGHT: f32 = FIELD_HEIGHT - 8.0;
pub(crate) const HORIZONTAL_STRIP_HEIGHT: f32 = HEADER_HEIGHT - 4.0;
pub(crate) const HORIZONTAL_FIELD_HEIGHT: f32 = FIELD_HEIGHT - 8.0;
pub(crate) const HORIZONTAL_NAV_HEIGHT: f32 = HORIZONTAL_FIELD_HEIGHT;
pub(crate) const COMPACT_ADDRESS_WIDTH: f32 = 320.0;
pub(crate) const HORIZONTAL_TAB_HEIGHT: f32 = ICON_BUTTON;
pub(crate) const HORIZONTAL_TAB_RADIUS: f32 = radius::SM;
pub(crate) const HORIZONTAL_FIELD_INSET: f32 = (HORIZONTAL_FIELD_HEIGHT - CLOSE_BUTTON) / 2.0;
pub(crate) const HORIZONTAL_CONTROL_RADIUS: f32 = HORIZONTAL_TAB_RADIUS - HORIZONTAL_FIELD_INSET;
pub(crate) const HORIZONTAL_COMPACT_TAB: f32 = HORIZONTAL_TAB_HEIGHT;
pub(crate) const HORIZONTAL_DIVIDER_HEIGHT: f32 = 16.0;
pub(crate) const HORIZONTAL_DIVIDER_SPACE: f32 = 1.0 + TAB_GAP;
pub(crate) const HORIZONTAL_TAB_MIN: f32 = 96.0;
pub(crate) const HORIZONTAL_TAB_MAX: f32 = 200.0;
pub(crate) const HORIZONTAL_EMPTY_SECTION: f32 = space::S2;
pub(crate) const HORIZONTAL_VIEWPORT_INSET: f32 = 4.0;
pub(crate) const HORIZONTAL_VIEWPORT_RADIUS: f32 = ICON_BUTTON_RADIUS;
pub(crate) const COMPACT_TOOLBAR_WIDTH: f32 = 480.0;
pub(crate) const COMPACT_FIELD_HEIGHT: f32 = 34.0;
/// The floating compact toolbar once the page has scrolled down: a small pill with the address.
pub(crate) const COMPACT_PILL_WIDTH: f32 = 148.0;
pub(crate) const COMPACT_PILL_HEIGHT: f32 = 22.0;
/// When scrolling folds the floating toolbar.
pub(crate) const TOOLBAR_SCROLL: crate::tab::ToolbarScroll = crate::tab::ToolbarScroll {
    shrink_after: 24.0,
    return_after: 96.0,
    hold: std::time::Duration::from_millis(400),
};
pub(crate) const COMPACT_TOOLBAR_HEIGHT: f32 = COMPACT_FIELD_HEIGHT + 2.0 * space::S1;
/// The narrowest a toolbar address bar beside the vertical sidebar's header gets.
pub(crate) const TOOLBAR_ADDRESS_MIN: f32 = 160.0;
pub(crate) const COMPACT_BUTTON_RADIUS: f32 = radius::SM;
/// A slightly rounder field keeps the sidebar URL bar concentric with its contents.
pub(crate) const TOOLBAR_FIELD_RADIUS: f32 = radius::LG;
/// The toolbar address bar's suggestions sit this far in from the field they extend, so the rows
/// and the scope chip share a concentric corner: the field's, less this inset.
/// Inset of the editing field's icon and text, which the suggestions' rows line up with. The
/// same as the idle field's, so opening it shifts nothing.
pub(crate) const TOOLBAR_EDIT_PADDING: f32 = ROW_PADDING;
pub(crate) const TOOLBAR_RESULTS_PADDING: f32 = space::S1;
/// Concentric with the editing field's corners: the radius less the gap to what sits inside.
pub(crate) const TOOLBAR_INNER_RADIUS: f32 = TOOLBAR_FIELD_RADIUS - TOOLBAR_RESULTS_PADDING;
pub(crate) const TOOLBAR_CHIP_RADIUS: f32 =
    TOOLBAR_FIELD_RADIUS - (TOOLBAR_FIELD_HEIGHT - CLOSE_BUTTON) / 2.0;
/// A small close control for rows that are tighter than a sidebar tab.
pub(crate) const COMPACT_CLOSE_BUTTON: f32 = 18.0;
pub(crate) const COMPACT_CLOSE_ICON: f32 = 12.0;
pub(crate) const BOOKMARKS_MENU_WIDTH: f32 = 240.0;
pub(crate) const BOOKMARKS_BAR_MENU_WIDTH: f32 = 336.0;
pub(crate) const BOOKMARKS_BAR_HEIGHT: f32 = 24.0;
pub(crate) const BOOKMARKS_BAR_ITEM_MAX: f32 = 168.0;
/// The bookmark editor's fields and the space around its body.
pub(crate) const BOOKMARK_EDITOR_WIDTH: f32 = 290.0;
pub(crate) const BOOKMARK_EDITOR_FIELD_HEIGHT: f32 = 30.0;
pub(crate) const BOOKMARK_EDITOR_BODY_TOP_PADDING: f32 = space::S2;
pub(crate) const BOOKMARK_EDITOR_BODY_BOTTOM_PADDING: f32 = space::S2;
/// The downloads panel, which shares the omnibox's surface: its tallest list, each row and the
/// pieces in it, and how progress moves.
pub(crate) const DOWNLOADS_MAX_HEIGHT: f32 = 460.0;
/// The panel header has no search button, so the icon keeps the same inset from the top as from the left.
pub(crate) const DOWNLOADS_HEADER_HEIGHT: f32 = OMNIBOX_SEARCH_ICON + 2.0 * ROW_PADDING;
pub(crate) const DOWNLOAD_ROW_HEIGHT: f32 = 60.0;
pub(crate) const DOWNLOAD_TILE: f32 = 32.0;
pub(crate) const DOWNLOAD_EXTENSION: elaris_ui::TextStyle = elaris_ui::TextStyle::new(10.0, 600.0);
pub(crate) const DOWNLOAD_ACTION: f32 = 26.0;
pub(crate) const DOWNLOAD_PROGRESS_HEIGHT: f32 = 3.0;
pub(crate) const DOWNLOAD_PROGRESS_MOTION: Spring = Spring::new(0.4, 0.0);

/// The page-load bar inside the address field: its line, glows, gradients, and motion.
pub(crate) const LOADING_LINE_HEIGHT: f32 = 1.5;
pub(crate) const LOADING_GLOW_RADIUS: [f32; 2] = [36.0, 16.0];
pub(crate) const LOADING_GLOW_ALPHA: f32 = 0.25;

/// Fills and outlines of the sidebar's update button, by how much it asks for attention.
pub(crate) const UPDATE_FILL_ALPHA: f32 = 0.12;
pub(crate) const UPDATE_AVAILABLE_BORDER_ALPHA: f32 = 0.8;
pub(crate) const UPDATE_IDLE_BORDER_ALPHA: f32 = 0.3;
pub(crate) const UPDATE_FAILED_BORDER_ALPHA: f32 = 0.6;

pub(crate) const LOADING_CORE_RADIUS: [f32; 2] = [15.0, 7.0];
pub(crate) const LOADING_CORE_ALPHA: f32 = 0.38;
/// The light the line casts up the field, as shadows of a strip this tall: how far above it each
/// lies, its blur (twice the deviation) and its alpha. The first two are the accent's, the last,
/// over them, the tip's. The strip is whole pixels tall at every quarter scale, so rounding it to
/// pixels never makes it brighter or dimmer.
pub(crate) const LOADING_TRAIL_HEIGHT: f32 = 4.0;
pub(crate) const LOADING_TRAIL: [(f32, f32, f32); 3] =
    [(6.25, 7.5, 0.16), (1.25, 5.75, 0.24), (-1.25, 6.0, 0.18)];
pub(crate) const LOADING_TIP_FADE: f32 = 10.0;
/// The reflection's height above the field's bottom edge, its strongest alpha and its deviation.
pub(crate) const LOADING_REFLECTION_ABOVE: f32 = 4.0;
pub(crate) const LOADING_REFLECTION_ALPHA: f32 = 0.037;
pub(crate) const LOADING_REFLECTION_BLUR: f32 = 1.5;
pub(crate) const LOADING_TAIL_ALPHA: f32 = 0.65;
pub(crate) const LOADING_TIP_START: f32 = 0.85;
pub(crate) const LOADING_TIP_WHITE: f32 = 0.6;
/// How the bar creeps toward the next milestone: long and evenly decelerating, so it keeps
/// gliding instead of jumping and then idling.
pub(crate) const LOADING_CREEP: Anim =
    Anim::new(Curve::tween(1.6, Easing::cubic(0.3, 0.3, 0.4, 1.0)));
/// How the bar runs out to the end once the page is done: quick, easing out.
pub(crate) const LOADING_FINISH: Anim = Anim::new(Curve::tween(0.3, Easing::EASE_OUT));
pub(crate) const LOADING_SWEEP_WIDTH: f32 = 0.25;
/// The pulse's strongest alpha and its deviation.
pub(crate) const LOADING_SWEEP_ALPHA: f32 = 0.085;
pub(crate) const LOADING_SWEEP_BLUR: f32 = 4.0;
/// Seconds for one left-to-right sweep and glow pulse.
pub(crate) const LOADING_SWEEP_PERIOD: f64 = 1.2;
/// Period for ambient glow pulses elsewhere in the browser chrome.
pub(crate) const LOADING_PULSE_PERIOD: f64 = 2.2;
/// Minimum opacity for periodic chrome glows.
pub(crate) const LOADING_PULSE_LOW: f32 = 0.65;
pub(crate) const LOADING_FADE: Anim = Anim::new(Curve::tween(0.45, Easing::EASE_OUT));
/// Seconds before the bar fades: the finish run plus a short hold at full width.
pub(crate) const LOADING_FADE_DELAY: f32 = 0.45;
/// Seconds for the indeterminate bar to sweep across once.
pub(crate) const DOWNLOAD_INDETERMINATE_PERIOD: f64 = 1.2;
/// The sidebar strip that shows a running download while the panel is closed.
pub(crate) const DOWNLOAD_STRIP_PADDING: f32 = space::S2;
pub(crate) const DOWNLOAD_STRIP_GAP: f32 = space::S1;
pub(crate) const DOWNLOAD_STRIP_TILE: f32 = 28.0;
pub(crate) const DOWNLOAD_STRIP_ENTER_OFFSET: f32 = 8.0;
/// How long the shelf stays after the last transfer finishes, and how many items it shows.
pub(crate) const DOWNLOAD_SHELF_LINGER: f64 = 30.0;
pub(crate) const DOWNLOAD_SHELF_ITEMS: usize = 2;
/// Seconds the hover-shown shelf waits for the pointer after it leaves the Downloads button.
pub(crate) const DOWNLOAD_SHELF_GRACE: f64 = 0.35;
/// The least room between a menu row's label and the shortcut at its trailing edge.
pub(crate) const MENU_SHORTCUT_GAP: f32 = space::S6;
/// How far each level of the bookmarks page's folder tree sits in.
pub(crate) const BOOKMARKS_TREE_INDENT: f32 = space::S3;
pub(crate) const SPLIT_MARKER_THICKNESS: f32 = 2.0;
pub(crate) const HEADER_HEIGHT: f32 = 38.0;
/// The window-edge target that floats a collapsed sidebar over the page.
pub(crate) const SIDEBAR_HOT_ZONE: f32 = 6.0;
/// Seconds a floating sidebar stays after the pointer leaves it, so a slip off its edge keeps it.
pub(crate) const SIDEBAR_PEEK_KEEP: f64 = 0.15;
/// The top-edge target that reveals the Linux toolbar while it is hidden.
#[cfg(elaris_ui = "linux")]
pub(crate) const TITLEBAR_HOT_ZONE: f32 = 10.0;
/// The Linux toolbar and the content beneath it settle with a short, quiet spring.
#[cfg(elaris_ui = "linux")]
pub(crate) const TITLEBAR_REVEAL: Spring = Spring::new(0.28, 0.0);
/// The native window controls' diameter and the distance between their leading edges. macOS 26
/// draws them larger and wider apart than earlier releases, so the sidebar's placeholder circles
/// and the controls' position follow what the running system draws.
#[derive(Clone, Copy)]
pub(crate) struct TrafficLights {
    pub(crate) size: f32,
    /// Only the macOS layout spaces placeholder circles by it; the Linux layout draws none.
    #[cfg_attr(elaris_ui = "linux", allow(dead_code))]
    pub(crate) pitch: f32,
}

impl TrafficLights {
    pub(crate) fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            crate::platform::macos::titlebar::traffic_lights()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self {
                size: elaris_ui::Chrome::TRAFFIC_LIGHT,
                pitch: elaris_ui::Chrome::TRAFFIC_PITCH,
            }
        }
    }

    /// The gap between neighbouring controls.
    #[cfg(not(elaris_ui = "linux"))]
    pub(crate) fn gap(self) -> f32 {
        self.pitch - self.size
    }

    /// From the leading edge of the close button to the trailing edge of the zoom button.
    #[cfg(not(elaris_ui = "linux"))]
    pub(crate) fn width(self) -> f32 {
        2.0 * self.pitch + self.size
    }
}

/// Where the window controls sit: centred in the header, as far in from the side as from the top.
pub(crate) fn traffic_lights_origin() -> (f32, f32) {
    let inset = (HEADER_HEIGHT - TrafficLights::current().size) / 2.0;
    (inset, inset)
}

#[cfg(elaris_ui = "macos")]
pub(crate) fn native_titlebar(height: f32, inset: f32) -> elaris_ui::Titlebar {
    elaris_ui::Titlebar::new(height).traffic_lights(
        traffic_lights_origin().0 + inset,
        (height - TrafficLights::current().size) / 2.0 + inset,
    )
}

/// Square icon buttons: back, forward, reload, and each tab's close button.
pub(crate) const ICON_BUTTON: f32 = 28.0;
pub(crate) const ICON_BUTTON_RADIUS: f32 = radius::MD;
pub(crate) const LOADING_PERIOD: f64 = 1.0;
pub(crate) const ICON: f32 = 16.0;
/// How visible a sleeping tab is in the tab list.
pub(crate) const ASLEEP_OPACITY: f32 = 0.9;
/// The bed beside a tab preview's Memory Saver status.
pub(crate) const PREVIEW_STATUS_ICON: f32 = 12.0;
pub(crate) const CLOSE_BUTTON: f32 = 24.0;
/// How far in from a sidebar row's edge an icon button sits, so its icon lands on the icon column
/// the rows' icons share: a row pads its icon by `ROW_PADDING`, a button by its own margin.
pub(crate) const ICON_BUTTON_INSET: f32 = ROW_PADDING - (ICON_BUTTON - ICON) / 2.0;
/// The speaker button beside a tab's icon while the tab plays sound or is muted, and its glyph.
pub(crate) const AUDIO_BUTTON: f32 = 20.0;
pub(crate) const AUDIO_ICON: f32 = 14.0;
pub(crate) const AUDIO_GAP: f32 = space::S1;
pub(crate) const PLAYER_ARTIST: elaris_ui::TextStyle = elaris_ui::TextStyle::new(11.0, 400.0);
pub(crate) const PLAYER_TRACK_HEIGHT: f32 = space::S1 / 2.0;
/// The space between the navigation buttons, and between them and the sidebar toggle while the
/// sidebar is hidden.
pub(crate) const NAV_GAP: f32 = space::S1;
pub(crate) const HEADER_GROUP_GAP: f32 = space::S3;

/// How far buttons and rows shrink while pressed, springing back on release.
pub(crate) const PRESS_SCALE: f32 = 0.97;
/// How long the copy-link button shows its tick, in seconds.
pub(crate) const COPY_LINK_CONFIRM: f64 = 1.5;
pub(crate) const TICK_STROKE: f32 = 1.5;

/// The round back/forward indicator a history swipe slides in from the page's edge.
pub(crate) const SWIPE_INDICATOR: f32 = 56.0;
pub(crate) const SWIPE_INDICATOR_ICON: f32 = 24.0;
/// Height of the page's bottom strip where the hovered-link bubble moves out from under the pointer.
pub(crate) const HOVERED_LINK_DODGE_HEIGHT: f32 = 48.0;
/// How far in from the edge it rests once the swipe is armed.
pub(crate) const SWIPE_INDICATOR_INSET: f32 = space::S6;
/// How much further it stretches, at most, as the fingers pull on past the commit distance.
pub(crate) const SWIPE_INDICATOR_STRETCH: f32 = 28.0;
/// How visible it is as the swipe starts, before it grows to full opacity.
pub(crate) const SWIPE_INDICATOR_MIN_OPACITY: f32 = 0.35;
/// Its scale as the swipe starts and just before arming; it pops to full size when releasing
/// will navigate.
pub(crate) const SWIPE_INDICATOR_START_SCALE: f32 = 0.7;
pub(crate) const SWIPE_INDICATOR_REST_SCALE: f32 = 0.88;
/// The ring that fills around it as the swipe nears the commit distance.
pub(crate) const SWIPE_INDICATOR_RING: f32 = 2.5;
/// The pop as it arms or disarms, and the accent that fills it.
pub(crate) const SWIPE_INDICATOR_POP: Spring = Spring::new(0.3, 0.35);
pub(crate) const SWIPE_INDICATOR_FILL: Anim = Anim::new(Curve::tween(0.14, Easing::EASE_OUT));
/// How far a committed swipe carries it on into the page as it fades.
pub(crate) const SWIPE_INDICATOR_CARRY: f32 = space::S6;
/// A release: carrying on into the page, or back out past the edge.
pub(crate) const SWIPE_INDICATOR_COMMIT: Spring = Spring::new(0.32, 0.0);
pub(crate) const SWIPE_INDICATOR_CANCEL: Spring = Spring::new(0.26, 0.0);
/// The accent light along the edge the swipe pulls from: its reach into the page, its reach up
/// and down the edge, and its peak alpha.
pub(crate) const SWIPE_GLOW_WIDTH: f32 = 120.0;
pub(crate) const SWIPE_GLOW_HEIGHT: f32 = 280.0;
pub(crate) const SWIPE_GLOW_ALPHA: f32 = 0.28;
/// The share of that light it has just before arming.
pub(crate) const SWIPE_GLOW_REST: f32 = 0.55;

pub(in crate::ui) const HOVER_ENTER: Anim = Anim::new(Curve::tween(0.08, Easing::EASE_OUT));
pub(in crate::ui) const HOVER_EXIT: Anim = Anim::new(Curve::tween(0.15, Easing::EASE_OUT));
/// The scale a swapped-out glyph shrinks to (and a swapped-in one grows from).
pub(crate) const GLYPH_MORPH_SCALE: f32 = 0.6;
/// The blur, in points, a swapped-out glyph dissolves into.
pub(crate) const GLYPH_MORPH_BLUR: f32 = 2.0;
/// The incoming glyph pops in with a slight overshoot; the outgoing one leaves quickly.
pub(crate) const GLYPH_MORPH_MOTION: SpringPair =
    SpringPair::new(Spring::new(0.3, 0.35), Spring::new(0.15, 0.0));

/// One glyph replacing another in place: it shrinks, blurs and fades out as its successor
/// pops up and sharpens in.
pub(crate) fn glyph_morph(reduced_motion: bool) -> Transition {
    if reduced_motion {
        return Transition::none();
    }
    Transition::scale(GLYPH_MORPH_SCALE)
        .combined(Transition::blur(GLYPH_MORPH_BLUR))
        .springs(GLYPH_MORPH_MOTION)
        .allow_small_scale()
}

/// Compact overlays settle into place on entry and fade in place on dismissal.
pub(in crate::ui) fn overlay_reveal(reduced_motion: bool) -> Transition {
    const ENTER_OFFSET: f32 = -4.0;
    const PRESENCE: SpringPair = SpringPair::new(Spring::new(0.25, 0.0), Spring::new(0.15, 0.0));

    if reduced_motion {
        return Transition::none();
    }

    Transition::asymmetric(
        Transition::offset(0.0, ENTER_OFFSET).combined(Transition::opacity()),
        Transition::opacity(),
    )
    .springs(PRESENCE)
}

/// Headings for native pages. Compact labels and body copy use Rune’s type scale.
pub(crate) const PAGE_TITLE: elaris_ui::TextStyle = elaris_ui::TextStyle::new(26.0, 600.0).lh(32.0);
/// Headings above each grouped surface on a native page.
pub(crate) const PAGE_SECTION_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(14.0, 600.0).lh(19.0);
/// How far a native page's content sits from the top, and the gap under each section heading.
pub(crate) const PAGE_TOP_PADDING: f32 = space::S6;
pub(crate) const PAGE_SECTION_TITLE_GAP: f32 = space::S2;
/// Headings that open a category of sections, such as a group of Settings.
pub(crate) const PAGE_CATEGORY_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(20.0, 600.0).lh(26.0);
/// The title of a single row inside a grouped surface.
pub(crate) const PAGE_ROW_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(14.0, 500.0).lh(19.0);
/// The rounded surface that groups a native page's rows.
pub(crate) const PAGE_GROUP_RADIUS: f32 = radius::LG;
pub(crate) const PAGE_GROUP_PADDING: f32 = space::S3 + space::S1 / 2.0;
/// Native page column width, and the pane width below which rows stack.
pub(crate) const PAGE_CONTENT_WIDTH: f32 = 760.0;
/// The measure of prose pages, narrower than lists so lines stay comfortable to read.
pub(crate) const PAGE_READING_WIDTH: f32 = 640.0;
pub(crate) const PAGE_MIN_WIDTH: f32 =
    PAGE_CONTROL_WIDTH + 2.0 * (PAGE_GROUP_PADDING + PAGE_SECTION_GAP);
pub(crate) const PAGE_LIST_MIN_WIDTH: f32 = 176.0;
pub(crate) const LIST_OVERSCAN: f32 = 1.0;
pub(crate) const LIST_REMOUNT_EDGE: f32 = 0.4;
pub(crate) const PAGE_COMPACT_BREAKPOINT: f32 = 560.0;
/// The least height a native page's list keeps, so a short pane scrolls the header away instead of hiding the list.
pub(crate) const PAGE_MIN_LIST_HEIGHT: f32 = 120.0;
pub(crate) const PAGE_HEADER_ICON: f32 = 32.0;
/// The message a tab shows when its page crashed.
pub(crate) const CRASH_PAGE_WIDTH: f32 = 420.0;
/// Space between sections, and the larger space between categories (twice as wide, so each
/// category reads as one group).
pub(crate) const PAGE_SECTION_GAP: f32 = space::S6 + space::S1;
pub(crate) const DIALOG_INSET: f32 = space::S3 + space::S2;
pub(crate) const DIALOG_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(17.0, 600.0).lh(20.0);

/// Width of confirmation and notice dialogs on internal pages.
pub(crate) const PAGE_DIALOG_WIDTH: f32 = 400.0;
pub(crate) const PAGE_CATEGORY_GAP: f32 = PAGE_SECTION_GAP * 2.0;
/// Vertical padding of a grouped row, the gap between its copy and control, and the copy's
/// line gap.
pub(crate) const PAGE_ROW_PADDING: f32 = space::S3;
pub(crate) const PAGE_ROW_MIN_HEIGHT: f32 = 48.0;
pub(crate) const PAGE_ROW_GAP: f32 = space::S3 + space::S1;
pub(crate) const PAGE_ROW_COPY_GAP: f32 = space::S1;
/// Side navigation on pages with categories: its width, row height and inner padding, and the
/// pane width below which it folds into a horizontal row under the title.
pub(crate) const PAGE_NAV_WIDTH: f32 = 196.0;
/// Settings' sidebar, which carries the search field as well as the categories.
pub(crate) const SETTINGS_SIDEBAR_WIDTH: f32 = 224.0;
pub(crate) const PAGE_NAV_ROW_HEIGHT: f32 = 32.0;
pub(crate) const PAGE_NAV_ROW_PADDING: f32 = space::S2;
pub(crate) const PAGE_NAV_BREAKPOINT: f32 = 760.0;
/// Inset between the navigation container and its selected-category highlight.
pub(crate) const PAGE_NAV_INSET: f32 = space::S1;
/// Space between navigation items.
pub(crate) const PAGE_NAV_GAP: f32 = space::S1;
/// The border that marks the chosen visual option.
pub(crate) const SELECTED_BORDER: f32 = 2.0;
/// Settings search: how long a result's row stays highlighted, and the accent's strength there.
pub(crate) const SETTINGS_HIGHLIGHT_SECONDS: f64 = 1.6;
pub(crate) const PAGE_HIGHLIGHT_ALPHA: f32 = 0.16;
/// Shared press-ripple timing, scale and opacity for interactables that opt into the effect.
pub(crate) const PRESS_RIPPLE_SECONDS: f64 = 0.42;
pub(crate) const PRESS_RIPPLE_EXPAND_SECONDS: f64 = 0.28;
pub(crate) const PRESS_RIPPLE_FADE_START_SECONDS: f64 = 0.12;
pub(crate) const PRESS_RIPPLE_ALPHA: f32 = 0.12;
pub(crate) const PRESS_RIPPLE_START_SCALE: f32 = 0.08;
/// Width shared by field-style controls (selects, segmented controls, sliders) in page rows.
pub(crate) const PAGE_CONTROL_WIDTH: f32 = 220.0;
/// Task Manager rows, and the width of each figure column after the name.
pub(crate) const TASK_MANAGER_ROW_HEIGHT: f32 = 36.0;
pub(crate) const TASK_MANAGER_NOTE_MIN_WIDTH: f32 = 96.0;
pub(crate) const TASK_MANAGER_METRIC_WIDTH: f32 = 84.0;
pub(crate) const TASK_MANAGER_PID_WIDTH: f32 = 64.0;
/// How far a site's processes sit inside its row.
pub(crate) const TASK_MANAGER_INDENT: f32 = space::S6;

/// The address field.
pub(crate) const FOCUS_WIDTH: f32 = 2.0;
pub(crate) const FIELD_HEIGHT: f32 = 36.0;
pub(crate) const ACTION_HEIGHT: f32 = FIELD_HEIGHT - space::S1;
pub(crate) const FIELD_PADDING: f32 = space::S3;
pub(crate) const FIELD_RADIUS: f32 = radius::MD;
/// The keys a shortcut shows in Settings, wide enough for "Ctrl+Shift+Alt+X".
pub(crate) const SHORTCUT_FIELD_WIDTH: f32 = 136.0;
/// The height and least width of one keycap in a shortcut.
pub(crate) const KEYCAP_SIZE: f32 = 20.0;
/// As tall as the buttons beside it, so a list of shortcuts stays compact.
pub(crate) const SHORTCUT_FIELD_HEIGHT: f32 = FIELD_HEIGHT - 8.0;

/// The floating search palette and its compact result rows.
pub(crate) const OMNIBOX_WIDTH: f32 = 680.0;
pub(crate) const OMNIBOX_MAX_HEIGHT: f32 = 500.0;
/// Gap above the omnibox panel, which is anchored to the top of the window.
pub(crate) const OMNIBOX_TOP_OFFSET: f32 = 150.0;
pub(crate) const OMNIBOX_MOTION: Spring = Spring::new(0.24, 0.0);
/// Retains a small outside-dismissal cue without darkening a native glass panel's backdrop.
pub(crate) const NATIVE_GLASS_SCRIM_FACTOR: f32 = 0.25;
pub(crate) const OMNIBOX_LABEL_HEIGHT: f32 = 22.0;
/// The gap between the panel's edge and the rows inside it.
pub(crate) const OMNIBOX_PADDING: f32 = space::S1 + space::S1 / 2.0;
/// Tall enough for the search button with an even inset above and below it.
pub(crate) const OMNIBOX_INPUT_HEIGHT: f32 = 64.0;
pub(crate) const OMNIBOX_COMPACT_INPUT_HEIGHT: f32 = 48.0;
pub(crate) const OMNIBOX_ROW_HEIGHT: f32 = 46.0;
pub(crate) const OMNIBOX_ROW_GAP: f32 = 4.0;
pub(crate) const OMNIBOX_GLASS_TINT: f32 = 0.16;
pub(crate) const OMNIBOX_GLYPH_WIDTH: f32 = space::S3 + space::S2;
pub(crate) const OMNIBOX_INPUT_TEXT: elaris_ui::TextStyle = elaris_ui::TextStyle::new(18.0, 400.0);
pub(crate) const OMNIBOX_BORDER_WIDTH: f32 = 1.0;
/// The ring around the toolbar field while it is being edited with no suggestions below.
pub(crate) const OMNIBOX_FOCUS_BORDER_WIDTH: f32 = 2.0;
pub(crate) const OMNIBOX_SHADOW_Y: f32 = 10.0;
pub(crate) const OMNIBOX_SHADOW_BLUR: f32 = 22.0;
/// How strongly the omnibox frosts the interface behind it where there's no Liquid Glass, and
/// how much of its tint shows over that.
pub(crate) const OMNIBOX_BACKDROP_BLUR: f32 = 24.0;
pub(crate) const OMNIBOX_SEARCH_ICON: f32 = 16.0;
pub(crate) const OMNIBOX_SEARCH_BUTTON_HEIGHT: f32 = 28.0;
pub(crate) const OMNIBOX_SEARCH_BUTTON_PADDING: f32 = 6.0;
pub(crate) const OMNIBOX_SEARCH_BUTTON_GAP: f32 = 4.0;
/// A long search engine name is cut off here, leaving room for the query.
pub(crate) const OMNIBOX_CHIP_TEXT_MAX: f32 = 160.0;
const OVERLAY_ROW_OFFSET: f32 = 2.0;
/// Keep the last row responsive even for long menus and download lists.
pub(crate) const OVERLAY_ROW_STAGGER: f32 = 0.004;
pub(crate) const OVERLAY_ROW_MAX_DELAY: f32 = 0.02;

pub(crate) fn overlay_row_delay(index: usize, reduced: bool) -> f32 {
    if reduced {
        0.0
    } else {
        (index as f32 * OVERLAY_ROW_STAGGER).min(OVERLAY_ROW_MAX_DELAY)
    }
}

/// Rows fade in from the trigger edge after the panel; they keep their place under reduced motion.
pub(crate) fn overlay_row_transition(reduced: bool, side: Side) -> Transition {
    if reduced {
        Transition::none()
    } else {
        let (x, y) = match side {
            Side::Bottom => (0.0, -OVERLAY_ROW_OFFSET),
            Side::Top => (0.0, OVERLAY_ROW_OFFSET),
            Side::Left => (OVERLAY_ROW_OFFSET, 0.0),
            Side::Right => (-OVERLAY_ROW_OFFSET, 0.0),
        };
        Transition::asymmetric(
            Transition::offset(x, y).combined(Transition::opacity()),
            Transition::opacity(),
        )
    }
}

/// The scope chip's scale as it swaps with the search engine picker.
pub(crate) const OMNIBOX_SCOPE_SCALE: f32 = 0.92;

pub(crate) const CUSTOMIZE_WIDTH: f32 = 248.0;
pub(crate) const CUSTOMIZE_PADDING: f32 = space::S3 + space::S1;
pub(crate) const SETTINGS_OPTION_GAP: f32 = space::S2;
/// Between a slider and the label row under it.
pub(crate) const CUSTOMIZE_LABEL_GAP: f32 = space::S1 + space::S1 / 2.0;
pub(crate) const CUSTOMIZE_LABEL_HEIGHT: f32 = 16.0;
pub(crate) const CUSTOMIZE_TRACK_HEIGHT: f32 = 10.0;
pub(crate) const CUSTOMIZE_THUMB: f32 = 20.0;
pub(crate) const CUSTOMIZE_THUMB_RING: f32 = 2.5;
/// The thumb's ring, and its shadow, which lift it off any colour it sits on.
pub(crate) const CUSTOMIZE_THUMB_RING_COLOR: Color = Color::WHITE;
pub(crate) const CUSTOMIZE_THUMB_SHADOW_ALPHA: f32 = 0.35;
pub(crate) const CUSTOMIZE_THUMB_SHADOW_BLUR: f32 = 3.0;
/// How far an arrow key moves a slider, and with Shift.
pub(crate) const CUSTOMIZE_STEP: f32 = 0.01;
pub(crate) const CUSTOMIZE_BIG_STEP: f32 = 0.1;
/// The gap between the popover and what it points at, where Rune draws it.
#[cfg(not(elaris_ui = "macos"))]
pub(crate) const CUSTOMIZE_ANCHOR_GAP: f32 = space::S2;

/// The compact floating Find in Page bar.
pub(crate) const FIND_WIDTH: f32 = 376.0;
pub(crate) fn find_surface() -> Color {
    elaris_ui::oklch(0.465, 0.008, 95.0)
}
pub(crate) const FIND_GLASS_ALPHA: f32 = 0.96;
pub(crate) const FIND_INK: Color = Color::WHITE;
pub(crate) fn find_secondary_ink() -> Color {
    FIND_INK.alpha(0.8)
}
pub(crate) const FIND_ICON: f32 = 22.0;
pub(crate) const FIND_COUNT_GAP: f32 = 8.0;
pub(crate) const FIND_COUNT_RULE: f32 = 13.0;
pub(crate) const FIND_CLOSE_RULE: f32 = 20.0;
pub(crate) const FIND_COUNT_TEXT: elaris_ui::TextStyle = elaris_ui::TextStyle::new(13.0, 500.0);
pub(crate) const FIND_HEIGHT: f32 = 44.0;
pub(crate) const FIND_INSET: f32 = 16.0;
/// How long a website permission prompt ignores clicks, so a page cannot time one under the pointer.
pub(crate) const PERMISSION_PROMPT_ARM_SECONDS: f64 = 0.2;
/// The passkey prompt's QR code: its side, the modules' quiet border around it, and the colours a
/// phone's camera needs (dark on light, whatever the theme).
pub(crate) const PASSKEY_QR_SIDE: f32 = 184.0;
pub(crate) const PASSKEY_QR_QUIET_MODULES: f32 = 4.0;
pub(crate) const PASSKEY_QR_DARK: Color = Color::BLACK;
pub(crate) const PASSKEY_QR_LIGHT: Color = Color::WHITE;
/// The security key drawn while the prompt waits for a touch.
pub(crate) const PASSKEY_TOUCH_ICON: f32 = 32.0;
/// The passkey sheet centred over the page: its width, corners, inset and the site it names.
pub(crate) const PASSKEY_SHEET_WIDTH: f32 = 340.0;
pub(crate) const PASSKEY_SHEET_RADIUS: f32 = 18.0;
pub(crate) const PASSKEY_SHEET_PADDING: f32 = space::S6;
/// The gap between the sheet's parts: the site, what the step shows, its words and its controls.
pub(crate) const PASSKEY_SHEET_GAP: f32 = 16.0;
pub(crate) const PASSKEY_SITE_FONT: elaris_ui::TextStyle = elaris_ui::TextStyle::new(17.0, 600.0);
/// How the sheet arrives (scaling up with a little overshoot) and leaves (quicker, no bounce).
pub(crate) const PASSKEY_SHEET_SCALE: f32 = 0.94;
pub(crate) const PASSKEY_SHEET_SPRINGS: SpringPair =
    SpringPair::new(Spring::new(0.46, 0.2), Spring::new(0.22, 0.0));
/// How the sheet resizes between steps, and how what it shows fades through: what leaves goes
/// quickly where it was, and what comes waits until it has mostly gone, so the two never overlap.
pub(crate) const PASSKEY_STAGE_MOTION: Spring = Spring::new(0.42, 0.0);
pub(crate) const PASSKEY_STAGE_SPRINGS: SpringPair =
    SpringPair::new(Spring::new(0.36, 0.0), Spring::new(0.12, 0.0));
pub(crate) const PASSKEY_STAGE_ENTER_DELAY: f32 = 0.09;
/// How much the QR code shrinks as it gives way to the ring.
pub(crate) const PASSKEY_STAGE_SCALE: f32 = 0.92;
/// The ring that turns while a phone works on the request and closes when it succeeds: its
/// side, stroke, the share of it drawn while it turns, one turn's seconds, and its faint track.
pub(crate) const PASSKEY_RING_SIDE: f32 = 88.0;
pub(crate) const PASSKEY_RING_STROKE: f32 = 3.5;
pub(crate) const PASSKEY_RING_ARC: f32 = 0.26;
pub(crate) const PASSKEY_RING_PERIOD: f64 = 1.1;
pub(crate) const PASSKEY_RING_TRACK_ALPHA: f32 = 0.16;
/// On success the ring closes, the check draws once it has mostly closed, and the sheet stays
/// that long before it goes.
pub(crate) const PASSKEY_RING_CLOSE: SpringPair =
    SpringPair::new(Spring::new(0.55, 0.0), Spring::new(0.18, 0.0));
pub(crate) const PASSKEY_CHECK_DELAY: f32 = 0.36;
pub(crate) const PASSKEY_CHECK_DRAW: SpringPair =
    SpringPair::new(Spring::new(0.38, 0.0), Spring::new(0.18, 0.0));
pub(crate) const PASSKEY_SUCCESS_SECONDS: f64 = 1.5;
/// How tall the list of passkeys grows before it scrolls.
pub(crate) const PASSKEY_LIST_MAX_HEIGHT: f32 = 208.0;
/// How long the page-zoom chip stays up after a zoom change, in seconds.
pub(crate) const ZOOM_CHIP_SECONDS: f64 = 2.0;
/// The page-zoom stepper's value keeps a stable width while the percentage changes.
pub(crate) const ZOOM_VALUE_MIN_WIDTH: f32 = 48.0;
pub(crate) const FIND_RADIUS: f32 = radius::LG;
/// Square icon tile at the head of a permission request.
pub(crate) const ICON_TILE: f32 = 36.0;
/// The inset of a prompt card's content from its edge.
pub(crate) const PROMPT_PADDING: f32 = 16.0;
pub(crate) const FIND_MOTION: Spring = Spring::new(0.22, 0.0);
pub(crate) const FIND_BUTTON: f32 = 28.0;
pub(crate) const FIND_PADDING: f32 = 6.0;
pub(crate) const FIND_GAP: f32 = 4.0;
pub(crate) const FIND_SHADOW_ALPHA: f32 = 0.18;
pub(crate) const FIND_SHADOW_Y: f32 = 2.0;
pub(crate) const FIND_SHADOW_BLUR: f32 = 8.0;
pub(crate) const FIND_INPUT_TEXT: elaris_ui::TextStyle = elaris_ui::TextStyle::new(16.0, 400.0);

/// Bottom-right notification cards.
pub(crate) const TOAST_WIDTH: f32 = 200.0;
pub(crate) const TOAST_WIDE_WIDTH: f32 = 340.0;
pub(crate) const TOAST_HEIGHT: f32 = 38.0;
pub(crate) const TOAST_DETAIL_HEIGHT: f32 = 52.0;
pub(crate) const TOAST_RADIUS: f32 = radius::MD;
pub(crate) const TOAST_INSET: f32 = 16.0;
/// The space between toasts when the stack is open, and between a toast's icon and text.
pub(crate) const TOAST_GAP: f32 = 8.0;
/// How much of each older toast peeks out above the newest, how much smaller and dimmer it sits.
pub(crate) const TOAST_PEEK: f32 = 8.0;
pub(crate) const TOAST_STACK_SHRINK: f32 = 0.05;
pub(crate) const TOAST_STACK_FADE: f32 = 0.25;
pub(crate) const TOAST_ICON: f32 = 14.0;
pub(crate) const TOAST_PAD_X: f32 = 12.0;
pub(crate) const TOAST_SHADOW_Y: f32 = 4.0;
pub(crate) const TOAST_SHADOW_BLUR: f32 = 14.0;

/// Shadow under the hidden sidebar while it floats over the page.
pub(crate) const SIDEBAR_PEEK_SHADOW_Y: f32 = 0.0;
pub(crate) const SIDEBAR_PEEK_SHADOW_BLUR: f32 = 18.0;
/// How strongly the floating sidebar blurs the page behind it, and how opaque its tint is.
pub(crate) const SIDEBAR_PEEK_BLUR: f32 = 48.0;
pub(crate) const SIDEBAR_PEEK_TINT_ALPHA: f32 = 0.84;
/// The tint layered over native Liquid Glass to make the floating sidebar easier to read.
pub(crate) const SIDEBAR_PEEK_GLASS_TINT_ALPHA: f32 = 0.22;
/// How far a toast starts below its place as it rises in and falls out.
pub(crate) const TOAST_RISE: f32 = 12.0;
/// How far the page behind an open Peek shrinks, so the card reads as the focus.
pub(crate) const PEEK_BACKGROUND_SCALE: f32 = 0.985;
/// The springs a toast enters and leaves on: no bounce, so it never overshoots into its neighbours.
pub(crate) const TOAST_PRESENCE: SpringPair =
    SpringPair::new(Spring::new(0.35, 0.0), Spring::new(0.25, 0.0));
/// The spring that moves the stack: its spread when hovered and each toast's depth. Critically
/// damped so cards settle without crossing each other.
pub(crate) const TOAST_STACK: Spring = Spring::new(0.3, 0.0);

/// Menus, context menus and popovers: a rounded panel whose rows sit in an inset container, as the
/// Settings category list does. Each highlight is concentric with the panel's corners.
pub(crate) const MENU_RADIUS: f32 = radius::LG;
pub(crate) const MENU_INSET: f32 = PAGE_NAV_INSET;
pub(crate) const MENU_ITEM_RADIUS: f32 = MENU_RADIUS - MENU_INSET;
pub(crate) const MENU_MIN_WIDTH: f32 = 160.0;
/// The gap between a menu and its trigger, and the rows' height and inner padding.
pub(crate) const MENU_GAP: f32 = 6.0;
/// Keep point-anchored menus inside Rune's anchored-overlay window margin when choosing a side.
pub(crate) const MENU_WINDOW_MARGIN: f32 = 8.0;
pub(crate) const MENU_ROW_HEIGHT: f32 = 23.0;
/// The rows a menu with a search field shows before it scrolls.
pub(crate) const MENU_SEARCH_ROWS: f32 = 10.0;
pub(crate) const MENU_ROW_PADDING: f32 = space::S2;
pub(crate) const MENU_ICON: f32 = 14.0;
pub(crate) const MENU_ICON_GAP: f32 = space::S2;
/// How far a nested menu row, such as a subfolder, steps in from its parent.
pub(crate) const MENU_INDENT: f32 = space::S3;
pub(crate) const MENU_SEPARATOR_GAP: f32 = 3.0;
pub(crate) const MENU_SHADOW_Y: f32 = 8.0;
pub(crate) const MENU_SHADOW_BLUR: f32 = 22.0;
/// The scale a menu panel grows from as it opens.
pub(crate) const MENU_SCALE_FROM: f32 = 0.985;
/// The page menu's header: the page's mark in a rounded tile beside its title and host, above a
/// row of navigation buttons.
pub(crate) const MENU_HEADER_TILE: f32 = 32.0;
pub(crate) const MENU_HEADER_ICON: f32 = 18.0;
pub(crate) const MENU_HEADER_TITLE: elaris_ui::TextStyle =
    elaris_ui::TextStyle::new(14.0, 600.0).lh(19.0);
pub(crate) const MENU_HEADER_PADDING: f32 = space::S2;
pub(crate) const MENU_NAV_WIDTH: f32 = 92.0;
pub(crate) const MENU_NAV_HEIGHT: f32 = 30.0;
pub(crate) const MENU_NAV_GAP: f32 = space::S1;
/// Concentric with the body card, which is concentric with the panel.
pub(crate) const MENU_NAV_RADIUS: f32 = MENU_ITEM_RADIUS - MENU_INSET;

/// Emphasise the current item without changing text size or row height.
pub(crate) fn row_type(current: bool) -> elaris_ui::TextStyle {
    use elaris_ui::tok::type_;
    if current { type_::TITLE } else { type_::BODY }
}

/// Rows in the tab list, and the new-tab and appearance buttons that share their shape.
pub(crate) const ROW_HEIGHT: f32 = 34.0;
pub(crate) const ROW_RADIUS: f32 = radius::MD;
pub(crate) const ROW_PADDING: f32 = space::S2;
pub(crate) const ROW_GAP: f32 = space::S2;
pub(crate) const TAB_GAP: f32 = space::S1;
/// How far a folder's tabs sit in from its header.
pub(crate) const FOLDER_INDENT: f32 = 24.0;
/// The most of a list's width that folder indents take together.
pub(crate) const FOLDER_INDENT_SHARE: f32 = 0.3;
/// The raised look of the active tab.
pub(crate) const ACTIVE_SHADOW_Y: f32 = 1.0;
pub(crate) const ACTIVE_SHADOW_BLUR: f32 = 1.5;
/// How the compact toolbar crossfades to the colour of the page beneath it.
pub(crate) const TOOLBAR_COLOR_MOTION: Spring = motion::CALM;
/// How the floating compact toolbar scales between its full size and its pill.
pub(crate) const TOOLBAR_FLOAT_MOTION: Spring = motion::SETTLE;
/// The blur, in points, the toolbar's contents dissolve into as it changes size.
pub(crate) const TOOLBAR_SWAP_BLUR: f32 = 3.0;
/// The toolbar's contents crossfade and blur into those of its other size.
pub(crate) fn toolbar_content_swap(reduced_motion: bool) -> Transition {
    if reduced_motion {
        return Transition::none();
    }
    Transition::opacity()
        .combined(Transition::blur(TOOLBAR_SWAP_BLUR))
        .springs(SpringPair::new(TOOLBAR_FLOAT_MOTION, TOOLBAR_FLOAT_MOTION))
}
/// How the active tab's highlight moves to the tab pressed.
pub(crate) const SELECTION_MOTION: Spring = motion::SNAPPY;
/// Use the same spatial motion policy for both tab layouts, split panes and drag previews.
pub(crate) fn spatial_motion(reduced: bool, spring: Spring) -> Spring {
    if reduced { Spring::NONE } else { spring }
}

/// The short spring shared by live tab preview movement and the dragged tab's drop.
pub(crate) const TAB_REORDER_MOTION: Spring = Spring::new(0.2, 0.12);
/// How a tab row opens and its gap closes: brisk and without overshoot, so it lands cleanly.
pub(crate) const TAB_PRESENCE_MOTION: Spring = Spring::new(0.22, 0.0);
/// The feathered edge a tab row reveals through as it opens: shallow and quick to clear.
pub(crate) const TAB_PRESENCE_EDGE: elaris_ui::StreamEdge = elaris_ui::edge::FAST_FEATHER;
/// How the rows of a pinned or regular list fold open and shut, a folder's rows as one block.
/// The lists and the sections around them fold on this one spring for its own time, so rows
/// below a folder move with its fold's edge, in its section and in the next.
pub(crate) const TAB_FOLD_MOTION: Spring = Spring::new(0.12, 0.0);
pub(crate) const TAB_DRAG_SCROLL_EDGE: f32 = 34.0;
pub(crate) const TAB_DRAG_SCROLL_MAX: f32 = 520.0;
pub(crate) const TAB_DRAG_SHADOW_Y: f32 = 3.0;
pub(crate) const TAB_DRAG_SHADOW_BLUR: f32 = 8.0;
pub(crate) const FAVOURITE_TILE_HEIGHT: f32 = 48.0;
pub(crate) const FAVOURITE_TILE_MIN_WIDTH: f32 = 40.0;
pub(crate) const FAVOURITE_TILE_RADIUS: f32 = radius::MD;
pub(crate) const FAVOURITE_GAP: f32 = space::S2;
pub(crate) const FAVOURITE_COLUMNS: usize = 4;
pub(crate) const FAVOURITE_ICON: f32 = 20.0;
/// Auto folds a split to icons once each of its panes would get less than this width.
pub(crate) const SPLIT_FOLD_WIDTH: f32 = 96.0;
/// A split's pane folded to its icon: the icon with the same inset on either side.
pub(crate) const SPLIT_FOLDED_PANE: f32 = ICON + 2.0 * ROW_PADDING;
/// The room between a split's panes in the sidebar, and the group's inset around them.
pub(crate) const SPLIT_PANE_GAP: f32 = 2.0;
pub(crate) const SPLIT_INSET: f32 = 3.0;
/// The badge on a folded pane's corner that closes it.
pub(crate) const SPLIT_CLOSE_BADGE: f32 = 14.0;
/// The accent badge on a pinned pane's icon that takes it back to its pinned page.
pub(crate) const SPLIT_BACK_BADGE: f32 = 13.0;
/// The ring that lifts a badge off what it overlaps.
pub(crate) const SPLIT_BADGE_RING: f32 = 1.5;
/// One pane's cell in a favourite tile that holds a split, and the space between cells.
pub(crate) const SPLIT_TILE_PANE: f32 = FAVOURITE_ICON + 4.0;
pub(crate) const SPLIT_TILE_GAP: f32 = 4.0;
pub(crate) const SPLIT_TILE_PANE_RADIUS: f32 = 7.0;

/// The web page's container: how far it sits in from the window's edges, and its corners.
pub(crate) const VIEWPORT_INSET: f32 = space::S1 + space::S1 / 2.0;
// Keep the page's corners concentric with the window's rounded edge: an inset surface
// needs the outer radius minus its inset, or its curve will look oversized at the edge.
pub(crate) const WINDOW_RADIUS: f32 = 20.0;
pub(crate) const VIEWPORT_RADIUS: f32 = (WINDOW_RADIUS - VIEWPORT_INSET).max(0.0);
/// The status badge's inset from the web page container's lower-right corner.
#[cfg(not(feature = "ladybird-bridge"))]
pub(crate) const VIEWPORT_BADGE_INSET: f32 = space::S3;

/// Spaces: the dock of compact indicators, the tint a space gives the window, and the motion of
/// switching.
///
/// The indicator hit area is wider than its visible mark so it remains easy to select.
pub(crate) const SPACE_CELL_MAX: f32 = 24.0;
/// The room above and below the sidebar's bottom row of buttons, which the dock shares.
pub(crate) const SIDEBAR_FOOT_PADDING: f32 = space::S1;
pub(crate) const SPACE_DOT_SQUEEZED: f32 = 6.0;
pub(crate) const SPACE_DOT_PITCH: f32 = 14.0;
pub(crate) const SPACE_PILL_HEIGHT: f32 = 24.0;
/// How faint the mark of a space that is not on screen is drawn.
pub(crate) const SPACE_DIM_OPACITY: f32 = 0.45;
pub(crate) const SPACE_CARD_TINT: f32 = 0.22;
/// The feedback past the last space (Arc's `NewSpaceSwipe`): a strip at the sidebar's edge that
/// clips a disc, which rides a spring that swings a little past and settles.
/// The glow at the sidebar's edge while pulling to make a space: how far it reaches into the
/// sidebar and up and down the edge, its peak light, and the share of that it has before the
/// ring is full.
pub(crate) const SPACE_GLOW_WIDTH: f32 = 90.0;
pub(crate) const SPACE_GLOW_HEIGHT: f32 = 260.0;
pub(crate) const SPACE_GLOW_ALPHA: f32 = 0.22;
pub(crate) const SPACE_GLOW_FLOOR: f32 = 0.5;
/// The shadow under the space creator cards.
pub(crate) const SPACE_EDGE_SHADOW_Y: f32 = 2.0;
pub(crate) const SPACE_EDGE_SHADOW_BLUR: f32 = 8.0;
pub(crate) const SPACE_EDGE_STRIP: f32 = 82.0;
pub(crate) const SPACE_EDGE_DISC: f32 = 30.0;
pub(crate) const SPACE_EDGE_REST_GAP: f32 = 12.0;
pub(crate) const SPACE_EDGE_START_PAST: f32 = 5.0;
pub(crate) const SPACE_EDGE_RING: f32 = 1.75;
/// How faint the ring's track is before the pull fills it.
pub(crate) const SPACE_EDGE_TRACK_ALPHA: f32 = 0.22;
pub(crate) const SPACE_EDGE_READY_ALPHA: f32 = 0.16;
pub(crate) const SPACE_EDGE_GLYPH: f32 = 14.0;
pub(crate) const SPACE_EDGE_SPRING: Spring = Spring::new(0.4, 0.2);
/// A swipe that ends settles on a space with this spring: critically damped, as Arc's is.
pub(crate) const SPACE_SETTLE: Spring = Spring::new(0.2, 0.0);
/// The ring around the badge the editor shows.
pub(crate) const SPACE_RING_WIDTH: f32 = 1.5;
/// The page that makes a space: its padding, the gaps between sections, its title, the cards
/// fanned across its top and the rows' shape.
pub(crate) const SPACE_CREATOR_PADDING: f32 = space::S3 + space::S1;
pub(crate) const SPACE_CREATOR_GAP: f32 = space::S3;
pub(crate) const SPACE_CREATOR_TITLE: elaris_ui::TextStyle = elaris_ui::TextStyle::new(18.0, 700.0);
pub(crate) const SPACE_CREATOR_ARRIVAL: f32 = 40.0;
/// A long flight to the dock should stop at the mark without overshooting the window.
pub(crate) const SPACE_CREATOR_LAND: Spring = Spring::new(0.4, 0.0);
pub(crate) const SPACE_CREATOR_CARD_W: f32 = 52.0;
pub(crate) const SPACE_CREATOR_CARD_H: f32 = 64.0;
pub(crate) const SPACE_CREATOR_CARD_STEP: f32 = 38.0;
pub(crate) const SPACE_CREATOR_CARD_RADIUS: f32 = 10.0;
pub(crate) const SPACE_CREATOR_CARD_GLYPH: f32 = 22.0;
pub(crate) const SPACE_CREATOR_LIFT: f32 = 8.0;
/// How far the outer cards turn, in radians.
pub(crate) const SPACE_CREATOR_FAN: f32 = 0.14;
pub(crate) const SPACE_CREATOR_ROW_PADDING: f32 = space::S3;
pub(crate) const SPACE_CREATOR_ROW_RADIUS: f32 = radius::MD;
pub(crate) const SPACE_CREATOR_CHIP_HEIGHT: f32 = 24.0;
