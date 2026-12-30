//! The tests of the module. They use a server on this computer, never publik's.
use super::*;
use std::io::Read;

/// The page and the step are on one screen: their tests run one after the other.
static SCREEN: Mutex<()> = Mutex::new(());

/// Takes one report and gives `answer`. Gives back the whole request.
fn server(code: &str, answer: &str) -> (String, std::thread::JoinHandle<Vec<u8>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/api/report", l.local_addr().unwrap());
    let reply = format!("HTTP/1.1 {code}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}", answer.len());
    (
        url,
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (mut all, mut part) = (Vec::new(), [0; 65536]);
            loop {
                let n = s.read(&mut part).unwrap();
                all.extend(&part[..n]);
                let head = String::from_utf8_lossy(&all).to_lowercase();
                let length = head
                    .split("content-length: ")
                    .nth(1)
                    .and_then(|t| t.lines().next()?.trim().parse::<usize>().ok());
                let body = all
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map(|p| all.len() - p - 4);
                if n == 0 || body.is_some() && body >= length {
                    break;
                }
            }
            s.write_all(reply.as_bytes()).unwrap();
            all
        }),
    )
}

fn has(all: &[u8], part: &str) -> bool {
    all.windows(part.len()).any(|w| w == part.as_bytes())
}

#[test]
fn cleaning_takes_out_paths_names_and_tokens() {
    for (dirty, good) in [
        (
            "Could not open /Users/ann/My Thesis/draft 3.psd: permission denied",
            "Could not open [path]: permission denied",
        ),
        (
            "Could not open '/home/ann/a b.psd' again",
            "Could not open [name] again",
        ),
        (
            r"C:\Users\Ann Lee\x.psd: No such file (os error 2)",
            "[path]: No such file (os error 2)",
        ),
        (r"at \\server\share\x and more", "at [path]"),
        ("see ~/Desktop/a.png", "see [path]"),
        ("file:///Users/ann/x.png", "[path]"),
        (
            "“Letter to Bob.docx” could not open",
            "[name] could not open",
        ),
        ("the file \"a.psd\" is broken", "the file [name] is broken"),
        ("401 for Bearer abc.def-1, stop", "401 for [key], stop"),
        (
            "key pk_live_12ab pat_x9 pbt_1 sk-proj-7 end",
            "key [key] [key] [key] [key] end",
        ),
        (
            "https://publikhq.com/api/report gave 500",
            "https://publikhq.com/api/report gave 500",
        ),
        (
            "task-12 and/or 3/4 failed at src/main.rs:12:5",
            "task-12 and/or 3/4 failed at src/main.rs:12:5",
        ),
        (
            "Could not read taxes-2025.pdf, sorry",
            "Could not read [file], sorry",
        ),
        (
            "GET https://api.x.com/v1/chat?access_token=abc gave 401",
            "GET https://api.x.com/v1/chat gave 401",
        ),
        (
            "No account for ann.b@example.com.",
            "No account for [mail].",
        ),
        (
            "Couldn't open My holiday photo.tif: not a TIFF file",
            "Couldn't open [file]: not a TIFF file",
        ),
        (
            "Save failed: Letter to Bob.pcraft is locked",
            "Save failed: [file] is locked",
        ),
        (
            "The layer 'Ann's face' can't be locked",
            "The layer [name] can't be locked",
        ),
        (
            "Couldn't open Anna Miller.dcm: not a picture",
            "Couldn't open [file]: not a picture",
        ),
        (
            "Couldn't open Anna Miller.dcm: Anna Miller.dcm: codec: bad",
            "Couldn't open [file]: [file]: codec: bad",
        ),
        (
            "Could not write Anna Miller.xmp: denied",
            "Could not write [file]: denied",
        ),
        (
            "Couldn't open Miller divorce.afphoto",
            "Couldn't open [file]",
        ),
        (
            "Couldn't place Anna Miller: Anna Miller: codec: bad",
            "Couldn't place [file]: [file]: codec: bad",
        ),
        (
            "Sorry. Failed to open Anna Miller:\nCould not read Anna: gone",
            "Sorry. Failed to open [file]:\nCould not read [file]: gone",
        ),
        (
            "Anna Miller.dcmを開けませんでした: x, 无法打开 Anna.dcm：codec",
            "[file]を開けませんでした: [file]：codec",
        ),
        (
            "/Users/anna/Documents/My Taxes 2025.pdf not found",
            "[path]",
        ),
        (r"C:\Users\Anna\Desktop\letter to Bob.docx", "[path]"),
        (
            "ENOENT: no such file or directory, open 'holiday photo.heic'",
            "ENOENT: no such file or directory, open [name]",
        ),
        (
            "Version 0.21.1-publik.9 failed at https://publikhq.com/api/v1",
            "Version 0.21.1-publik.9 failed at https://publikhq.com/api/v1",
        ),
        (
            "std::fmt::Error on https://publikhq.com, publikhq.com, e.g. 1.5x at a.rs:12",
            "std::fmt::Error on https://publikhq.com, publikhq.com, e.g. 1.5x at a.rs:12",
        ),
        (
            "192.168.1.20:8080 and [2001:db8::1]:443 refused, fe80::1%en0 at 12:30:05",
            "[ip] and [ip] refused, [ip] at 12:30:05",
        ),
        ("5\" wide, größe 7 😀", "5\" wide, größe 7 😀"),
    ] {
        assert_eq!(clean(dirty), good);
    }
}

#[test]
fn limits_count_as_the_server_counts() {
    assert_eq!(cut("abcdef", 3), "abc");
    assert_eq!(cut("😀😀😀", 5), "😀😀");
    let list = |i: usize| LOG.lock().unwrap()[i].clone();
    (0..12).for_each(|i| message(&format!("error {i} {}", "x".repeat(300))));
    assert_eq!(
        (list(1).len(), list(1)[0].len(), &list(1)[4][..8]),
        (5, 160, "error 11")
    );
    message("same\nerror");
    message("same error");
    assert_eq!(list(1).iter().filter(|m| *m == "same error").count(), 1);
    for p in ["a", "b", "c", "d", "e", "f", "g", "h", "i"] {
        page(p)
    }
    assert_eq!(list(0).join(">"), "b>c>d>e>f>g>h>i");
}

#[test]
fn a_picture_becomes_a_small_jpeg() {
    let path = std::env::temp_dir().join(format!("publik-report-test-{}.png", std::process::id()));
    DynamicImage::new_rgba8(3000, 1000).save(&path).unwrap();
    let p = shrink(&path, &Context::default()).unwrap();
    std::fs::write(&path, "no picture").unwrap();
    assert!(shrink(&path, &Context::default()).is_none());
    std::fs::remove_file(&path).unwrap();
    let back = image::load_from_memory_with_format(&p.jpeg, image::ImageFormat::Jpeg).unwrap();
    assert_eq!((back.width(), back.height()), (1600, 533));
}

#[test]
fn the_call_has_the_fields_and_the_key() {
    let (url, all) = server("200 OK", r#"{"ok":true,"statusPath":"/reports/x"}"#);
    let p = Picture {
        jpeg: vec![0xff, 0xd8, 0, b'\r', b'\n', 0xff],
        small: Context::default().load_texture(
            "t",
            egui::ColorImage::example(),
            Default::default(),
        ),
    };
    let body = form(
        &[("appSlug", "myapp"), ("description", "Line \"1\"\n@é\\")],
        &[p],
        "publik-test",
    );
    assert_eq!(
        post(
            &url,
            "MyApp/1.0 (Macintosh)",
            Some("pk_test_1"),
            "publik-test",
            &body
        ),
        Ok(())
    );
    let all = all.join().unwrap();
    for part in [
        "POST /api/report HTTP/1.1",
        "authorization: Bearer pk_test_1\r\n",
        "User-Agent: MyApp/1.0 (Macintosh)",
        "content-type: multipart/form-data; boundary=publik-test\r\n",
        "name=\"appSlug\"\r\n\r\nmyapp\r\n",
        "name=\"description\"\r\n\r\nLine \"1\"\n@é\\\r\n",
        "name=\"screenshots\"; filename=\"screenshot-1.jpg\"\r\ncontent-type: image/jpeg\r\n\r\n",
        "--publik-test--\r\n",
    ] {
        assert!(has(&all, part), "{part}");
    }
    assert!(!has(&all, "\r\nCookie:") && !std::env::temp_dir().join("publik-test").exists());
}

#[test]
fn a_failure_is_one_plain_sentence() {
    for (code, answer, said) in [
        (
            "429 Too Many Requests",
            r#"{"ok":false,"error":"That is a lot of reports in a short time. Try again in a little while."}"#,
            "That is a lot of reports in a short time. Try again in a little while.",
        ),
        (
            "400 Bad Request",
            r#"{"ok":false,"error":"invalid_app"}"#,
            "publik could not take the report. Try again in a few minutes.",
        ),
        (
            "502 Bad Gateway",
            "<html>",
            "publik could not take the report. Try again in a few minutes.",
        ),
    ] {
        let (url, all) = server(code, answer);
        assert_eq!(post(&url, "t", None, "e", b"x"), Err(said.into()));
        assert!(!has(&all.join().unwrap(), "authorization"));
    }
    assert_eq!(
        post("http://127.0.0.1:1/api/report", "t", None, "e", b"x"),
        Err("publik cannot be reached. Check the internet connection.".into())
    );
}

/// The gate shows the page before and after the sign-in, and the app draws nothing below it. An
/// app that has its shortcuts in `logic` does not see the keys of the page.
#[test]
fn the_gate_shows_the_page() {
    let _one = SCREEN.lock();
    let app = crate::AppInfo {
        slug: "myapp",
        name: "MyApp",
        version: "1.0",
        app_token: "",
        uses_ai: false,
        endpoints: crate::Endpoints::DEFAULT,
        dialects: &[],
        config_dir: None,
    };
    let mut gate = crate::ui::Gate::for_test(app);
    let ctx = Context::default();
    let mut frame = || {
        let mut free = false;
        let mut out = ctx.run_ui(Default::default(), |ui| free = gate.ui(ui));
        out.textures_delta.clear();
        free
    };
    assert!(frame());
    open();
    assert!(!frame() && !frame());
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let keys = || {
        let events = vec![
            key(Key::B, egui::Modifiers::NONE),
            key(Key::Q, egui::Modifiers::COMMAND),
        ];
        let (mut seen, mut after) = (vec![], 0);
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx();
            let read = || ctx.input(|i| [Key::B, Key::Q].map(|k| i.key_pressed(k)));
            seen.extend(behind(ctx, read));
            after = ctx.input(|i| i.events.len());
        });
        out.textures_delta.clear();
        (seen, after)
    };
    assert_eq!(keys(), (vec![false, true], 2));
    close();
    assert_eq!(keys(), (vec![true, true], 2));
    assert!(frame());

    // Before the sign-in: the page behind the card has the app's own surface in light mode. In dark
    // mode the window stays as it is. (Here, because a second test would see the open page.)
    gate.passed = None;
    for (theme, filled) in [(egui::Theme::Light, true), (egui::Theme::Dark, false)] {
        let ctx = Context::default();
        ctx.set_theme(theme);
        let mut out = ctx.run_ui(Default::default(), |ui| assert!(!gate.ui(ui)));
        out.textures_delta.clear();
        let (window, bg) = (ctx.content_rect(), theme.default_visuals().panel_fill);
        let page =
            |s: &egui::Shape| matches!(s, egui::Shape::Rect(r) if r.fill == bg && r.rect == window);
        assert_eq!(
            out.shapes.iter().any(|s| page(&s.shape)),
            filled,
            "{theme:?}"
        );
    }
}

/// One start of an app: its frames have a clock, and the texts on the screen come back.
struct Start {
    gate: crate::ui::Gate,
    ctx: Context,
    time: f64,
}

impl Start {
    fn new(app: &crate::AppInfo) -> Self {
        let mut gate = crate::ui::Gate::for_test(app.clone());
        gate.report = crate::ui::report_of(app, true);
        let (ctx, time) = (Context::default(), 0.0);
        Start { gate, ctx, time }
    }

    /// One frame. `app` draws the app, when the gate lets it.
    fn frame(&mut self, events: Vec<Event>, app: impl Fn(&Context)) -> Vec<(String, egui::Pos2)> {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(480.0, 360.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(input, |ui| {
            if self.gate.ui(ui) {
                app(ui.ctx());
            }
        });
        out.textures_delta.clear();
        let text = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.text().to_string(),
                t.visual_bounding_rect().center(),
            )),
            _ => None,
        };
        out.shapes.iter().filter_map(text).collect()
    }

    /// Two seconds of an app that rests: it draws itself four times. True: the step came now.
    fn comes(&mut self, app: impl Fn(&Context)) -> bool {
        (0..4).any(|_| {
            self.time += 0.45;
            find(&self.frame(vec![], &app), STEP_TITLE).is_some()
        })
    }

    /// The same, and the person looks at the step.
    fn rest(&mut self, app: impl Fn(&Context)) -> bool {
        let there = self.comes(app);
        self.time += 0.6;
        there
    }

    fn press(&mut self, k: Key) -> Vec<(String, egui::Pos2)> {
        self.frame(vec![key(k, Modifiers::NONE)], |_| {});
        self.frame(vec![up(k)], |_| {})
    }
}

fn find(texts: &[(String, egui::Pos2)], text: &str) -> Option<egui::Pos2> {
    texts.iter().find(|t| t.0 == text).map(|t| t.1)
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn up(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn click(pos: egui::Pos2) -> Vec<Event> {
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    vec![Event::PointerMoved(pos), button(true), button(false)]
}

/// A new install: its folder, the mark of the step, and the app.
fn install(test: &str) -> (PathBuf, PathBuf, crate::AppInfo) {
    let dir = std::env::temp_dir().join(format!("publik-step-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = crate::AppInfo {
        slug: "myapp",
        name: "MyApp",
        version: "1.0",
        app_token: "",
        uses_ai: false,
        endpoints: crate::Endpoints::DEFAULT,
        dialects: &[],
        config_dir: Some(dir.clone()),
    };
    (dir.clone(), dir.join("myapp-feedback-step"), app)
}

/// The step comes one time for each install, on a quiet main page after the sign-in.
#[test]
fn the_step_shows_the_button_one_time() {
    let _one = SCREEN.lock();
    let (dir, mark, app) = install("test");
    let nothing = |_: &Context| {};

    // Not on the sign-in page, not in a test of an app, not over a dialog, a window or a menu, and
    // not while the app draws itself all the time (a playback, an export).
    let mut start = Start::new(&app);
    let passed = start.gate.passed.take();
    assert!(!start.rest(nothing));
    start.gate.passed = passed;
    let mut test = Start::new(&app);
    test.gate = crate::ui::Gate::for_test(app.clone());
    assert!(!test.rest(nothing));
    assert!(!start.rest(|ctx| {
        egui::Modal::new(Id::unique("dialog")).show(ctx, |ui| ui.label("Save?"));
    }));
    assert!(!start.rest(|ctx| {
        let window =
            egui::Window::new("New Document").anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0));
        window.show(ctx, |ui| ui.label("Width"));
    }));
    assert!((0..100).all(|_| find(&start.frame(vec![], nothing), STEP_TITLE).is_none()));
    assert!(!is_open() && !mark.exists());

    // The app gets no key while the step is there. Escape closes the step.
    // A screen reader gets a dialog with a name.
    start.ctx.enable_accesskit();
    assert!(start.rest(nothing) && is_open());
    let mut out = start
        .ctx
        .run_ui(Default::default(), |ui| start.gate.report.step(ui.ctx()));
    out.textures_delta.clear();
    let tree = out.platform_output.accesskit_update.unwrap();
    let (_, dialog) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == egui::accesskit::Role::Dialog)
        .unwrap();
    assert_eq!(dialog.label(), Some(STEP_TITLE));
    let keys = vec![key(Key::B, Modifiers::NONE), Event::Text("b".into())];
    let texts = start.frame(keys, |ctx| {
        assert!(ctx.input(|i| i.events.is_empty() && !i.key_pressed(Key::B)));
    });
    let words = "Press this button at the top right at any time. Tell us what is broken, what you miss, or what you think of MyApp.";
    for text in [
        words,
        "Leave your email, and we will respond to you within 24 hours.",
    ] {
        assert!(find(&texts, text).is_some(), "{text}");
    }
    assert!(!mark.exists());
    start.time += 0.6;
    start.press(Key::Escape);
    assert!(mark.exists() && !is_open() && !start.rest(nothing));
    assert!(!Start::new(&app).rest(nothing), "the second start");

    // An older install has settings and no mark. Enter is `Got It`, also with the mouse, and a
    // click outside the card does the same.
    std::fs::write(
        dir.join("ai.json"),
        r#"{"provider":"publik","setup_done":true}"#,
    )
    .unwrap();
    for way in ["Enter", "Got It", "outside"] {
        std::fs::remove_file(&mark).unwrap();
        let mut start = Start::new(&app);
        assert!(start.rest(nothing), "{way}");
        let texts = start.frame(vec![], nothing);
        match way {
            "Enter" => start.press(Key::Enter),
            "Got It" => start.frame(click(find(&texts, way).unwrap()), nothing),
            _ => start.frame(click(pos2(4.0, 200.0)), nothing),
        };
        assert!(mark.exists() && !is_open() && !start.rest(nothing), "{way}");
    }

    // Tab goes to `Send Feedback` and back. It opens the page.
    std::fs::remove_file(&mark).unwrap();
    let mut start = Start::new(&app);
    assert!(start.rest(nothing));
    for _ in 0..3 {
        start.press(Key::Tab);
    }
    let page = start.press(Key::Enter);
    assert!(mark.exists() && page_open());
    assert!(find(&page, "What went wrong, or what is your idea?").is_some());
    assert!(find(&page, STEP_TITLE).is_none());
    for (mail, promise) in [("", false), ("a@example.com", true)] {
        start.gate.report.email = mail.into();
        start.gate.report.state = State::Sent;
        let texts = start.frame(vec![], nothing);
        assert!(find(&texts, "Report sent").is_some());
        let line = "We will respond to you within 24 hours.";
        assert_eq!(find(&texts, line).is_some(), promise);
    }
    close();

    // The app asks about work that is not saved: the step goes away, and comes at the next start.
    std::fs::remove_file(&mark).unwrap();
    let mut start = Start::new(&app);
    assert!(start.rest(nothing));
    close();
    assert!(!start.rest(nothing) && !mark.exists());
    // The page is open while the step waits: the step does not jump in when the page closes.
    let mut start = Start::new(&app);
    start.frame(vec![], nothing);
    open();
    assert!(!start.rest(nothing));
    assert!(find(&start.press(Key::Escape), STEP_TITLE).is_none() && !page_open());
    assert!(start.rest(nothing));
    close();
    // The mark cannot be written: one time for each start.
    let no_folder = Some(dir.join("ai.json").join("mark"));
    let mut start = Start::new(&app);
    start.gate.report.app.seen = no_folder;
    assert!(start.rest(nothing));
    start.press(Key::Enter);
    assert!(!is_open() && !start.rest(nothing));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A person who writes or clicks when the step comes did not see it yet: the step waits for 5
/// quiet seconds after a key, and its first 0.6 seconds take no key and no click.
#[test]
fn the_step_leaves_a_person_who_writes_alone() {
    let _one = SCREEN.lock();
    let (dir, mark, app) = install("typing");
    let nothing = |_: &Context| {};
    let letter = |l: &str| {
        vec![
            key(Key::A, Modifiers::NONE),
            Event::Text(l.into()),
            up(Key::A),
        ]
    };

    let mut start = Start::new(&app);
    for pause in 1..4 {
        start.frame(letter("a"), nothing);
        assert!(!start.comes(nothing), "2 seconds after letter {pause}");
    }
    start.frame(vec![Event::MouseMoved(vec2(1.0, 0.0))], nothing);
    assert!(!start.comes(nothing), "4 seconds after the last letter");
    assert!(start.comes(nothing), "6 seconds after the last letter");

    let got_it = find(&start.frame(vec![], nothing), "Got It").unwrap();
    let press = |k| vec![key(k, Modifiers::NONE), up(k)];
    let back = |at| [vec![Event::WindowFocused(true)], click(at)].concat();
    let outside = pos2(4.0, 200.0);
    for (way, events) in [
        ("Enter", press(Key::Enter)),
        ("space", press(Key::Space)),
        ("Escape", press(Key::Escape)),
        ("Got It", click(got_it)),
        ("outside", click(outside)),
        ("a click that brings the window back", back(outside)),
    ] {
        let mut start = Start::new(&app);
        assert!(start.comes(nothing), "{way}");
        if way.starts_with("a click") {
            start.time += 5.0;
        }
        start.frame(events, nothing);
        start.frame(vec![], nothing);
        assert!(is_open() && !mark.exists(), "{way} closes the step unread");
        // A letter: the person still writes, and does not look at the step.
        start.time += 0.6;
        start.frame(letter("b"), nothing);
        start.time += 0.3;
        start.press(Key::Enter);
        assert!(is_open() && !mark.exists(), "{way}, and still writing");
        // A key that stays down from before is not for the step.
        start.frame(vec![key(Key::Enter, Modifiers::NONE)], nothing);
        for _ in 0..3 {
            start.time += 0.6;
            start.frame(vec![key(Key::Enter, Modifiers::NONE)], nothing);
        }
        assert!(is_open() && !mark.exists(), "{way}, and Enter stays down");
        start.frame(vec![up(Key::Enter)], nothing);
        start.press(Key::Enter);
        assert!(!is_open() && mark.exists(), "{way}, then Enter");
        std::fs::remove_file(&mark).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The key that closes the step and stays down is not for the app: its repeats add no line or space.
#[test]
fn a_key_that_closes_the_step_and_stays_down_does_not_reach_the_app() {
    let _one = SCREEN.lock();
    let (dir, mark, app) = install("held");

    for (way, k) in [("Enter", Key::Enter), ("Space", Key::Space)] {
        // The events of one frame while the key stays down, as the window system sends them.
        let down = || {
            let mut events = vec![key(k, Modifiers::NONE)];
            if k == Key::Space {
                events.push(Event::Text(" ".into()));
            }
            events
        };
        let got = std::cell::Cell::new(0);
        let count = |ctx: &Context| {
            let n = ctx.input(|i| {
                let typed = i.events.iter().filter(|e| matches!(e, Event::Text(_)));
                usize::from(i.key_pressed(k)) + typed.count()
            });
            got.set(got.get() + n);
        };
        let mut start = Start::new(&app);
        assert!(start.comes(count), "{way}");
        start.time += 1.0;
        for _ in 0..5 {
            start.frame(down(), count);
        }
        assert!(!is_open() && mark.exists(), "{way} closes the step");
        assert_eq!(got.get(), 0, "{way} stays down: the app gets nothing");
        // Let go, and press again: that press is for the app.
        start.frame(vec![up(k)], count);
        start.frame(down(), count);
        assert!(got.get() > 0, "{way}, pressed again");
        start.frame(vec![up(k)], count);
        std::fs::remove_file(&mark).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// No word of the card stands alone on the last line. The width takes the place of the other fonts
/// of the apps.
#[test]
fn the_lines_of_the_step_have_about_the_same_length() {
    let _one = SCREEN.lock();
    let (dir, _, app) = install("lines");
    for (name, width) in ["PDFCraft", "PhotoCraft", "Craft Launcher"]
        .into_iter()
        .flat_map(|name| (36..50).map(move |w| (name, w as f32 * 10.0)))
    {
        let mut start = Start::new(&app);
        start.gate.report.app.name = name;
        assert!(start.rest(|_| {}));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 480.0))),
            ..Default::default()
        };
        let mut out = start
            .ctx
            .run_ui(input, |ui| start.gate.report.step(ui.ctx()));
        out.textures_delta.clear();
        for shape in &out.shapes {
            let egui::Shape::Text(text) = &shape.shape else {
                continue;
            };
            let lines = text.galley.rows.iter().map(|r| r.rect().width());
            let (last, most) = (lines.clone().next_back(), lines.fold(0.0, f32::max));
            assert!(
                last > Some(most / 2.0),
                "{name}, {width}: {last:?} of {most} in {}",
                text.galley.text()
            );
        }
        close();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
