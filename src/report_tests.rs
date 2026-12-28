//! The tests of the module. They use a server on this computer, never publik's.
use super::*;
use std::io::Read;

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
