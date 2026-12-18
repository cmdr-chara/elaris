// SPDX-License-Identifier: GPL-3.0-only

//! Frame-stepped checks that a folder opens and closes as one fold: the rows below it, in its
//! section and the next, move steadily from the first frame to the last.

use super::*;
use crate::tab::{FolderId, TabSection};
use elaris_ui::{Env, Runtime};

fn top(runtime: &Runtime<AppState>, key: &str) -> f32 {
    runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .map(|element| element.rect[1])
        .unwrap_or_else(|| panic!("{key} shows"))
}

/// A window with a three-tab folder in `section`, nested one level down when `nested`, a
/// regular tab below everything and the active tab outside the folder. Returns the folder to
/// toggle and the keys of rows below it, the last in the regular section.
fn window(section: TabSection, nested: bool) -> (AppState, FolderId, Vec<String>) {
    let mut state = AppState::new(Some("one.example"));
    let active = state.browser.active_tab().unwrap().id();
    let open = |state: &mut AppState, urls: &[&str]| -> Vec<TabId> {
        urls.iter()
            .map(|url| state.browser.open_tab(url).unwrap())
            .collect()
    };
    let inside = open(&mut state, &["a.example", "b.example", "c.example"]);
    let after = open(&mut state, &["d.example"])[0];
    if section == TabSection::Pinned {
        for (index, tab) in inside.iter().chain([&after]).enumerate() {
            state
                .browser
                .move_tab_to(*tab, TabSection::Pinned, index)
                .unwrap();
        }
    }
    let folder = state.browser.create_folder(&inside, "Work").unwrap();
    if nested {
        let outer = state
            .browser
            .create_empty_folder(section, None, "Outer")
            .unwrap();
        assert!(state.browser.move_folder(folder, Some(outer), 0));
        state.browser.move_into_folder(&[after], outer);
        assert_eq!(state.browser.tab(after).unwrap().folder(), Some(outer));
    }
    let last = open(&mut state, &["e.example"])[0];
    state.browser.activate_tab(active);
    let below = vec![
        format!("tab-{}", after.raw()),
        format!("tab-{}", last.raw()),
    ];
    (state, folder, below)
}

fn press(runtime: &mut Runtime<AppState>, key: &str) {
    let (x, y) = runtime.find(key).unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
}

/// The tops of `keys` over `frames` frames at 60 fps.
fn sample(runtime: &mut Runtime<AppState>, keys: &[String], frames: usize) -> Vec<Vec<f32>> {
    (0..frames)
        .map(|_| {
            runtime.frame(1.0 / 60.0);
            keys.iter().map(|key| top(runtime, key)).collect()
        })
        .collect()
}

/// Every row moves one way at a time, never more than `max_step` in a frame, and rows keep
/// their distance from each other, so they move as one.
fn assert_steady(frames: &[Vec<f32>], from: &[f32], max_step: f32, case: &str) {
    let mut previous = from.to_vec();
    let mut direction = 0.0f32;
    for (index, frame) in frames.iter().enumerate() {
        for (row, (&now, &was)) in frame.iter().zip(&previous).enumerate() {
            let step = now - was;
            assert!(
                step.abs() <= max_step,
                "{case}: row {row} jumped {step} at frame {index}: {frames:?}"
            );
            if step.abs() > 0.01 {
                assert!(
                    direction == 0.0 || direction == step.signum(),
                    "{case}: row {row} reversed at frame {index}: {frames:?}"
                );
                direction = step.signum();
            }
            let spacing = |rows: &[f32]| rows[row] - rows[0];
            assert!(
                (spacing(frame) - spacing(from)).abs() < 0.5,
                "{case}: row {row} drifted from the first at frame {index}: {frames:?}"
            );
        }
        previous = frame.clone();
    }
}

#[test]
fn rows_below_a_folder_move_steadily_as_it_closes_and_opens() {
    for section in [TabSection::Pinned, TabSection::Regular] {
        for nested in [false, true] {
            let case = format!("{section:?} nested={nested}");
            let (state, folder, below) = window(section, nested);
            let header = format!("folder-{}", folder.raw());
            let mut runtime = Runtime::new(
                state,
                crate::ui::view,
                (1280.0, 800.0),
                Env::new(false, 1.0),
            );
            runtime.frame(0.0);
            runtime.frame(1.0);
            let open: Vec<f32> = below.iter().map(|key| top(&runtime, key)).collect();

            press(&mut runtime, &header);
            let closing = sample(&mut runtime, &below, 40);
            assert!(closing[0][0] < open[0], "{case}: closing starts at once");
            let shut = closing.last().unwrap().clone();
            let travel = open[0] - shut[0];
            assert!(travel > 100.0, "{case}: three rows fold away: {travel}");
            assert_steady(&closing, &open, travel * 0.4, &format!("{case} closing"));

            press(&mut runtime, &header);
            let opening = sample(&mut runtime, &below, 40);
            assert!(opening[0][0] > shut[0], "{case}: opening starts at once");
            assert_eq!(opening.last().unwrap(), &open, "{case}: it lands open");
            assert_steady(&opening, &shut, travel * 0.4, &format!("{case} opening"));

            // Closed again partway, the rows turn back from where they are.
            press(&mut runtime, &header);
            let partway = sample(&mut runtime, &below, 4);
            press(&mut runtime, &header);
            let back = sample(&mut runtime, &below, 40);
            let mut turned = partway.clone();
            turned.extend(back);
            for pair in turned.windows(2) {
                assert!(
                    (pair[1][0] - pair[0][0]).abs() <= travel * 0.4,
                    "{case}: no jump as it turns back: {turned:?}"
                );
            }
            assert_eq!(turned.last().unwrap(), &open, "{case}: it lands open again");
        }
    }
}

#[test]
fn under_reduced_motion_a_folder_closes_and_opens_at_once() {
    let (mut state, folder, below) = window(TabSection::Regular, false);
    state.settings.reduce_motion = true;
    let header = format!("folder-{}", folder.raw());
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.frame(1.0);
    let open = top(&runtime, &below[0]);
    press(&mut runtime, &header);
    let closing = sample(&mut runtime, &below, 2);
    assert!(
        closing[0][0] < open - 100.0,
        "it shuts on the first frame: {closing:?}"
    );
    assert_eq!(closing[0], closing[1]);
    press(&mut runtime, &header);
    let opening = sample(&mut runtime, &below, 1);
    assert_eq!(opening[0][0], open);
}

#[test]
fn folder_rows_slide_as_one_under_the_header() {
    let (state, folder, below) = window(TabSection::Regular, false);
    let header = format!("folder-{}", folder.raw());
    let keys: Vec<_> = state
        .browser
        .folder_tabs(folder)
        .map(|tab| format!("tab-{}", tab.id().raw()))
        .collect();
    let mut runtime = Runtime::new(
        state,
        crate::ui::view,
        (1280.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.frame(1.0);
    let edge = top(&runtime, &header) + crate::ui::theme::ROW_HEIGHT;
    let spacing = top(&runtime, &below[0]) - top(&runtime, &keys[2]);
    for closing in [true, false] {
        press(&mut runtime, &header);
        let mut clipped = false;
        for frame in 0..30 {
            runtime.frame(1.0 / 60.0);
            let next = top(&runtime, &below[0]);
            let elements = runtime.elements();
            for (i, key) in keys.iter().enumerate() {
                let expected = next - (keys.len() - i) as f32 * spacing;
                let row = elements.iter().find(|e| e.key.as_ref() == Some(key));
                let visible = row.filter(|e| e.visible[3] > 0.5 && e.opacity > 0.01);
                let case = format!(
                    "closing={closing} frame={frame} {key} edge={edge} next={next} expected={expected} actual={:?}",
                    row.map(|e| (e.rect, e.visible, e.opacity))
                );
                if expected + crate::ui::theme::ROW_HEIGHT > edge + 1.0 {
                    assert!(visible.is_some(), "{case}");
                }
                if let Some(row) = visible {
                    assert!((row.rect[1] - expected).abs() < 1.0, "{case}");
                    assert!(row.visible[1] >= edge - 0.5, "{case}");
                    assert!(row.opacity >= 0.99, "{case}");
                    clipped |= row.rect[1] < edge - 1.0;
                }
            }
        }
        assert!(clipped);
    }
}
