// SPDX-License-Identifier: GPL-3.0-only

//! The centred omnibox panel, and the surface and scrims other window-wide panels share.

use super::editor::{editor, leading};
use super::results::results;
use crate::app::AppState;
use crate::omnibox::Scope;
use crate::ui::components::frosted::Frosted;
use crate::ui::theme::{self, Theme};
use elaris_ui::tok::type_;
use elaris_ui::{Cx, El, MotionSource, Transition, col, row, text};

pub(crate) fn view(
    state: &AppState,
    cx: &mut Cx<AppState>,
    theme: &Theme,
    height: f32,
    reduced_motion: bool,
    frontmost: bool,
) -> Option<El> {
    if !state.omnibox.open {
        return None;
    }

    let suggestions = state.suggestions();
    let input = row()
        .key("omnibox-input-row")
        .w_full()
        .h(theme::OMNIBOX_INPUT_HEIGHT)
        .px(theme::ROW_PADDING)
        .gap(theme::ROW_GAP + 4.0)
        .center_y()
        .children(leading(state, theme, reduced_motion))
        .child(editor(state, &suggestions, theme));

    // Only something worth saying takes a line under the input; the keys speak for themselves.
    let status = match suggestions.len() {
        0 if state.omnibox.scope == Scope::Bookmarks => Some("No matching bookmarks"),
        0 if state.omnibox.scope == Scope::Commands => Some("No matching commands"),
        0 => state.address_error.as_deref(),
        _ => None,
    }
    .map(|message| {
        row()
            .key("omnibox-status")
            .w_full()
            .h(theme::OMNIBOX_ROW_HEIGHT)
            .px(theme::ROW_PADDING)
            .center_y()
            .child(text(message).font(type_::LABEL).color(theme.text_muted))
    });
    let available =
        (height - theme::OMNIBOX_TOP_OFFSET - theme::FIELD_PADDING).min(theme::OMNIBOX_MAX_HEIGHT);
    let results_limit = available - theme::OMNIBOX_INPUT_HEIGHT - 2.0 * theme::OMNIBOX_PADDING;
    let results = results(state, &suggestions, theme, results_limit);

    let native_glass = frontmost
        && cfg!(elaris_ui = "macos")
        && theme::glass(&state.look())
        && !cx.system_reduced_transparency();
    let panel = surface_with_glass(state, theme, "omnibox-panel", reduced_motion, native_glass)
        .preserve_focus_on_press(true)
        .modal_tx(true, |state: &mut AppState, tx| {
            state.omnibox.close();
            tx.focus(crate::ui::VIEWPORT, false);
        })
        // A click outside, on a sidebar tab say, closes the omnibox and still lands.
        .modal_primary_repost(true)
        .role("dialog")
        .label(match state.omnibox.scope {
            Scope::All => "Search and navigation",
            Scope::Bookmarks => "Search bookmarks",
            Scope::Commands => "Command palette",
            Scope::Engine => "Search with one engine",
        })
        .child(input)
        .child(results)
        .children(status);

    // Keep the scrim stationary so the glass samples the page throughout the reveal.
    let panel = if state.omnibox.from_compact_launcher {
        panel.transition(theme::overlay_reveal(reduced_motion))
    } else {
        panel
    };
    let panel = host_modal(
        cx,
        native_glass,
        "omnibox-panel",
        state.chrome_radius() + theme::OMNIBOX_PADDING,
        panel,
    );
    Some(if native_glass {
        anchored_native_glass_scrim("omnibox-scrim", theme, panel)
    } else {
        scrim("omnibox-scrim", theme, panel)
    })
}

/// Only for a topmost panel over the page. Other glass must still reject overlaps.
pub(in crate::ui) fn host_modal(
    cx: &mut Cx<AppState>,
    enabled: bool,
    key: &'static str,
    radius: f32,
    panel: El,
) -> El {
    #[cfg(target_os = "macos")]
    if enabled {
        return cx.native_glass_overlay(
            key,
            radius.round() as u32,
            elaris_ui::ColorScheme::System,
            panel,
        );
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (cx, enabled, key, radius);
    panel
}

/// The floating glass panel the omnibox draws, shared by other window-wide panels such as
/// Downloads so they look and move alike.
pub(in crate::ui) fn surface(state: &AppState, theme: &Theme, key: &str, reduced: bool) -> El {
    surface_with_glass(state, theme, key, reduced, glass(state))
}

/// The shared panel surface with a caller-selected material path, used when system transparency
/// preferences require an opaque fallback even though the app's glass setting is enabled.
pub(in crate::ui) fn surface_with_glass(
    state: &AppState,
    theme: &Theme,
    key: &str,
    reduced: bool,
    glass: bool,
) -> El {
    let radius = state.chrome_radius() + theme::OMNIBOX_PADDING;
    col()
        .key(key)
        .w_full()
        .max_w(theme::OMNIBOX_WIDTH)
        .radius(radius)
        .continuous_corners()
        .padding(theme::OMNIBOX_PADDING)
        .fill(theme.overlay_panel)
        .liquid_glass(glass, theme.overlay_glass, theme::OMNIBOX_BACKDROP_BLUR)
        .border(theme::OMNIBOX_BORDER_WIDTH, theme.overlay_border)
        .shadow(
            theme::OMNIBOX_SHADOW_Y,
            theme::OMNIBOX_SHADOW_BLUR,
            theme.overlay_shadow,
        )
        .clip_rounded(radius)
        .token_motion(if reduced {
            elaris_ui::Spring::NONE
        } else {
            theme::OMNIBOX_MOTION
        })
        .transition(Transition::none())
        .diagnostic_animation_source(MotionSource::Panels)
}

/// The dimmed layer that anchors a [`surface`] near the top of the window.
pub(in crate::ui) fn scrim(key: &str, theme: &Theme, panel: El) -> El {
    scrim_with_vertical_alignment(key, theme, panel, false, 1.0)
}

/// The dimmed layer that centres a [`surface`] in the window.
pub(in crate::ui) fn centered_scrim(key: &str, theme: &Theme, panel: El) -> El {
    scrim_with_vertical_alignment(key, theme, panel, true, 1.0)
}

/// A less intrusive parent-pass scrim lets a native material sample the undimmed browser more
/// faithfully. Its full-window hit region is unchanged, so outside-click dismissal still works.
pub(in crate::ui) fn centered_native_glass_scrim(key: &str, theme: &Theme, panel: El) -> El {
    scrim_with_vertical_alignment(
        key,
        theme,
        panel,
        true,
        crate::ui::theme::NATIVE_GLASS_SCRIM_FACTOR,
    )
}

/// The Omnibox keeps its established top anchor while using the same subtle dismissal cue as
/// centered native-glass panels.
pub(in crate::ui) fn anchored_native_glass_scrim(key: &str, theme: &Theme, panel: El) -> El {
    scrim_with_vertical_alignment(
        key,
        theme,
        panel,
        false,
        crate::ui::theme::NATIVE_GLASS_SCRIM_FACTOR,
    )
}

fn scrim_with_vertical_alignment(
    key: &str,
    theme: &Theme,
    panel: El,
    centered: bool,
    dim_factor: f32,
) -> El {
    let mut scrim = col()
        .key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        // Keep the parent-pass dimmer inside the rounded window frame.
        .radius(theme::WINDOW_RADIUS)
        .continuous_corners()
        .clip_rounded(theme::WINDOW_RADIUS)
        .px(theme::FIELD_PADDING + 4.0)
        .items_center()
        .fill(scrim_color(theme, dim_factor));
    if centered {
        scrim = scrim.py(theme::FIELD_PADDING).justify_center();
    } else {
        // Anchored to the top so the input stays put as results come and go.
        scrim = scrim
            .pt(theme::OMNIBOX_TOP_OFFSET)
            .pb(theme::FIELD_PADDING)
            .justify_start();
    }
    scrim
        // A fading ancestor is drawn as one layer, and the panel's backdrop blur would sample
        // only that empty layer, showing the page unblurred until the fade ends.
        .transition(Transition::none())
        .child(panel)
}

fn scrim_color(theme: &Theme, dim_factor: f32) -> elaris_ui::Color {
    theme
        .overlay_scrim
        .alpha(theme.overlay_scrim.a * dim_factor.clamp(0.0, 1.0))
}

/// Whether shared omnibox panels draw glass. Native glass is available only on macOS; elsewhere
/// the solid theme surface keeps suggestions legible over web content.
fn glass(state: &AppState) -> bool {
    cfg!(elaris_ui = "macos") && theme::glass(&state.look())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_glass_scrim_keeps_a_small_dismissal_cue_without_full_dimming() {
        let theme = theme::for_settings(&elaris_core::settings::Settings::default(), false);
        let none = scrim_color(&theme, 0.0);
        let reduced = scrim_color(&theme, theme::NATIVE_GLASS_SCRIM_FACTOR);
        let existing = scrim_color(&theme, 1.0);
        assert_eq!(none.a, 0.0);
        assert_eq!(
            reduced.a,
            theme.overlay_scrim.a * theme::NATIVE_GLASS_SCRIM_FACTOR
        );
        assert_eq!(existing, theme.overlay_scrim);
    }
}
