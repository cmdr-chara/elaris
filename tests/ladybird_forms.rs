// SPDX-License-Identifier: GPL-3.0-only

use elaris::ladybird::{AuthenticationCredentials, Event, FormPicker, Key, KeyEvent, Ladybird};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

fn respond(mut stream: TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
    let Some(request) = lines.next() else { return };
    let headers: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
    let authenticated = headers
        .iter()
        .any(|line| line.eq_ignore_ascii_case("Authorization: Basic dGVzdDp0ZXN0"));
    let (status, extra, body) = match request.split_whitespace().nth(1) {
        Some("/form") if !authenticated => (
            "401 Unauthorized",
            "WWW-Authenticate: Basic realm=\"fixture\"\r\n",
            "",
        ),
        Some("/form") => (
            "200 OK",
            "Set-Cookie: session=1; Path=/\r\nSet-Cookie: persistent=1; Path=/; Max-Age=3600\r\n",
            r#"<!doctype html><input list="cities" oninput="document.title=this.value">
            <datalist id="cities"><option value="London"><option value="Oslo"></datalist>
            <script>document.querySelector('input').focus(); document.title="ready"</script>"#,
        ),
        Some("/picker") => (
            "200 OK",
            "",
            r#"<!doctype html><section id="promotion"><div id="repeat" style="height:100px">Sponsor</div></section><aside id="repeat"></aside>
            <script>setInterval(() => document.title = document.querySelector("div").offsetHeight ? "visible" : "hidden", 50)</script>"#,
        ),
        Some("/cookies") => (
            "200 OK",
            "",
            r#"<script>document.title = "cookies:" + document.cookie.split("; ").sort().join(",")</script>"#,
        ),
        _ => ("404 Not Found", "", ""),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\n{extra}Content-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

#[track_caller]
fn wait_for<T>(
    app: &mut Ladybird,
    events: &Receiver<Event>,
    mut take: impl FnMut(Event) -> Option<T>,
) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(value) = events.try_iter().find_map(&mut take) {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "expected page event did not arrive"
        );
        app.wait(Some(Duration::from_millis(20))).unwrap();
    }
}

#[test]
fn authentication_datalist_and_session_cookie_lifetime() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(|| respond(stream));
        }
    });
    let profile = tempfile::tempdir().unwrap();
    let resources =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/ladybird/Base/res");
    let start = |restore| {
        let (sender, events) = channel();
        let mut app = Ladybird::new_with_session(
            Some(&resources),
            profile.path(),
            restore,
            move |_, event| {
                let _ = sender.send(event);
            },
        )
        .unwrap();
        app.watch_extension_bindings();
        let bindings = wait_for(&mut app, &events, |event| match event {
            Event::ExtensionBindings(bindings) => Some(bindings),
            _ => None,
        });
        assert!(bindings.normal.is_empty() && bindings.private.is_empty());
        assert!(bindings.new_tab.is_none());
        let mut view = app.create_view(1, 60.0).unwrap();
        view.resize(800, 600, 1.0).unwrap();
        view.set_focus(true).unwrap();
        (app, view, events)
    };
    {
        let (mut app, mut view, events) = start(false);
        view.load(&format!("{origin}/form")).unwrap();
        let challenge = wait_for(&mut app, &events, |event| match event {
            Event::Authentication(request) => request,
            _ => None,
        });
        assert_eq!(challenge.origin, origin);
        view.reply_to_authentication(
            challenge.request_id,
            Some(&AuthenticationCredentials {
                username: "test".into(),
                password: "test".into(),
            }),
        )
        .unwrap();
        wait_for(&mut app, &events, |event| {
            matches!(event, Event::Title(s) if s == "ready").then_some(())
        });
        for pressed in [true, false] {
            view.key_event(KeyEvent {
                key: Key::Character('n'),
                pressed,
                modifiers: 0,
                repeat: false,
            })
            .unwrap();
        }
        let (request, option) = wait_for(&mut app, &events, |event| match event {
            Event::FormPicker(Some((request, FormPicker::Datalist { rows, .. })))
                if rows.len() == 1 && rows[0].value == "London" =>
            {
                Some((request, rows[0].id))
            }
            _ => None,
        });
        view.reply_to_picker(request, Some(option.to_string().as_bytes()))
            .unwrap();
        wait_for(&mut app, &events, |event| {
            matches!(event, Event::Title(s) if s == "London").then_some(())
        });
        view.load(&format!("{origin}/cookies")).unwrap();
        let title = wait_for(&mut app, &events, |event| match event {
            Event::Title(s) if s.starts_with("cookies:") => Some(s),
            _ => None,
        });
        assert_eq!(title, "cookies:persistent=1,session=1");
        view.load(&format!("{origin}/picker")).unwrap();
        let title_is = |expected: &str, app: &mut Ladybird| {
            wait_for(app, &events, |event| {
                matches!(event, Event::Title(s) if s == expected).then_some(())
            });
        };
        title_is("visible", &mut app);
        view.preview_element(Some([20, 16]), None).unwrap();
        view.pick_element(42, [20, 16]).unwrap();
        let path = wait_for(&mut app, &events, |event| match event {
            Event::PickedElement {
                request_id: 42,
                path,
            } => Some(path),
            _ => None,
        });
        let steps: serde_json::Value = serde_json::from_str(&path).unwrap();
        assert_eq!(steps[0]["tag"], "DIV");
        assert!(steps[0].get("id").is_none());
        assert_eq!(steps[1]["id"], "promotion");
        view.preview_element(None, Some(1)).unwrap();
        view.preview_element(None, None).unwrap();
        view.set_shields(true, &[], Some(c"127.0.0.1###promotion > div:nth-child(1)"))
            .unwrap();
        title_is("hidden", &mut app);
        view.set_shields(true, &[], Some(c"")).unwrap();
        title_is("visible", &mut app);
    }
    for (restore, expected) in [
        (true, "cookies:persistent=1,session=1"),
        (false, "cookies:persistent=1"),
        (true, "cookies:persistent=1"),
    ] {
        let (mut app, mut view, events) = start(restore);
        view.load(&format!("{origin}/cookies")).unwrap();
        let title = wait_for(&mut app, &events, |event| match event {
            Event::Title(s) if s.starts_with("cookies:") => Some(s),
            _ => None,
        });
        assert_eq!(title, expected);
    }
}
