// SPDX-License-Identifier: GPL-3.0-only

//! Folder rows in the pinned and regular lists: the header that names, opens, and drags a
//! folder, and the slot it leaves while dragged.

use elaris_ui::tok::type_;
use elaris_ui::{AnimPlayback, Color, El, Key, Spring, el, icon, text_input};

use super::drag_handler::folder_drag_handler;
use crate::app::AppState;
use crate::app::folders::rename_key;
use crate::browser::folders::Folder;
use crate::tab::FolderId;
use crate::ui::components::controls::{current_row_title, row_button_titled};
use crate::ui::icons;
use crate::ui::sidebar::folder_panel;
use crate::ui::theme::{self, Theme};

/// A folder's chosen icon, or the default folder that plays `playback` when it opens and shuts.
/// Without `playback` the default stays still, as in a menu row. The caller colours it.
pub(in crate::ui) fn folder_glyph(
    folder: &Folder,
    size: f32,
    playback: Option<AnimPlayback>,
) -> El {
    match (folder.icon, playback) {
        (Some(choice), _) => icon(icons::folder_icon(choice), size),
        (None, Some(playback)) => icon(&icons::FOLDER_MOTION, size)
            .icon_anim_fps(60.0)
            .icon_playback(playback),
        (None, None) => icon(&icons::FOLDER, size),
    }
}

pub(in crate::ui) fn folder_key(folder: FolderId) -> String {
    format!("folder-{}", folder.raw())
}

/// A folder's header: its icon, open when any child shows, and its name or name field.
/// Pressing it or Enter opens or closes the folder, empty or not; dragging it moves the whole
/// folder. A drag about to drop into the folder opens its icon.
pub(super) fn folder_header(
    state: &AppState,
    folder: &Folder,
    showing_children: bool,
    index: usize,
    count: usize,
    theme: &Theme,
) -> El {
    let id = folder.id;
    let renaming = state.renaming_folder == Some(id);
    let open = showing_children
        || (folder.children.is_empty() && !folder.collapsed)
        || state.tab_drag.drop_folder() == Some(id);
    let playback = AnimPlayback::play()
        .once()
        .reversed(!open)
        .snap_on_mount(true)
        .snap_on_reduced_motion(true);
    let leading = folder_glyph(folder, theme::ICON, Some(playback))
        .key(format!("{}-icon", folder_key(id)))
        .color(theme.folder_ink(folder.color))
        .a11y_hidden();
    #[cfg(test)]
    let leading = leading.test_id(match folder.icon {
        Some(choice) => choice.label(),
        None if open => "open",
        None => "shut",
    });
    let title = if renaming {
        name_field(state, id, theme)
    } else {
        current_row_title(&folder.name, open, theme.text_muted)
    };
    let mut header = row_button_titled(&folder_key(id), leading, &folder.name, title, theme)
        .press(Color::TRANSPARENT)
        .press_scale(1.0)
        .description_static("Folder")
        .position_in_set(index + 1, count);
    if state.tab_drag.drop_header() == Some(id) {
        header = header
            .fill(theme.tab_drop_indicator.alpha(0.28))
            .border(1.0, theme.tab_drop_indicator.alpha(0.6));
    }
    let header = header
        .expanded(!folder.collapsed)
        .on_secondary_press(move |state: &mut AppState, press, tx| {
            state.open_folder_menu(id, press);
            // The Menu key and Shift+F10 open it from the focused header; a click leaves focus be.
            if tx.focused() == Some(folder_key(id).as_str()) {
                tx.focus("sidebar-context-menu-menu", true);
            }
        })
        .on_layout_tx(move |state: &mut AppState, rect, tx| {
            if state.tab_drag.record_folder_rect(id, rect) {
                folder_panel::header_moved(state, id, tx);
            }
            tx.live_only();
        });
    let mut header = folder_panel::attach(header, id);
    if !renaming {
        header = folder_drag_handler(
            header.on_press_tx(move |state: &mut AppState, tx| {
                state.toggle_folder(id);
                tx.animated();
                tx.keep_on_screen(folder_key(id));
            }),
            id,
        );
    }
    header
}

/// The folder name field. Return or leaving it saves the name; Escape keeps the old one.
pub(in crate::ui) fn name_field(state: &AppState, folder: FolderId, theme: &Theme) -> El {
    text_input(&state.folder_name_input, type_::BODY)
        .key(rename_key(folder))
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label("Folder name")
        .on_edit(|state: &mut AppState| &mut state.folder_name_input)
        .on_input_key(|state: &mut AppState, event, _| match event.key {
            Key::Enter => {
                state.commit_folder_rename();
                true
            }
            Key::Escape => {
                state.cancel_folder_rename();
                true
            }
            _ => false,
        })
        .on_focus_change(move |state: &mut AppState, focused, _| {
            // Another folder's rename may have taken the field state as focus moved there.
            if !focused && state.renaming_folder == Some(folder) {
                state.commit_folder_rename();
            }
        })
}

/// Where a dragged folder will land, keeping the header's key so the drag goes on.
pub(super) fn folder_slot(
    folder: FolderId,
    target: bool,
    index: usize,
    count: usize,
    motion: Spring,
    theme: &Theme,
) -> El {
    let section_slot = el()
        .key(folder_key(folder))
        .w_full()
        .h(theme::ROW_HEIGHT)
        .radius(theme::ROW_RADIUS)
        .continuous_corners()
        .motion(motion)
        .position_in_set(index + 1, count);
    let slot = if target {
        section_slot.fill(theme.tab_drop_indicator).opacity(0.28)
    } else {
        section_slot
    };
    folder_drag_handler(slot, folder)
}

#[cfg(test)]
mod tests {
    use elaris_ui::{Env, Runtime};

    use super::folder_key;
    use crate::app::AppState;
    use crate::tab::{FolderId, TabId, TabSection};
    use crate::ui::folder_icon_open as open;

    /// Each element's key and rect.
    type Rects = Vec<(String, [f32; 4])>;
    /// Each folder tint's key and alpha.
    type Tints = Vec<(String, f32)>;

    #[test]
    fn the_folder_icon_shows_open_or_shut_for_full_and_empty_folders() {
        let mut state = AppState::new(Some("one.example"));
        let tab = state.browser.active_tab().unwrap().id();
        let full = state.browser.create_folder(&[tab], "Work").unwrap();
        let empty = state
            .browser
            .create_empty_folder(TabSection::Regular, None, "Empty")
            .unwrap();
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        let (duration, repeats) = runtime
            .text
            .icon_anim_clip_info(&super::icons::FOLDER_MOTION)
            .unwrap();
        assert!(!repeats);
        assert!((duration - 0.2).abs() < 0.001);
        assert!(open(&runtime, full));
        assert!(open(&runtime, empty));
        let (x, y) = runtime.find(&folder_key(full)).unwrap();
        runtime.pointer_down(x, y);
        runtime.frame(0.08);
        let header = runtime
            .elements()
            .into_iter()
            .find(|el| el.key.as_ref() == Some(&folder_key(full)))
            .unwrap();
        assert_eq!(header.scale, 1.0);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        assert!(!open(&runtime, full));

        let (x, y) = runtime.find(&folder_key(empty)).unwrap();
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        assert!(runtime.state.browser.folder(empty).unwrap().collapsed);
        assert!(!open(&runtime, empty));
    }

    /// The place of every element in the tab list, and each folder tint's colour by key.
    fn sample(runtime: &Runtime<AppState>) -> (Rects, Tints) {
        let elements = runtime.elements();
        let [sx, sy, sw, sh] = elements
            .iter()
            .find(|el| el.key.as_deref() == Some("regular-section"))
            .unwrap()
            .rect;
        let rects = elements
            .iter()
            .filter(|el| {
                let [x, y, w, h] = el.rect;
                x >= sx && y >= sy && x + w <= sx + sw && y + h <= sy + sh
            })
            .map(|el| (el.key.clone().unwrap_or_default(), el.rect))
            .collect();
        let tints = elements
            .iter()
            .filter_map(|el| Some((el.key.clone()?, el.fill.a)))
            .filter(|(key, _)| key.contains("-tint-"))
            .collect();
        (rects, tints)
    }

    fn tint(tints: &[(String, f32)], line: &str, folder: FolderId) -> f32 {
        let key = format!("{line}-tint-{}", folder.raw());
        tints.iter().find(|(k, _)| *k == key).unwrap().1
    }

    /// Runs half a second of frames, checking nothing moves on any of them, and returns each
    /// frame's tints.
    fn glide(runtime: &mut Runtime<AppState>, rects: &[(String, [f32; 4])]) -> Vec<Tints> {
        (0..30)
            .map(|_| {
                runtime.frame(1.0 / 60.0);
                let (now, tints) = sample(runtime);
                assert_eq!(now, rects, "hovering a folder moved something");
                tints
            })
            .collect()
    }

    /// A smooth climb to `to`: no step back beyond a spring's slight overshoot, at least one
    /// frame partway, landing on `to`.
    fn rises(values: &[f32], to: f32) {
        let slack = to * 0.01;
        assert!(
            values.windows(2).all(|w| w[1] >= w[0] - slack),
            "{values:?}"
        );
        assert!(
            values.iter().any(|v| *v > to * 0.1 && *v < to * 0.9),
            "no fade: {values:?}"
        );
        assert!((values.last().unwrap() - to).abs() < 1e-5, "{values:?}");
    }

    /// [`rises`] down to clear.
    fn falls(values: &[f32], from: f32) {
        let slack = from * 0.01;
        assert!(
            values.windows(2).all(|w| w[1] <= w[0] + slack),
            "{values:?}"
        );
        assert!(
            values.iter().any(|v| *v > from * 0.1 && *v < from * 0.9),
            "no fade: {values:?}"
        );
        assert!(*values.last().unwrap() < 1e-5, "{values:?}");
    }

    struct Tree {
        runtime: Runtime<AppState>,
        work: FolderId,
        inner: FolderId,
        other: FolderId,
        lines: [String; 6],
    }

    /// Work holds a tab and Inner, which holds a tab; Other holds a tab; one tab sits outside.
    fn tree(reduce_motion: bool) -> Tree {
        let mut state = AppState::new(Some("a.example"));
        state.settings.reduce_motion = reduce_motion;
        let a = state.browser.active_tab().unwrap().id();
        let b = state.browser.open_tab("b.example").unwrap();
        let c = state.browser.open_tab("c.example").unwrap();
        let d = state.browser.open_tab("d.example").unwrap();
        let work = state.browser.create_folder(&[a], "Work").unwrap();
        let inner = state
            .browser
            .create_empty_folder(TabSection::Regular, Some(work), "Inner")
            .unwrap();
        state.browser.move_into_folder(&[b], inner);
        let other = state.browser.create_folder(&[c], "Other").unwrap();
        let mut runtime = Runtime::new(
            state,
            crate::ui::view,
            (1280.0, 800.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        runtime.frame(1.0);
        let folder = |id: FolderId| format!("folder-line-{}", id.raw());
        let tab = |id: TabId| format!("tab-line-{}", id.raw());
        let lines = [
            folder(work),
            tab(a),
            folder(inner),
            tab(b),
            folder(other),
            tab(c),
        ];
        assert!(runtime.find(&tab(d)).is_some());
        Tree {
            runtime,
            work,
            inner,
            other,
            lines,
        }
    }

    fn hover(runtime: &mut Runtime<AppState>, key: &str) {
        let (x, y) = runtime.find(key).unwrap();
        runtime.pointer_move(x, y);
    }

    #[test]
    fn a_hovered_folders_tint_fades_across_its_block_and_nothing_moves() {
        let Tree {
            mut runtime,
            work,
            inner,
            other,
            lines,
        } = tree(false);
        let (rects, tints) = sample(&runtime);
        assert!(tints.iter().all(|(_, a)| *a == 0.0));
        let target = crate::ui::theme::for_settings(&runtime.state.settings, false)
            .hover
            .a
            * 0.75;
        let column = |frames: &[Tints], line: usize, folder| {
            frames
                .iter()
                .map(|t| tint(t, &lines[line], folder))
                .collect::<Vec<_>>()
        };

        // Work's header lights Work's whole block, Inner included, and nothing else.
        hover(&mut runtime, &folder_key(work));
        let frames = glide(&mut runtime, &rects);
        rises(&column(&frames, 0, work), target);
        for frame in &frames {
            let header = tint(frame, &lines[0], work);
            for line in &lines[1..4] {
                assert_eq!(tint(frame, line, work), header);
            }
            assert_eq!(tint(frame, &lines[2], inner), 0.0);
            assert_eq!(tint(frame, &lines[4], other), 0.0);
        }

        // One header to the next: Work fades out while Other fades in, overlapping.
        hover(&mut runtime, &folder_key(other));
        let frames = glide(&mut runtime, &rects);
        falls(&column(&frames, 3, work), target);
        rises(&column(&frames, 5, other), target);
        assert!(frames.iter().any(|t| {
            let (out, into) = (tint(t, &lines[1], work), tint(t, &lines[4], other));
            let partway = |v: f32| v > target * 0.1 && v < target * 0.9;
            partway(out) && partway(into)
        }));

        // A nested header lights only its own rows.
        hover(&mut runtime, &folder_key(inner));
        let frames = glide(&mut runtime, &rects);
        falls(&column(&frames, 4, other), target);
        rises(&column(&frames, 2, inner), target);
        rises(&column(&frames, 3, inner), target);
        assert!(frames.iter().all(|t| tint(t, &lines[0], work) == 0.0));

        // Leaving fades it all out.
        runtime.pointer_move(1000.0, 700.0);
        let frames = glide(&mut runtime, &rects);
        falls(&column(&frames, 3, inner), target);
    }

    #[test]
    fn a_folders_tint_covers_its_rows_and_the_gaps_between_them() {
        let Tree {
            mut runtime,
            work,
            lines,
            ..
        } = tree(false);
        hover(&mut runtime, &folder_key(work));
        runtime.frame(1.0);
        let elements = runtime.elements();
        let layer = |line: &str| {
            let key = format!("{line}-tint-{}", work.raw());
            elements
                .iter()
                .find(|el| el.key.as_deref() == Some(key.as_str()))
                .unwrap()
        };
        let row = |line: &str| {
            elements
                .iter()
                .find(|el| el.key.as_deref() == Some(line))
                .unwrap()
                .rect
        };
        let blocks: Vec<_> = lines[..4].iter().map(|line| layer(line).rect).collect();
        // The header's layer starts below the gap above it, at the header's own top edge.
        let header = elements
            .iter()
            .find(|el| el.key.as_deref() == Some(folder_key(work).as_str()))
            .unwrap()
            .rect;
        assert_eq!(blocks[0][1], header[1]);
        for pair in blocks.windows(2) {
            assert!(
                (pair[0][1] + pair[0][3] - pair[1][1]).abs() < 0.01,
                "{blocks:?}"
            );
            assert_eq!((pair[0][0], pair[0][2]), (pair[1][0], pair[1][2]));
        }
        assert_eq!(
            blocks[3][1] + blocks[3][3],
            row(&lines[3])[1] + row(&lines[3])[3]
        );
        assert_eq!(layer(&lines[0]).radius, crate::ui::theme::ROW_RADIUS);
        assert_eq!(layer(&lines[1]).radius, 0.0);
    }

    #[test]
    fn a_folders_tint_moves_nothing_under_reduced_motion() {
        let Tree {
            mut runtime,
            work,
            lines,
            ..
        } = tree(true);
        let (rects, _) = sample(&runtime);
        let target = crate::ui::theme::for_settings(&runtime.state.settings, false)
            .hover
            .a
            * 0.75;
        hover(&mut runtime, &folder_key(work));
        let frames = glide(&mut runtime, &rects);
        let values: Vec<_> = frames.iter().map(|t| tint(t, &lines[1], work)).collect();
        assert!(
            values.windows(2).all(|w| w[1] >= w[0] - target * 0.01),
            "{values:?}"
        );
        assert!((values.last().unwrap() - target).abs() < 1e-5, "{values:?}");
    }
}
