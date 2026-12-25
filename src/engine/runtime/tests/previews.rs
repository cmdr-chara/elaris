// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use elaris::engine_api::KeyEvent;
use std::sync::atomic::Ordering;

fn static_page(profile: &Path, html: &str) -> (Runtime, TabId, Surface) {
    let (mut runtime, _) = Runtime::start(profile.to_owned(), None).unwrap();
    let file = profile.join("preview.html");
    std::fs::write(&file, html).unwrap();
    let tab = TabId::from_raw(1);
    let surface = Surface::default();
    surface.request_preview_invalidation();
    for command in [
        Command::Open(tab, surface.clone(), false, 60.0.into(), 0),
        Command::View(
            tab,
            ViewCommand::Resize {
                width: 640,
                height: 360,
                scale: 1.0,
            },
        ),
        Command::View(tab, ViewCommand::Load(format!("file://{}", file.display()))),
    ] {
        assert!(runtime.apply(command).is_none());
    }
    (runtime, tab, surface)
}

const TWO_COLOURS: &str = "<!doctype html><style>html{scrollbar-width:none}body{margin:0;background:#0080ff;height:300vh}header{background:#ff8000;height:100vh}</style><header></header>";

const ORANGE: [u8; 3] = [255, 128, 0];
const BLUE: [u8; 3] = [0, 128, 255];

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a built Ladybird bridge and Metal"]
fn continuous_remote_scroll_limits_snapshots_and_refreshes_after_stopping() {
    let profile = tempfile::tempdir().unwrap();
    let (mut runtime, tab, surface) = static_page(profile.path(), TWO_COLOURS);
    assert!(surface.gpu.is_some());
    assert!(
        runtime
            .apply(Command::View(tab, ViewCommand::HostLayer(true)))
            .is_none()
    );
    let top = || surface.top_edge.load(Ordering::Relaxed).to_be_bytes()[1..].to_vec();
    let until = Instant::now() + Duration::from_secs(8);
    while top() != ORANGE {
        assert!(Instant::now() < until);
        runtime
            .ladybird
            .wait(Some(Duration::from_millis(20)))
            .unwrap();
        runtime.handle_events();
    }
    let start = Instant::now();
    let mut sent = 0;
    let mut snapshots = 0;
    let mut paints = 0;
    while start.elapsed() < Duration::from_secs(3) {
        let next = start + Duration::from_secs_f64(sent as f64 / 60.0);
        if Instant::now() >= next {
            let event = crate::runtime::input::wheel(
                [120.0, 120.0],
                [0.0, -3.0],
                true,
                elaris::engine_api::WheelPhase::Ongoing,
                1.0,
            );
            assert!(
                runtime
                    .apply(Command::View(tab, ViewCommand::Mouse(event)))
                    .is_none()
            );
            sent += 1;
        }
        let wait = (start + Duration::from_secs_f64(sent as f64 / 60.0))
            .saturating_duration_since(Instant::now());
        runtime.ladybird.wait(Some(wait)).unwrap();
        for (_, event) in runtime.events.borrow().iter() {
            snapshots += usize::from(matches!(event, Event::Snapshot { .. }));
            paints += usize::from(matches!(event, Event::ReadyToPaint));
        }
        runtime.handle_events();
    }
    eprintln!("{sent} deltas, {paints} paints, {snapshots} snapshots");
    assert!(paints > 60);
    assert!(snapshots <= 4);
    let until = Instant::now() + Duration::from_secs(1);
    loop {
        assert!(Instant::now() < until);
        runtime
            .ladybird
            .wait(Some(Duration::from_millis(20)))
            .unwrap();
        let captured = runtime
            .events
            .borrow()
            .iter()
            .any(|(_, event)| matches!(event, Event::Snapshot { frame: Some(_), .. }));
        runtime.handle_events();
        if captured && top() == BLUE {
            break;
        }
    }
    runtime.close();
}

fn press(key: Key) -> ViewCommand {
    ViewCommand::Key(KeyEvent {
        key,
        pressed: true,
        modifiers: 0,
        repeat: false,
    })
}

fn check_scrolls(
    steps: impl IntoIterator<Item = (&'static str, ViewCommand, [u8; 3])>,
    after_idle: bool,
) {
    let profile = tempfile::tempdir().unwrap();
    let (mut runtime, tab, surface) = static_page(profile.path(), TWO_COLOURS);
    let mut preview = None;
    let mut queued = false;
    let (done, signal) = std::sync::mpsc::channel::<()>();
    let wake = runtime.waker().unwrap();
    let until = Instant::now() + Duration::from_secs(6);
    let guard = std::thread::spawn(move || {
        if signal.recv_timeout(until.saturating_duration_since(Instant::now()))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            wake.wake();
        }
    });
    let collect = |runtime: &mut Runtime, preview: &mut Option<Thumbnail>| {
        for update in runtime.handle_events() {
            if let Update::Thumbnail(id, thumbnail) = update {
                assert_eq!(id, tab);
                *preview = Some(thumbnail);
            }
        }
    };
    let steps = steps
        .into_iter()
        .map(|(step, command, rgb)| (step, Some(command), rgb));
    for (step, command, rgb) in std::iter::once(("initial", None, ORANGE)).chain(steps) {
        if let Some(command) = command {
            if after_idle {
                let settled = Instant::now() + Duration::from_millis(300);
                while Instant::now() < settled {
                    runtime
                        .ladybird
                        .wait(Some(Duration::from_millis(25)))
                        .unwrap();
                    collect(&mut runtime, &mut preview);
                }
                assert!(runtime.previews.refresh_timeout().is_none());
                runtime
                    .events
                    .borrow_mut()
                    .push((tab.raw(), Event::ReadyToPaint));
            }
            assert!(runtime.apply(Command::View(tab, command)).is_none());
            if after_idle {
                collect(&mut runtime, &mut preview);
                queued |= runtime.previews.refresh_timeout().is_some();
            }
        }
        let [r, g, b] = rgb;
        loop {
            assert!(Instant::now() < until, "timed out before {step}");
            runtime.wait().unwrap();
            collect(&mut runtime, &mut preview);
            queued |= runtime.previews.refresh_timeout().is_some();
            let top = surface.top_edge.load(Ordering::Relaxed).to_be_bytes();
            let edge = surface.background.load(Ordering::Relaxed).to_be_bytes();
            let pixels = preview
                .as_ref()
                .and_then(|thumbnail| thumbnail.get(&surface))
                .and_then(|pixels| {
                    pixels.with_rgba(|w, h, rgba| {
                        let mid = ((h / 2) * w + w / 2) as usize * 4;
                        [0, mid].map(|i| [rgba[i], rgba[i + 1], rgba[i + 2]])
                    })
                });
            if Instant::now() >= until {
                let view = &mut runtime.views.get_mut(&tab).unwrap().view;
                let frame = view.frame().unwrap().unwrap();
                let data = view.copy_frame(&frame).unwrap();
                panic!(
                    "{step}: expected {rgb:?}, page {:?}, preview {pixels:?}, top {top:?}, edge {edge:?}, queued {:?}",
                    &data[..4],
                    runtime.previews.refresh_timeout(),
                );
            }
            if pixels == Some([rgb; 2]) && top == [1, r, g, b] && edge == top {
                assert!(runtime.previews.refresh_timeout().is_none());
                break;
            }
        }
    }
    drop(done);
    guard.join().unwrap();
    assert!(queued);
    runtime.close();
}

#[test]
#[ignore = "requires a built Ladybird bridge and helper processes"]
fn a_paint_queued_before_a_scroll_after_idle_does_not_consume_its_preview() {
    check_scrolls(
        [
            ("End", press(Key::End), BLUE),
            ("Home", press(Key::Home), ORANGE),
        ],
        true,
    );
}

#[test]
#[ignore = "requires a built Ladybird bridge and helper processes"]
fn a_short_scroll_refreshes_the_preview_and_both_page_edges_on_a_static_page() {
    let wheel = |dy| {
        ViewCommand::Mouse(crate::runtime::input::wheel(
            [120.0, 120.0],
            [0.0, dy],
            true,
            Default::default(),
            1.0,
        ))
    };
    check_scrolls(
        [
            ("wheel down", wheel(-630.0), BLUE),
            ("wheel up", wheel(630.0), ORANGE),
            ("End", press(Key::End), BLUE),
            ("Home", press(Key::Home), ORANGE),
        ],
        false,
    );
}

fn take_snapshot(runtime: &mut Runtime, tab: TabId) -> Event {
    runtime
        .views
        .get_mut(&tab)
        .unwrap()
        .request_snapshot()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        runtime
            .ladybird
            .wait(Some(Duration::from_millis(25)))
            .unwrap();
        let mut events = runtime.events.borrow_mut();
        if let Some(i) = events.iter().position(|(id, e)| {
            *id == tab.raw() && matches!(e, Event::Snapshot { frame: Some(_), .. })
        }) {
            return events.remove(i).1;
        }
        assert!(Instant::now() < until, "no pre-resize snapshot");
    }
}

const RESPONSIVE: &str = "<!doctype html><style>html{background:#ff8000}@media(min-width:800px){html{background:#0080ff}}</style>";

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a built Ladybird bridge and CoreAnimation remote layers"]
fn remote_layer_previews_follow_resize_even_with_an_older_paint_in_the_queue() {
    let profile = tempfile::tempdir().unwrap();
    let (mut runtime, tab, surface) = static_page(profile.path(), RESPONSIVE);
    assert!(surface.gpu.is_some());
    assert!(
        runtime
            .apply(Command::View(tab, ViewCommand::HostLayer(true)))
            .is_none()
    );
    let mut hosted = false;
    for (width, rgb) in [(640, ORANGE), (960, BLUE), (720, ORANGE)] {
        if width != 640 {
            runtime
                .events
                .borrow_mut()
                .push((tab.raw(), Event::ReadyToPaint));
            let size = ViewCommand::Resize {
                width,
                height: 360,
                scale: 1.0,
            };
            assert!(runtime.apply(Command::View(tab, size)).is_none());
            runtime.handle_events();
        }
        let until = Instant::now() + Duration::from_secs(if width == 640 { 8 } else { 2 });
        loop {
            runtime
                .ladybird
                .wait(Some(Duration::from_millis(25)))
                .unwrap();
            for update in runtime.handle_events() {
                if let Update::Tab(_, TabUpdate::RemoteLayer(id)) = update {
                    hosted = id != 0;
                }
            }
            let top = surface.top_edge.load(Ordering::Relaxed).to_be_bytes();
            let edge = surface.background.load(Ordering::Relaxed).to_be_bytes();
            if hosted && top[1..] == rgb && edge == top {
                break;
            }
            if Instant::now() >= until {
                let snapshot = take_snapshot(&mut runtime, tab);
                let Event::Snapshot { edge_color, .. } = snapshot else {
                    unreachable!()
                };
                panic!(
                    "{width}: hosted {hosted}, snapshot {edge_color:?}, top {top:?}, edge {edge:?}"
                );
            }
        }
    }
    runtime.close();
}

#[test]
#[ignore = "requires a built Ladybird bridge and helper processes"]
fn a_queued_paint_from_before_resize_cannot_consume_the_new_preview() {
    let profile = tempfile::tempdir().unwrap();
    let (mut runtime, tab, surface) = static_page(profile.path(), RESPONSIVE);
    for (width, scale, rgb) in [
        (640, 1.0, ORANGE),
        (1760, 2.0, BLUE),
        (960, 2.0, ORANGE),
        (1800, 2.0, BLUE),
        (1120, 2.0, ORANGE),
    ] {
        let delayed = (width == 1760).then(|| take_snapshot(&mut runtime, tab));
        if width != 640 {
            runtime
                .events
                .borrow_mut()
                .push((tab.raw(), Event::ReadyToPaint));
            let resize = ViewCommand::Resize {
                width,
                height: 720,
                scale,
            };
            assert!(runtime.apply(Command::View(tab, resize)).is_none());
            runtime.handle_events();
        }
        let [r, g, b] = rgb;
        let mut until = Instant::now() + Duration::from_secs(8);
        loop {
            runtime
                .ladybird
                .wait(Some(Duration::from_millis(50)))
                .unwrap();
            runtime.handle_events();
            let view = &mut runtime.views.get_mut(&tab).unwrap().view;
            let top = surface.top_edge.load(Ordering::Relaxed).to_be_bytes();
            let edge = surface.background.load(Ordering::Relaxed).to_be_bytes();
            let frame = view.frame().unwrap();
            if frame
                .as_ref()
                .is_some_and(|frame| frame.width == width as u32 && frame.scale == scale)
            {
                if top == [1, r, g, b] && edge == top {
                    break;
                }
                until = until.min(Instant::now() + Duration::from_secs(2));
            }
            if Instant::now() >= until {
                let frame = frame.unwrap();
                let bytes = view.copy_frame(&frame).unwrap();
                panic!(
                    "{width} at {scale}x: got {} at {}x, page {:?}, top {top:?}, edge {edge:?}",
                    frame.width,
                    frame.scale,
                    &bytes[..4]
                );
            }
        }
        if let Some(event) = delayed {
            runtime.events.borrow_mut().push((tab.raw(), event));
            runtime.handle_events();
            for edge in [&surface.top_edge, &surface.background] {
                assert_eq!(edge.load(Ordering::Relaxed).to_be_bytes(), [1, r, g, b]);
            }
        }
    }
    runtime.close();
}
