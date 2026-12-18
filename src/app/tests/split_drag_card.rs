// SPDX-License-Identifier: GPL-3.0-only

use elaris_ui::{Env, Runtime};

use super::*;

/// The labels drawn in the dragged card, which stands for the whole split pair.
fn card_labels(runtime: &Runtime<AppState>) -> Vec<String> {
    let card = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("tab-drag-visual"))
        .expect("the drag card is visible")
        .rect;
    let inside = |[x, y, w, h]: [f32; 4]| {
        x >= card[0] - 0.5
            && y >= card[1] - 0.5
            && x + w <= card[0] + card[2] + 0.5
            && y + h <= card[1] + card[3] + 0.5
    };
    let mut labels: Vec<_> = runtime
        .elements()
        .into_iter()
        .filter(|element| element.opacity > 0.1 && inside(element.rect))
        .filter_map(|element| element.text)
        .collect();
    labels.sort();
    labels
}

#[test]
fn the_card_dragged_for_a_put_away_split_pair_shows_both_tabs() {
    let mut state = AppState::new(Some("one.example"));
    let first = state.browser.active_tab().unwrap().id();
    let second = state.browser.open_tab("two.example").unwrap();
    let third = state.browser.open_tab("three.example").unwrap();
    let fourth = state.browser.open_tab("four.example").unwrap();
    for (id, title) in [
        (first, "Alpha"),
        (second, "Bravo"),
        (third, "Charlie"),
        (fourth, "Delta"),
    ] {
        state.browser.tab_mut(id).unwrap().title = title.into();
    }
    state.activate(first);
    state.place_split_tab(second, 1);
    state.activate(third);
    state.place_split_tab(fourth, 1);
    assert_eq!(state.browser.splits().count(), 2);

    let mut runtime = Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    let [x, y, w, h] = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(&format!("tab-{}", first.raw())))
        .expect("the pair's row")
        .rect;
    let [x, y] = [x + w / 2.0, y + h / 2.0];
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + 30.0, y);
    runtime.frame(0.016);
    runtime.pointer_move(x + 60.0, y + 40.0);
    runtime.frame(0.032);
    assert_eq!(card_labels(&runtime), ["Alpha", "Bravo"]);
}

#[test]
fn a_split_pair_drags_to_a_new_place_from_either_pane() {
    for pane in 0..2 {
        let mut state = AppState::new(Some("one.example"));
        let first = state.browser.active_tab().unwrap().id();
        let second = state.browser.open_tab("two.example").unwrap();
        let third = state.browser.open_tab("three.example").unwrap();
        let fourth = state.browser.open_tab("four.example").unwrap();
        state.activate(first);
        state.place_split_tab(second, 1);
        state.activate(third);
        let pressed = [first, second][pane];

        let mut runtime =
            Runtime::new(state, crate::ui::view, (960.0, 640.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        let (x, y) = runtime.find(&format!("tab-{}", pressed.raw())).unwrap();
        let (_, below) = runtime.find(&format!("tab-{}", fourth.raw())).unwrap();
        runtime.pointer_move(x, y);
        runtime.pointer_down(x, y);
        runtime.frame(0.016);
        runtime.pointer_move(x, y + 8.0);
        runtime.frame(0.016);
        for step in 1..=20 {
            let to = y + 8.0 + (below - y - 8.0) * step as f32 / 20.0;
            runtime.pointer_move(x, to);
            runtime.frame(0.016);
            assert!(
                runtime.state.tab_drag.is_dragging(),
                "pane {pane}: the drag holds at step {step}"
            );
        }
        // Aim past the last tab's middle where it shows now, with the pair lifted out.
        for _ in 0..30 {
            runtime.frame(0.016);
        }
        let (_, last) = runtime.find(&format!("tab-{}", fourth.raw())).unwrap();
        runtime.pointer_move(x, last + 6.0);
        runtime.frame(0.016);
        assert!(runtime.state.tab_drag.is_dragging(), "pane {pane}");
        runtime.pointer_up(x, last + 6.0);
        for _ in 0..60 {
            runtime.frame(0.016);
        }
        let order: Vec<_> = runtime
            .state
            .browser
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .collect();
        assert_eq!(
            order,
            [third, fourth, first, second],
            "pane {pane}: the pair lands past the last tab"
        );
    }
}
