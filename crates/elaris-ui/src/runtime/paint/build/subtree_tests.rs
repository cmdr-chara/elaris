//! Tests for isolated element-subtree pixel capture (`Tx::capture_subtree`,
//! `Runtime::capture_subtree_pixels`, `CpuPainter::capture_subtree`, and
//! `Renderer::capture_subtree_pixels`).

use crate::render::cpu_boot::{CpuPainter, Scene, Target};
use crate::{Color, Cx, El, Env, Pixels, Runtime, el, text};

#[test]
fn hosted_nodes_keep_tree_order_during_exits_and_after_removal() {
    let mut rt = Runtime::new(true, |&show, _| {
        el().size(320.0, 240.0)
            .child(el().key("before"))
            .child(el().key("host").size(120.0, 80.0)
                .children(show.then(|| el().key("leaving").transition(crate::Transition::opacity())))
                .child(el().key("middle").child(el().key("last"))))
            .child(el().key("sibling"))
    }, (320.0, 240.0), Env::new(true, 2.0));
    for step in 0..3 {
        if step == 1 { rt.update(|show, tx| { *show = false; tx.animated(); }); }
        rt.frame(if step == 1 { 0.016 } else { 1.0 });
        let core = rt.core();
        let root = core.live_named(None, "host").unwrap();
        let expected: Vec<_> = core.tree.nodes.iter().enumerate()
            .filter(|&(i, _)| core.tree.is_descendant(i, root)).map(|(_, node)| node.id).collect();
        assert_eq!(core.native_view_subtree("host"), expected);
        assert!(core.native_view_subtree("missing").is_empty());
    }
}

#[test]
fn isolated_passes_follow_nested_lifts_and_exits_even_after_releasing_scratch() {
    let mut rt = Runtime::new(true, |&show, _| {
        el().size(640.0, 480.0)
            .child(el().key("before").raise().size(30.0, 30.0))
            .child(el().key("panel").size(320.0, 200.0).raise()
                .child(el().key("first").size(120.0, 20.0).paint_order(5))
                .children(show.then(|| el().key("leaving").size(120.0, 20.0)
                    .fill(Color::WHITE).transition(crate::Transition::opacity())
                    .child(el().key("inside").size(8.0, 8.0).fill(Color::BLACK))))
                .child(el().key("nested").size(120.0, 20.0).raise()
                    .child(el().key("top").size(20.0, 20.0).raise()))
                .child(el().key("last").size(120.0, 20.0)))
            .child(el().key("after").raise().size(30.0, 30.0))
    }, (640.0, 480.0), Env::new(true, 2.0));
    rt.frame(0.0);
    for step in 0..3 {
        if step == 1 { rt.update(|show, tx| { *show = false; tx.animated(); }); }
        rt.frame(if step == 1 { 0.016 } else { 1.0 });
        if step == 1 { assert!(!rt.core().scene.exiting().is_empty()); }
        for release in [false, true] {
            if release { rt.core_mut().rest(); }
            let core = rt.core();
            assert!(!core.paint.layer_paint_order.is_empty());
            for root in 0..core.tree.nodes.len() {
                let expected = super::collect_subtree_order(&core.tree.nodes, &core.paint.layer_paint_order, root);
                assert_eq!(core.capture_order(root), expected, "step {step}, released {release}, root {root}");
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn repeated_glass_captures_reuse_storage_without_reusing_paint() {
    let mut rt = Runtime::new(true, |&show, cx| {
        let mut body = el().size(640.0, 480.0)
            .children(show.then(|| el().key("leaving").size(20.0, 20.0)
                .fill(Color::BLACK).transition(crate::Transition::opacity())));
        for (key, color) in [("light", Color::WHITE), ("dark", Color::BLACK)] {
            body = body.child(cx.native_glass(key, 12, el().size(120.0, 40.0)
                .child(el().size(32.0, 18.0).fill(color).paint_order(1))
                .child(el().size(16.0, 12.0).fill(color))));
        }
        body
    }, (640.0, 480.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt.frame(1.0);
    rt.update(|show, tx| { *show = false; tx.animated(); });
    rt.frame(0.016);
    let core = rt.core_mut();
    assert!(!core.scene.exiting().is_empty());
    let mut scratch = super::CaptureScratch::default();
    let light = core.prepare_subtree_capture("light").unwrap();
    let dark = core.prepare_subtree_capture("dark").unwrap();
    assert_ne!(bytemuck::cast_slice::<_, u8>(&light.instances), bytemuck::cast_slice::<_, u8>(&dark.instances));
    let warm = core.capture_with_scratch("light", &mut scratch).unwrap();
    scratch.recycle(warm);
    let start = crate::tooling::test_alloc::allocs();
    for (key, expected) in [("dark", &dark), ("light", &light)] {
        let next = core.capture_with_scratch(key, &mut scratch).unwrap();
        assert_eq!(next.origin_px, expected.origin_px);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&expected.instances), bytemuck::cast_slice::<_, u8>(&next.instances));
        scratch.recycle(next);
    }
    assert_eq!(crate::tooling::test_alloc::allocs() - start, 0);
}

#[test]
fn panel_order_matches_full_walk_during_removal_and_reordering() {
    for reordered in [false, true] {
        let mut rt = Runtime::new((true, reordered), |&(show, reordered), _| {
            el().size(640.0, 480.0)
                .child(el().key("panel").size(200.0, 120.0)
                    .child(el().key("row").paint_order(if reordered { 1 } else { 0 }))
                    .children(show.then(|| el().key("leaving").transition(crate::Transition::opacity())))
                    .child(el().key("last")))
                .child(el().key("sibling"))
        }, (640.0, 480.0), Env::new(true, 2.0));
        rt.frame(0.0);
        for step in 0..3 {
            if step == 1 { rt.update(|state, _| state.0 = false); }
            rt.frame(if step == 2 { 1.0 } else { 0.016 });
            let core = rt.core();
            for root in 0..core.tree.nodes.len() {
                assert_eq!(core.capture_order(root),
                    super::collect_subtree_order(&core.tree.nodes, &core.paint.layer_paint_order, root));
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn switching_glass_style_keeps_the_panel_and_its_paint() {
    use crate::GlassStyle;
    let mut rt = Runtime::new(GlassStyle::Frosted, |style, cx| {
        cx.glass_style(*style);
        cx.native_glass("panel", 12, el().size(160.0, 64.0)
            .child(el().size(140.0, 32.0).fill(Color::BLACK)))
    }, (320.0, 200.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let id = rt.core().native_glass_node("panel").unwrap();
    let first = rt.core_mut().prepare_subtree_capture("panel").unwrap();
    assert!(!first.instances.is_empty());
    for style in [GlassStyle::Liquid, GlassStyle::Frosted] {
        rt.update(|current, _| *current = style);
        rt.frame(0.016);
        assert_eq!(rt.core().glass_style(), style.resolved());
        assert_eq!(rt.core().native_glass_node("panel"), Some(id));
        let next = rt.core_mut().prepare_subtree_capture("panel").unwrap();
        assert_eq!(bytemuck::cast_slice::<_, u8>(&first.instances), bytemuck::cast_slice::<_, u8>(&next.instances));
    }
    rt.set_system_reduced_transparency(true);
    rt.frame(0.016);
    assert!(rt.core().native_glass().is_empty());
    assert!(rt.presented("panel").is_some());
}

fn pixel_at(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn isolated_scene_view(_: &(), _: &mut Cx<()>) -> El {
    // Bright-red root + bright-red sibling behind + positioned blue rounded card with white
    // child badge + bright-green overlapping overlay on top of the card.
    el().w_full()
        .h_full()
        .fill(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 })
        .child(
            el().absolute(0.0, 0.0)
                .size(200.0, 120.0)
                .fill(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }),
        )
        .child(
            el().key("card")
                .absolute(50.0, 30.0)
                .size(60.0, 40.0)
                .radius(12.0)
                .fill(Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 })
                .child(
                    el().absolute(20.0, 15.0)
                        .size(20.0, 10.0)
                        .fill(Color::WHITE),
                ),
        )
        .child(
            el().key("occluder")
                .absolute(45.0, 25.0)
                .size(70.0, 50.0)
                .fill(Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 }),
        )
}

fn assert_isolated_card_pixels(pixels: &Pixels, scale: u32) {
    let expected_w = 60 * scale;
    let expected_h = 40 * scale;
    assert_eq!(pixels.size(), (expected_w, expected_h));

    let checked = pixels.with_rgba(|w, h, rgba| {
        assert_eq!((w, h), (expected_w, expected_h));
        assert_eq!(rgba.len(), (expected_w * expected_h * 4) as usize);

        // Outer corner outside the 12pt rounded radius must be fully transparent:
        // neither the bright-red background nor the bright-green occluder may leak in.
        assert_eq!(pixel_at(rgba, w, 0, 0), [0, 0, 0, 0], "top-left corner must be transparent");
        assert_eq!(pixel_at(rgba, w, w - 1, 0), [0, 0, 0, 0], "top-right corner must be transparent");
        assert_eq!(pixel_at(rgba, w, 0, h - 1), [0, 0, 0, 0], "bottom-left corner must be transparent");
        assert_eq!(pixel_at(rgba, w, w - 1, h - 1), [0, 0, 0, 0], "bottom-right corner must be transparent");

        // Card interior outside the white child badge must be pure blue (no green occluder!).
        let blue_px = pixel_at(rgba, w, 10 * scale, 20 * scale);
        assert_eq!(blue_px, [0, 0, 255, 255], "card interior should be pure blue");

        // Inner child badge at local (20..40, 15..25) must be pure white.
        let white_px = pixel_at(rgba, w, 30 * scale, 20 * scale);
        assert_eq!(white_px, [255, 255, 255, 255], "child badge should be pure white");

        // No pixel anywhere in the isolated capture may contain red-only background or green-only occluder.
        for p in rgba.as_chunks::<4>().0 {
            if p[3] > 0 {
                let red_only = p[0] > 16 && p[1] < 8 && p[2] < 8;
                let green_only = p[1] > 16 && p[0] < 8 && p[2] < 8;
                assert!(!red_only, "red background leaked into isolated capture: {p:?}");
                assert!(!green_only, "green sibling overlay leaked into isolated capture: {p:?}");
            }
        }
    });
    assert!(checked.is_some(), "captured Pixels must contain RGBA data");
}

#[test]
fn subtree_capture_isolates_keyed_element_at_1x_and_2x() {
    for scale in [1.0f32, 2.0f32] {
        let mut rt = Runtime::new((), isolated_scene_view, (200.0, 120.0), Env::new(true, scale));
        rt.frame(0.0);
        let before_instances = rt.instances.clone();

        let pixels = rt.capture_subtree_pixels("card").expect("card capture must succeed");
        assert_isolated_card_pixels(&pixels, scale as u32);

        // Live frame instances must remain byte-for-byte intact.
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&rt.instances),
            bytemuck::cast_slice::<_, u8>(&before_instances),
            "subtree capture must not disturb live frame instances"
        );
    }
}

#[test]
fn cpu_painter_capture_subtree_preserves_retained_window_cache() {
    let mut rt = Runtime::new((), isolated_scene_view, (200.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);

    let mut painter = CpuPainter::new(2);
    let mut window_buf = vec![0u8; 200 * 120 * 4];
    let scene = Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (200, 120), rt.clear_color());
    let first = painter.paint(&scene, &mut Target::new(&mut window_buf, 200, 120)).unwrap();
    assert!(first.dirty_tiles > 0);

    // Capturing a subtree must work AND leave the retained window tile cache clean.
    let pixels = painter.capture_subtree(&mut rt, "card").expect("CpuPainter subtree capture");
    assert_isolated_card_pixels(&pixels, 1);

    let scene2 = Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (200, 120), rt.clear_color());
    let second = painter.paint(&scene2, &mut Target::new(&mut window_buf, 200, 120)).unwrap();
    assert_eq!(second.dirty_tiles, 0, "subtree capture must not invalidate CpuPainter tile cache");
}

#[test]
fn subtree_capture_errors_on_unbuilt_unmounted_and_zero_sized() {
    let mut rt = Runtime::new(
        (),
        |_, _| {
            el().w_full()
                .h_full()
                .child(el().key("zero").size(0.0, 0.0).fill(Color::WHITE))
                .child(el().key("flat").size(0.0, 24.0).fill(Color::WHITE))
                .child(el().key("ok").size(16.0, 16.0).fill(Color::WHITE))
        },
        (100.0, 100.0),
        Env::new(true, 1.0),
    );

    assert!(rt.capture_subtree_pixels("ok").is_err(), "capture before first frame must Err");

    rt.frame(0.0);
    assert!(rt.capture_subtree_pixels("missing").is_err(), "unmounted key must Err");
    assert!(rt.capture_subtree_pixels("").is_err(), "empty key must Err");
    assert!(rt.capture_subtree_pixels("zero").is_err(), "0x0 element must Err");
    assert!(rt.capture_subtree_pixels("flat").is_err(), "0x24 element must Err");
    assert_eq!(rt.capture_subtree_pixels("ok").unwrap().size(), (16, 16));
}

#[test]
fn tx_capture_subtree_delivers_isolated_pixels_and_errors_next_frame() {
    #[derive(Default)]
    struct App {
        ok_result: Option<Result<Pixels, String>>,
        err_result: Option<Result<Pixels, String>>,
    }

    let mut rt = Runtime::new(
        App::default(),
        |_: &App, _| {
            el().w_full()
                .h_full()
                .fill(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 })
                .child(
                    el().key("card")
                        .absolute(50.0, 30.0)
                        .size(60.0, 40.0)
                        .radius(12.0)
                        .fill(Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 })
                        .child(el().absolute(20.0, 15.0).size(20.0, 10.0).fill(Color::WHITE)),
                )
                .child(
                    el().absolute(45.0, 25.0)
                        .size(70.0, 50.0)
                        .fill(Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 }),
                )
        },
        (200.0, 120.0),
        Env::new(true, 2.0),
    );

    rt.frame(0.0);

    // Queue both a valid capture and a missing-key capture via Tx::capture_subtree.
    rt.update(|_, tx| {
        tx.capture_subtree("card", |s: &mut App, res, _| {
            s.ok_result = Some(res);
        });
        tx.capture_subtree("nonexistent", |s: &mut App, res, _| {
            s.err_result = Some(res);
        });
    });

    // Frame 1 builds and fulfills the captures; Frame 2 delivers the callbacks.
    rt.frame(0.0);
    assert!(rt.state.ok_result.is_none());
    rt.frame(0.0);

    let ok = rt.state.ok_result.as_ref().expect("ok callback must run");
    let pixels = ok.as_ref().expect("card capture must succeed");
    assert_isolated_card_pixels(pixels, 2);

    let err = rt.state.err_result.as_ref().expect("err callback must run");
    assert!(err.is_err(), "missing key must deliver Err");
}

#[test]
fn subtree_capture_ignores_ancestor_clip_and_ancestor_opacity() {
    // Parent clips to 10x10 and fades to 0.25, yet capturing the 40x30 child yields its full,
    // unfaded, unclipped 40x30 isolated pixels.
    let mut rt = Runtime::new(
        (),
        |_, _| {
            el().w_full().h_full().fill(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }).child(
                el().absolute(20.0, 20.0)
                    .size(10.0, 10.0)
                    .clip_soft(0.0)
                    .opacity(0.25)
                    .child(
                        el().key("item")
                            .size(40.0, 30.0)
                            .fill(Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 }),
                    ),
            )
        },
        (120.0, 120.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);

    let pixels = rt.capture_subtree_pixels("item").expect("clipped child capture");
    assert_eq!(pixels.size(), (40, 30));
    pixels.with_rgba(|w, _h, rgba| {
        // Pixel at (35, 25) is well outside the parent's 10x10 clip, yet fully blue and opaque!
        assert_eq!(pixel_at(rgba, w, 35, 25), [0, 0, 255, 255]);
        assert_eq!(pixel_at(rgba, w, 0, 0), [0, 0, 255, 255]);
    });
}

#[test]
fn subtree_capture_preserves_own_opacity_and_straight_alpha() {
    let mut rt = Runtime::new(
        (),
        |_, _| {
            el().w_full().h_full().fill(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }).child(
                el().key("translucent")
                    .absolute(10.0, 10.0)
                    .size(20.0, 20.0)
                    .fill(Color { r: 0.0, g: 0.0, b: 1.0, a: 0.5 }),
            )
        },
        (80.0, 80.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);

    let pixels = rt.capture_subtree_pixels("translucent").unwrap();
    assert_eq!(pixels.size(), (20, 20));
    pixels.with_rgba(|w, _h, rgba| {
        let p = pixel_at(rgba, w, 10, 10);
        // Straight-alpha RGBA8: RGB stays ~pure blue (255), alpha is ~128, zero red bleed.
        assert_eq!(p[0], 0, "no red bleed");
        assert_eq!(p[1], 0, "no green bleed");
        assert!(p[2] >= 250, "straight-alpha blue channel should stay near 255, got {p:?}");
        assert!(p[3].abs_diff(128) <= 2, "alpha should be ~128, got {p:?}");
    });
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn gpu_renderer_capture_subtree_isolates_keyed_element() {
    use crate::render::{Gpu, OFFSCREEN_FORMAT, Renderer};

    let Some(gpu) = Gpu::test_headless() else { return };
    let mut rt = Runtime::new((), isolated_scene_view, (200.0, 120.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

    let pixels = renderer
        .capture_subtree_pixels(&gpu.device, &gpu.queue, &mut rt, "card")
        .expect("GPU subtree capture must succeed");
    assert_isolated_card_pixels(&pixels, 2);
}

#[cfg(target_os = "macos")]
#[test]
fn native_glass_behind_a_modal_returns_to_the_dimmed_layer() {
    let mut rt = Runtime::new(false, |open: &bool, cx: &mut Cx<bool>| {
        let pill = cx.native_glass("pill", 12, el().size(44.0, 24.0).interactive_glass());
        el().w_full().h_full().child(pill).children(open.then(|| {
            el().modal(false, |open: &mut bool| *open = false)
                .child(cx.native_glass("dialog-glass", 12, el().size(60.0, 30.0)))
        }))
    }, (160.0, 80.0), Env::default());
    for open in [false, true, false] {
        rt.update(|state, _| *state = open);
        rt.frame(0.016);
        assert_eq!(rt.core().native_glass_node("pill").is_some(), !open);
        assert_eq!(rt.core().native_glass_node("dialog-glass").is_some(), open);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn native_glass_readiness_controls_each_subtree_independently() {
    fn view(second: &bool, cx: &mut Cx<bool>) -> El {
        let first = cx.native_glass_overlay("first", 12, crate::ColorScheme::Light, el().size(20.0, 20.0)
            .child(el().size(10.0, 10.0).fill(Color::WHITE)));
        let second = second.then(|| cx.native_glass("second", 12, el().absolute(25.0, 0.0)
            .size(20.0, 20.0).fill(Color::BLACK)));
        el().w_full().h_full().child(first).children(second)
    }

    let mut rt = Runtime::new(true, view, (80.0, 40.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let core = rt.core_mut();
    let first = core.native_glass_node("first").expect("first node");
    let second = core.native_glass_node("second").expect("second node");
    assert_eq!(core.native_glass(), &[("first", 12, crate::ColorScheme::Light), ("second", 12, crate::ColorScheme::System)]);
    assert!(core.is_glass_overlay("first"));
    assert!(!core.is_glass_overlay("second"));
    let fallback = core.instances.clone();
    assert_eq!(fallback.len(), 2);

    core.repaint_hosted_glass(vec![first]);
    assert_eq!(core.instances.len(), 1, "the failed second host still paints");
    let capture = core.prepare_subtree_capture("first").expect("isolated native draw");
    assert_eq!(capture.instances.len(), 1, "hosting does not suppress the isolated draw");
    core.repaint_hosted_glass(vec![first, second]);
    assert!(core.instances.is_empty(), "both ready hosts own their pixels");

    core.repaint_hosted_glass(vec![second]);
    assert_eq!(core.instances.len(), 1, "first host failed and paints immediately");
    core.repaint_hosted_glass(Vec::new());
    assert_eq!(bytemuck::cast_slice::<_, u8>(&core.instances), bytemuck::cast_slice::<_, u8>(&fallback), "teardown restores ordinary paint");

    rt.update(|second, _| *second = false);
    rt.frame(0.0);
    assert_eq!(rt.core().native_glass(), &[("first", 12, crate::ColorScheme::Light)]);
    assert!(rt.core().native_glass_node("second").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn native_glass_group_tracks_descendants_and_reuses_surviving_surface_identity() {
    #[derive(Default)]
    struct State {
        show_second: bool,
        spacing: f32,
        activations: u32,
    }

    fn view(state: &State, cx: &mut Cx<State>) -> El {
        let surface_action = cx.native_view("surface-action", crate::NativeButton::new("Inside glass"))
            .on_press(|state: &mut State| state.activations += 1);
        let first = cx.native_glass("group-first", 12, el().size(140.0, 32.0).child(surface_action));
        let second = state.show_second.then(|| cx.native_glass("group-second", 12, el().absolute(40.0, 0.0).size(24.0, 24.0)));
        let control = cx.native_view("group-action", crate::NativeButton::new("Action"))
            .on_press(|state: &mut State| state.activations += 1);
        let group = crate::GlassGroup::new().spacing(state.spacing)
            .children([first].into_iter().chain(second).chain([control]));
        cx.native_glass_group("shared", group).w_full().h_full()
    }

    let mut rt = Runtime::new(State { show_second: true, spacing: 32.0, activations: 0 }, view, (100.0, 40.0), Env::default());
    rt.frame(0.0);
    let first = rt.core().native_glass_node("group-first").expect("first glass node");
    let second = rt.core().native_glass_node("group-second").expect("second glass node");
    let control = rt.core().native_view_node("group-action").expect("group control");
    let surface_action = rt.core().native_view_node("surface-action").expect("surface control");
    assert_eq!(rt.core().native_glass_groups(), &[("shared".to_owned(), 32.0)]);
    assert_eq!(rt.core().native_glass_group_for_node(first), Some(("shared", 32.0)));
    assert_eq!(rt.core().native_glass_group_for_node(second), Some(("shared", 32.0)));
    assert_eq!(rt.core().native_glass_group_for_node(control), Some(("shared", 32.0)));
    assert_eq!(rt.core().native_glass_ancestor_for_node(surface_action), Some("group-first"));
    assert_eq!(rt.core().native_glass_ancestor_for_node(control), None);
    assert!(rt.core_mut().queue_native_press("group-action"));
    rt.frame(0.01);
    assert_eq!(rt.state.activations, 1, "grouped native controls dispatch through shared Rust state");

    rt.update(|state, _| {
        state.show_second = false;
        state.spacing = 56.0;
    });
    rt.frame(0.02);
    assert_eq!(rt.core().native_glass_node("group-first"), Some(first));
    assert!(rt.core().native_glass_node("group-second").is_none());
    assert_eq!(rt.core().native_glass_groups(), &[("shared".to_owned(), 56.0)]);
    assert_eq!(rt.core().native_glass_group_for_node(first), Some(("shared", 56.0)));
    assert_eq!(rt.core().native_glass_ancestor_for_node(surface_action), Some("group-first"));
}

#[cfg(target_os = "macos")]
#[test]
fn native_glass_groups_resolve_independently() {
    fn view(_: &(), cx: &mut Cx<()>) -> El {
        let left = cx.native_glass("independent-left", 16, el().size(30.0, 30.0));
        let right = cx.native_glass("independent-right", 16, el().size(30.0, 30.0));
        let first = cx.native_glass_group("group-left", crate::GlassGroup::new().spacing(10.0).children([left]));
        let second = cx.native_glass_group("group-right", crate::GlassGroup::new().spacing(20.0).children([right]));
        el().w_full().h_full().children([first, second])
    }

    let mut rt = Runtime::new((), view, (100.0, 50.0), Env::default());
    rt.frame(0.0);
    let left = rt.core().native_glass_node("independent-left").expect("left surface");
    let right = rt.core().native_glass_node("independent-right").expect("right surface");
    assert_eq!(rt.core().native_glass_group_for_node(left), Some(("group-left", 10.0)));
    assert_eq!(rt.core().native_glass_group_for_node(right), Some(("group-right", 20.0)));
}

#[cfg(target_os = "macos")]
#[test]
fn native_glass_and_group_lifecycle_returns_to_baseline_after_one_thousand_cycles() {
    fn view(mounted: &bool, cx: &mut Cx<bool>) -> El {
        if !mounted {
            return el();
        }
        let surface = cx.native_glass("stress-surface", 16, el().size(30.0, 30.0));
        cx.native_glass_group("stress-group", crate::GlassGroup::new().spacing(12.0).children([surface]))
    }

    let mut rt = Runtime::new(false, view, (100.0, 50.0), Env::default());
    for iteration in 0..1_000 {
        rt.update(|mounted, _| *mounted = true);
        rt.frame(iteration as f64 * 0.02);
        assert_eq!(rt.core().native_glass(), &[("stress-surface", 16, crate::ColorScheme::System)]);
        assert_eq!(rt.core().native_glass_groups().len(), 1);

        rt.update(|mounted, _| *mounted = false);
        rt.frame(iteration as f64 * 0.02 + 0.01);
        assert!(rt.core().native_glass().is_empty());
        assert!(rt.core().native_glass_groups().is_empty());
        assert!(rt.core().native_glass_node("stress-surface").is_none());
    }
}

#[test]
fn glass_group_fallback_keeps_ordinary_layout_children_available() {
    fn view(_: &(), cx: &mut Cx<()>) -> El {
        let content = text("Accessible fallback").key("group-fallback-child").size(140.0, 28.0);
        cx.native_glass_group("fallback-group", crate::GlassGroup::new().spacing(-12.0).children([content]))
            .w_full().h_full()
    }

    let mut rt = Runtime::new((), view, (180.0, 60.0), Env::default());
    rt.frame(0.0);
    assert!(rt.find("group-fallback-child").is_some(), "group fallback retains its ordinary child layout");
}

#[test]
fn hosted_subtree_commands_match_ordinary_paint_at_translated_retina_positions() {
    fn view(_: &(), _cx: &mut Cx<()>) -> El {
        let row = el().key("suggestion").absolute(23.0, 17.0).size(190.0, 48.0)
            .clip_rounded(12.0)
            .child(el().size(190.0, 48.0).radius(12.0)
                .fill(Color { r: 0.72, g: 0.78, b: 0.9, a: 0.35 }))
            .child(el().absolute(8.0, 8.0).size(24.0, 24.0).radius(6.0)
                .fill(Color { r: 0.18, g: 0.42, b: 0.82, a: 1.0 }))
            .child(el().absolute(40.0, 5.0).size(142.0, 18.0).clip_rounded(3.0)
                .child(text("Example suggestion with clipped primary text").color(Color::BLACK)))
            .child(el().absolute(40.0, 25.0).size(120.0, 16.0).clip_rounded(3.0)
                .child(text("example.com/path").color(Color { r: 0.3, g: 0.3, b: 0.3, a: 1.0 })));
        #[cfg(target_os = "macos")]
        let row = _cx.native_glass("suggestion", 12, row);
        el().w_full().h_full().child(row)
    }

    for scale in [1.0, 2.0] {
        let mut rt = Runtime::new((), view, (320.0, 160.0), Env::new(true, scale));
        rt.frame(0.0);
        let ordinary = rt.core().instances.clone();
        let capture = rt.core_mut().prepare_subtree_capture("suggestion").unwrap();
        let mut ordinary_local = ordinary;
        for command in &mut ordinary_local {
            command.translate(-capture.origin_px[0], -capture.origin_px[1]);
        }
        assert_eq!(capture.size, ((190.0 * scale) as u32, (48.0 * scale) as u32));
        assert_eq!(bytemuck::cast_slice::<_, u8>(&capture.instances),
            bytemuck::cast_slice::<_, u8>(&ordinary_local),
            "hosted commands must preserve ordinary paint, clips, and glyph positions at scale {scale}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn native_glass_capture_uses_native_material_and_parent_pass_keeps_fallback_decoration() {
    fn view(_: &(), cx: &mut Cx<()>) -> El {
        let panel = cx.native_glass(
            "panel",
            12,
            el().size(40.0, 30.0)
                .radius(12.0)
                .fill(Color::WHITE)
                .system_material(crate::SystemMaterial::Glass)
                .backdrop_blur(8.0)
                .border(1.0, Color::BLACK)
                .shadow(0.0, 8.0, Color::BLACK)
                .child(el().size(20.0, 10.0).fill(Color::WHITE)),
        );
        el().w_full().h_full().child(panel)
    }

    let mut rt = Runtime::new((), view, (80.0, 60.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let node = rt.core().native_glass_node("panel").expect("panel node");
    let fallback = rt.core().instances.clone();
    let backdrop = fallback
        .iter()
        .find(|instance| instance.kind() == Some(crate::render::Kind::BackdropBlur))
        .expect("the fallback blurs the parent drawable");
    assert!(fallback.len() > 1, "the fallback also paints panel content");
    assert_eq!(rt.system_materials().len(), 1, "the parent fallback retains its material");

    let capture = rt
        .core_mut()
        .prepare_subtree_capture("panel")
        .expect("glass content capture");
    assert_eq!(capture.instances.len(), 1, "the intentional child highlight remains painted");
    assert_eq!(capture.instances[0].rect[2..], [20.0, 10.0], "child geometry is preserved");

    rt.core_mut().repaint_hosted_glass(vec![node]);
    assert_eq!(rt.core().instances.len(), 1, "the parent retains only the backdrop blur");
    assert_eq!(
        bytemuck::bytes_of(&rt.core().instances[0]),
        bytemuck::bytes_of(backdrop),
        "hosting must not change what part of the parent drawable is blurred",
    );
    assert!(rt.system_materials().is_empty(), "the hosted pass does not stack a second material view");
    rt.core_mut().repaint_hosted_glass(Vec::new());
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&rt.core().instances),
        bytemuck::cast_slice::<_, u8>(&fallback),
        "a failed host restores the themed fallback",
    );
}

#[test]
fn captured_focused_field_paints_its_caret() {
    use crate::{TextEdit, TextStyle, col, text_input};
    const CARET: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    let mut edit = TextEdit::new("");
    edit.focused = true;
    let mut rt = Runtime::new(
        edit,
        |edit: &TextEdit, _: &mut Cx<TextEdit>| {
            col().key("root").size(240.0, 80.0).child(
                text_input(edit, TextStyle::new(14.0, 400.0))
                    .key("field")
                    .label("field")
                    .size(200.0, 40.0)
                    .caret(CARET, CARET)
                    .on_edit(|edit: &mut TextEdit| edit),
            )
        },
        (240.0, 80.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let capture = rt.core_mut().prepare_subtree_capture("root").unwrap();
    let carets = capture
        .instances
        .iter()
        .filter(|q| q.fill.iter().zip([1.0, 0.0, 0.0, 1.0]).all(|(a, b)| (a - b).abs() < 0.02))
        .count();
    assert_eq!(carets, 1);
}

#[cfg(target_os = "macos")]
#[test]
fn a_second_glass_panel_does_not_drop_the_first_panels_caret() {
    use crate::{TextEdit, TextStyle, text_input};
    let mut edit = TextEdit::new("");
    edit.focused = true;
    let mut rt = Runtime::new(edit, |edit: &TextEdit, cx| {
        let field = text_input(edit, TextStyle::new(14.0, 400.0))
            .key("field").label("field").size(120.0, 40.0)
            .on_edit(|edit: &mut TextEdit| edit);
        let first = cx.native_glass("first", 8, el().size(150.0, 45.0).child(field));
        let last = cx.native_glass("last", 8, el().size(150.0, 45.0).fill(Color::BLACK));
        crate::col().size(150.0, 90.0).child(first).child(last)
    }, (150.0, 90.0), Env::new(true, 1.0));
    rt.window_focus(true);
    rt.frame(0.0);
    let core = rt.core_mut();
    core.repaint_hosted_glass(vec![core.native_glass_node("first").unwrap(), core.native_glass_node("last").unwrap()]);
    core.prepare_subtree_capture("first").unwrap();
    assert!(core.paint.caret_blink_captured);
    core.prepare_subtree_capture("last").unwrap();
    assert!(core.paint.caret_blink_captured);
    core.begin_glass_captures();
    core.prepare_subtree_capture("last").unwrap();
    assert!(!core.paint.caret_blink_captured);
}

#[cfg(target_os = "macos")]
#[test]
fn hosted_glass_caret_keeps_blinking() {
    use crate::{TextEdit, TextStyle, col, text_input};
    const CARET: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    let mut edit = TextEdit::new("");
    edit.focused = true;
    let mut rt = Runtime::new(
        edit,
        |edit: &TextEdit, cx: &mut Cx<TextEdit>| {
            cx.native_glass("root", 8, col().size(240.0, 80.0).child(
                text_input(edit, TextStyle::new(14.0, 400.0))
                    .key("field")
                    .label("field")
                    .size(200.0, 40.0)
                    .caret(CARET, CARET)
                    .on_edit(|edit: &mut TextEdit| edit),
            ))
        },
        (240.0, 80.0),
        Env::new(true, 1.0),
    );
    rt.window_focus(true);
    let carets_at = |rt: &mut Runtime<TextEdit>, dt: f64| {
        rt.frame(dt);
        let capture = rt.core_mut().prepare_subtree_capture("root").unwrap();
        capture
            .instances
            .iter()
            .filter(|q| q.fill.iter().zip([1.0, 0.0, 0.0, 1.0]).all(|(a, b)| (a - b).abs() < 0.02))
            .count()
    };
    assert_eq!(carets_at(&mut rt, 0.0), 1);
    // The main pass paints no caret of its own, yet the captured one still blinks off and on.
    assert_eq!(carets_at(&mut rt, 0.6), 0);
    assert_eq!(carets_at(&mut rt, 0.1), 0);
    assert_eq!(carets_at(&mut rt, 0.5), 1);
}
