//! The bug button, the page "Report a Bug" and the step that shows the button one time, for an egui
//! app (publik's contract, Dec 27 and Dec 29 2026).
//!
//! The page is drawn in place of the app, so no key of the page reaches the app's shortcuts. It
//! sends only what it shows. The report goes out through the system `curl`, as in `craft-publik`:
//! no TLS crate joins the app, and the install key is never in the arguments of a process.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};

use egui::{
    pos2, vec2, Button, Color32, Context, Event, Id, Key, Modifiers, Rect, Response, RichText,
    Stroke, TextEdit, TextStyle, Ui, Vec2, ViewportCommand, ViewportId,
};
use image::{
    codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage, ImageDecoder, ImageReader,
};

pub const TITLE: &str = "Report a Bug";
/// Set to 1, the app starts with the page open (the action of a Linux `.desktop` file).
pub const OPEN_AT_START: &str = "PUBLIK_REPORT_A_BUG";
const LEAST: usize = 10;
const MOST: usize = 4000;
const PICTURES: usize = 3;
const LONGEST: u32 = 1600;
const STEP_TITLE: &str = "Found a bug? Have an idea?";
const ANSWER: &str = "We will respond to you within 24 hours";
/// The app is quiet for this long before the step comes, in seconds.
const CALM: f64 = 1.0;
/// The same after a key: a person who writes stops to think.
const CALM_KEY: f64 = 5.0;
/// A person did not see the step before this time, in seconds: no key and no click closes it.
const UNSEEN: f64 = 0.6;

/// What the app says about itself.
pub struct App {
    /// The slug of the publik listing.
    pub slug: &'static str,
    pub name: &'static str,
    pub version: String,
    /// `https://publikhq.com/api/report`
    pub url: String,
    /// The heading of the page: `Report a Bug`, or the app's translation.
    pub title: &'static str,
    /// Reads the publik install key (`pk_…`) of this computer.
    pub key: Box<dyn Fn() -> Option<String>>,
    /// The file that says "the person has seen the step". None: the app has no step (a test).
    pub seen: Option<PathBuf>,
}

static OPEN: AtomicBool = AtomicBool::new(false);
/// The step is on the screen.
static STEP: AtomicBool = AtomicBool::new(false);
static CTX: OnceLock<Context> = OnceLock::new();
static DEVICE: OnceLock<String> = OnceLock::new();
/// The last pages and the last error texts.
static LOG: Mutex<[Vec<String>; 2]> = Mutex::new([Vec::new(), Vec::new()]);

/// Opens the page: for a menu, the tray and the Dock. Any thread may call it.
pub fn open() {
    STEP.store(false, SeqCst);
    OPEN.store(true, SeqCst);
    if let Some(ctx) = CTX.get() {
        // `Focus` does not bring back a window that is minimized.
        for c in [ViewportCommand::Minimized(false), ViewportCommand::Focus] {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, c);
        }
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

/// Closes the page, for an app that must ask something now (work that is not saved). The text stays.
/// The step goes away too, and comes again at the next start.
pub fn close() {
    OPEN.store(false, SeqCst);
    STEP.store(false, SeqCst);
}

/// Runs the `logic` of an app that has its shortcuts there. While the page or the step covers the
/// app, keys, clicks and dropped files are not for the app. Only Quit (Cmd+Q, Ctrl+Q) passes.
pub fn behind<T>(ctx: &Context, logic: impl FnOnce() -> T) -> T {
    if !is_open() {
        return logic();
    }
    let events = ctx.input_mut(|i| {
        i.raw.dropped_files.clear();
        let mut quit = i.events.clone();
        quit.retain(
            |e| matches!(e, Event::Key { key: Key::Q, modifiers, .. } if modifiers.command),
        );
        std::mem::replace(&mut i.events, quit)
    });
    let out = logic();
    ctx.input_mut(|i| i.events = events);
    out
}

/// True while the page or the step covers the app. The app's native menu must not run its commands
/// then.
pub fn is_open() -> bool {
    page_open() || STEP.load(SeqCst)
}

fn page_open() -> bool {
    OPEN.load(SeqCst)
}

/// Notes the page that the person sees now. A fixed name of the app, never a name of a document.
pub fn page(name: &'static str) {
    note(0, name, 8);
}

/// Notes an error text that the person saw. Paths, quoted names and tokens are taken out here.
pub fn message(text: &str) {
    note(
        1,
        &clean(text).split_whitespace().collect::<Vec<_>>().join(" "),
        5,
    );
}

fn note(which: usize, text: &str, most: usize) {
    let list = &mut LOG.lock().unwrap_or_else(PoisonError::into_inner)[which];
    let text = cut(text, 160);
    if !text.is_empty() && list.last() != Some(&text) {
        list.push(text);
    }
    if list.len() > most {
        list.remove(0);
    }
}

/// At most `most` characters, counted as publik's server counts them (UTF-16).
fn cut(text: &str, most: usize) -> String {
    let mut n = 0;
    text.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= most
        })
        .collect()
}

/// The endings of files that people have.
const FILES: [&str; 77] = [
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv", "rtf", "png", "jpg",
    "jpeg", "gif", "webp", "heic", "svg", "psd", "mp3", "wav", "m4a", "flac", "mid", "midi", "mp4",
    "mov", "mkv", "webm", "zip", "srt", "epub", "psb", "pcraft", "tif", "tiff", "bmp", "tga",
    "avif", "heif", "exr", "hdr", "xcf", "kra", "ora", "jxl", "dng", "cr2", "cr3", "nef", "arw",
    "raf", "orf", "rw2", "ai", "eps", "indd", "idml", "fig", "odt", "ods", "odp", "json", "html",
    "aif", "aiff", "ogg", "avi", "dxf", "dwg", "step", "stl", "7z", "3ds", "3mf", "3gp", "3fr",
];

/// The end of a word that looks like the name of a file: "scan.dcm", also with text of a language
/// without spaces behind it. Not a version (0.2.1-beta.9), a web address or a place in code (a.rs:12).
fn file_end(word: &str) -> Option<usize> {
    let n = word
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .rfind('.')?;
    let len = word[n + 1..]
        .bytes()
        .take_while(u8::is_ascii_alphanumeric)
        .count();
    let (end, next) = word[n + 1..].split_at(len);
    let mut next = next.chars();
    (n > 0
        && len > 1
        && !end.starts_with(|c: char| c.is_ascii_digit())
        && !["com", "org", "net", "io"].contains(&end.to_ascii_lowercase().as_str())
        && !word.contains("://")
        && match next.next() {
            Some(':') => !next.next().is_some_and(|c| c.is_ascii_digit()),
            c => !c.is_some_and(|c| "/\\-_@".contains(c)),
        })
    .then_some(n + 1 + len)
}

/// "Couldn't open Anna Miller: denied": all from the word "open" to the first ": " is a name,
/// also with no ending. The error behind it often has the same name again.
fn no_names(text: &str) -> String {
    let low = text.to_ascii_lowercase();
    let from = [
        "couldn't",
        "couldn’t",
        "could not",
        "cannot",
        "can't",
        "can’t",
        "failed to",
        "unable to",
    ]
    .iter()
    .flat_map(|a| ["open", "place", "read", "write"].map(|b| format!("{a} {b} ")))
    .filter_map(|start| Some(low.find(&start)? + start.len()))
    .min();
    let name = from.and_then(|from| {
        let rest = &text[from..];
        let colon = |n: &usize| rest[n + 1..].starts_with(char::is_whitespace);
        Some((
            from,
            &rest[..rest.match_indices(':').map(|(n, _)| n).find(colon)?],
        ))
    });
    let Some((from, name)) = name else {
        return text.into();
    };
    let rest = no_names(&text[from + name.len()..]);
    match name {
        "" | "[path]" | "[name]" => format!("{}{name}{rest}", &text[..from]),
        _ if name.len() < 3 => format!("{}[file]{rest}", &text[..from]),
        _ => format!("{}[file]{}", &text[..from], rest.replace(name, "[file]")),
    }
}

/// One word of an error text: a web address loses its `?...`, a mail address and the name of a file go.
fn bare(word: &str) -> String {
    let text = word.trim_end();
    let name = text.trim_end_matches(|c: char| !c.is_alphanumeric());
    let rest = &word[name.len()..];
    if let Some(n) = text.find("://").and_then(|_| text.find(['?', '#'])) {
        format!("{}{}", &text[..n], &word[text.len()..])
    } else if name
        .split_once('@')
        .is_some_and(|(who, at)| !who.is_empty() && at.contains('.'))
    {
        format!("[mail]{rest}")
    } else if let Some(n) = file_end(text) {
        format!("[file]{}", &word[n..])
    } else if name
        .rsplit_once('.')
        .is_some_and(|(_, end)| FILES.contains(&end.to_ascii_lowercase().as_str()))
    {
        format!("[file]{rest}")
    } else {
        word.into()
    }
}

/// An error text without paths, names of files, quoted names, mail addresses and tokens.
pub fn clean(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let has = |i: usize, s: &str| {
        s.chars()
            .enumerate()
            .all(|(n, x)| c.get(i + n).is_some_and(|y| y.eq_ignore_ascii_case(&x)))
    };
    let word = |i: usize| c.get(i).is_some_and(|x| x.is_alphanumeric());
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        let starts = i == 0 || !word(i - 1);
        if starts
            && ["pk_", "pat_", "pbt_", "sk-", "bearer "]
                .iter()
                .any(|t| has(i, t))
        {
            i += if has(i, "bearer ") { 7 } else { 0 };
            while i < c.len() && !c[i].is_whitespace() && !"\"'`,;)".contains(c[i]) {
                i += 1;
            }
            out += "[key]";
        } else if let Some(n) = "\"“".find(c[i]).and_then(|q| {
            c[i + 1..]
                .iter()
                .position(|x| *x == if q == 0 { '"' } else { '”' })
        }) {
            i += n + 2;
            out += "[name]";
        } else if let Some(n) = (starts && "'‘".contains(c[i]))
            .then(|| (i + 1..c.len()).find(|n| "'’".contains(c[*n]) && !word(n + 1)))
            .flatten()
        {
            i = n + 1;
            out += "[name]";
        } else if starts
            && (has(i, "~/")
                || has(i, "\\\\")
                || has(i, "file:")
                || (c[i] == '/'
                    && c.get(i + 1)
                        .is_some_and(|x| *x != '/' && !x.is_whitespace())
                    && (i == 0 || c[i - 1] != '/'))
                || (word(i) && (has(i + 1, ":\\") || has(i + 1, ":/")) && !has(i + 1, "://")))
        {
            // A folder name can have a space, so a path ends only at ": ", a quote or a line end.
            i += 2;
            while i < c.len()
                && !"\"”`|<>\n".contains(c[i])
                && !(c[i] == ':' && c.get(i + 1).is_none_or(|x| x.is_whitespace()))
                && !(c[i] == '\'' && !word(i + 1))
            {
                i += 1;
            }
            out += "[path]";
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    let mut words: Vec<String> = Vec::new();
    for raw in no_names(&out).split_inclusive(char::is_whitespace) {
        let word = bare(raw);
        if word.starts_with("[file]") && !raw.starts_with("[file]") {
            // The name of a file can have spaces, so the words before it go too, back to a ":".
            // Only the start of the sentence stays: "Could not open".
            let is = |n: usize, all: &[&str]| {
                words
                    .get(n)
                    .is_some_and(|w| all.contains(&w.trim_end().to_lowercase().as_str()))
            };
            let from = words.iter().rposition(|w| w.trim_end().ends_with(':'));
            let from = from.map_or(0, |n| n + 1);
            let stay = if is(from, &["couldn't", "couldn’t", "cannot", "can't", "can’t"]) {
                2
            } else if is(from, &["could", "failed", "unable"]) && is(from + 1, &["not", "to"]) {
                3
            } else {
                0
            };
            words.truncate(from + stay);
        }
        words.push(word);
    }
    no_ips(&words.concat())
}

/// `[ip]` in place of every IPv4 and IPv6 address, with its brackets, zone and port.
fn no_ips(text: &str) -> String {
    let part = |b: u8| b.is_ascii_hexdigit() || b == b':' || b == b'.';
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let b = text.as_bytes();
    let (mut out, mut done, mut i) = (String::new(), 0, 0);
    while i < b.len() {
        if !part(b[i]) {
            i += 1;
            continue;
        }
        let mut from = i;
        while i < b.len() && part(b[i]) {
            i += 1;
        }
        let mut to = i;
        // "host:10.0.0.1" and "10.0.0.1: refused": one ":" or "." at an end is not of the address.
        if b[from] == b':' && b.get(from + 1) != Some(&b':') {
            from += 1;
        }
        while to > from
            && (b[to - 1] == b'.' || b[to - 1] == b':' && !text[from..to].ends_with("::"))
        {
            to -= 1;
        }
        let run = &text[from..to];
        let v6 =
            run.parse::<std::net::Ipv6Addr>().is_ok() && run.bytes().any(|x| x.is_ascii_hexdigit());
        let v4 = run.parse::<std::net::Ipv4Addr>().is_ok()
            || run.parse::<std::net::SocketAddrV4>().is_ok();
        if !(v4 || v6) || from > 0 && word(b[from - 1]) {
            continue;
        }
        if v6 && b.get(to) == Some(&b'%') {
            to += 1;
            while b.get(to).is_some_and(|x| word(*x)) {
                to += 1;
            }
        }
        if b.get(to).is_some_and(|x| word(*x)) {
            continue;
        }
        if v6 && from > 0 && b[from - 1] == b'[' && b.get(to) == Some(&b']') {
            from -= 1;
            to += 1;
            if b.get(to) == Some(&b':') && b.get(to + 1).is_some_and(u8::is_ascii_digit) {
                to += 1;
                while b.get(to).is_some_and(u8::is_ascii_digit) {
                    to += 1;
                }
            }
        }
        out += &text[done..from];
        out += "[ip]";
        (done, i) = (to, i.max(to));
    }
    out + &text[done..]
}

fn command(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(name);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c
}

/// The name and version of the system, and the model of the computer.
fn device() -> String {
    let run = |name: &str, args: &[&str]| {
        let out = command(name)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map(|o| o.stdout)
            .unwrap_or_default();
        String::from_utf8_lossy(&out).trim().to_string()
    };
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let (os, model) = match std::env::consts::OS {
        "macos" => (
            format!("macOS {}", run("sw_vers", &["-productVersion"])),
            run("sysctl", &["-n", "hw.model"]),
        ),
        "windows" => (
            run("cmd", &["/C", "ver"]).replace("Microsoft ", ""),
            run(
                "reg",
                &[
                    "query",
                    "HKLM\\HARDWARE\\DESCRIPTION\\System\\BIOS",
                    "/v",
                    "SystemProductName",
                ],
            )
            .rsplit("REG_SZ")
            .next()
            .unwrap_or("")
            .trim()
            .to_string(),
        ),
        _ => (
            read("/etc/os-release")
                .lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .unwrap_or("Linux")
                .trim_matches('"')
                .to_string(),
            read("/sys/class/dmi/id/product_name").trim().to_string(),
        ),
    };
    if model.is_empty() {
        os
    } else {
        format!("{os}, {model}")
    }
}

struct Picture {
    jpeg: Vec<u8>,
    small: egui::TextureHandle,
}

/// The picture as JPEG, at most 1600 px long. The new file has no name, place or camera data.
fn shrink(path: &Path, ctx: &Context) -> Option<Picture> {
    let mut file = ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let turn = file.orientation().ok()?;
    let mut p = DynamicImage::from_decoder(file).ok()?;
    p.apply_orientation(turn);
    if p.width().max(p.height()) > LONGEST {
        p = p.resize(LONGEST, LONGEST, FilterType::Triangle);
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&p.to_rgb8())
        .ok()?;
    let s = p.thumbnail(240, 180).to_rgba8();
    let small = egui::ColorImage::from_rgba_unmultiplied(
        [s.width() as usize, s.height() as usize],
        s.as_raw(),
    );
    Some(Picture {
        jpeg,
        small: ctx.load_texture("publik-screenshot", small, Default::default()),
    })
}

/// The body of the call, `multipart/form-data`.
fn form(fields: &[(&str, &str)], pictures: &[Picture], edge: &str) -> Vec<u8> {
    let mut b = Vec::new();
    for (name, value) in fields {
        b.extend(
            format!(
                "--{edge}\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .bytes(),
        );
    }
    for (i, p) in pictures.iter().enumerate() {
        b.extend(format!("--{edge}\r\ncontent-disposition: form-data; name=\"screenshots\"; filename=\"screenshot-{}.jpg\"\r\ncontent-type: image/jpeg\r\n\r\n", i + 1).bytes());
        b.extend(&p.jpeg);
        b.extend(b"\r\n");
    }
    b.extend(format!("--{edge}--\r\n").bytes());
    b
}

/// The key as a private file for `curl -K`.
fn key_file(key: &str, edge: &str) -> Option<PathBuf> {
    let path = std::env::temp_dir().join(edge);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    writeln!(
        o.open(&path).ok()?,
        "header = \"authorization: Bearer {key}\""
    )
    .ok()?;
    Some(path)
}

fn post(url: &str, agent: &str, key: Option<&str>, edge: &str, body: &[u8]) -> Result<(), String> {
    let mut c = command("curl");
    c.args([
        "-q",
        "-sS",
        "-m",
        "60",
        "-A",
        agent,
        "-H",
        "accept: application/json",
        "-H",
        "expect:",
    ]);
    let file = key
        .filter(|k| {
            k.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        })
        .and_then(|k| key_file(k, edge));
    if let Some(f) = &file {
        c.arg("-K").arg(f);
    }
    c.args([
        "-H",
        &format!("content-type: multipart/form-data; boundary={edge}"),
        "--data-binary",
        "@-",
        url,
    ]);
    let out = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|mut child| {
            if let Some(mut to) = child.stdin.take() {
                let _ = to.write_all(body); // a curl that stopped says why with its exit code
            }
            child.wait_with_output()
        });
    if let Some(f) = &file {
        let _ = std::fs::remove_file(f);
    }
    let out = out.map_err(|_| "The program curl does not start on this computer.")?;
    match out.status.code() {
        Some(0) => {}
        Some(2 | 26) if file.is_some() => return post(url, agent, None, edge, body), // the key never stops a report
        Some(28) => return Err("publik does not answer. Try again in a few minutes.".into()),
        _ => return Err("publik cannot be reached. Check the internet connection.".into()),
    }
    let answer: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    match answer["error"].as_str().filter(|e| e.contains(' ')) {
        _ if answer["ok"] == true => Ok(()),
        Some(e) => Err(e.into()),
        None => Err("publik could not take the report. Try again in a few minutes.".into()),
    }
}

#[derive(PartialEq)]
enum State {
    Write,
    Sending,
    Sent,
}

/// The step "Found a bug? Have an idea?".
enum Step {
    Off,
    /// Waits for a quiet app: until when, and how often the app drew itself with no input.
    Wait(Option<f64>, u32),
    /// The button that has the keyboard (`Got It` first), the part of the app that had it before,
    /// and since when the person can see the step.
    Shown(bool, Option<Id>, f64),
}

/// The app shows its main page and nothing else: no dialog, menu or window lies where the step
/// goes, the window is in front, and no key, button or file is in use.
fn quiet(ctx: &Context) -> bool {
    let (center, idle) = ctx.input(|i| {
        let used = |e: &Event| !matches!(e, Event::PointerMoved(_) | Event::PointerGone);
        (
            i.content_rect().center(),
            i.viewport().focused != Some(false)
                && !i.events.iter().any(used)
                && !i.pointer.any_down()
                && i.raw.hovered_files.is_empty(),
        )
    });
    let free = |(x, y)| {
        let layer = ctx.layer_id_at(center + vec2(x, y));
        layer.is_none_or(|l| l.order == egui::Order::Background)
    };
    let (x, y) = (180.0, 110.0);
    idle && !ctx.any_popup_open()
        && ctx.memory(|m| m.top_modal_layer().is_none())
        && [(0.0, 0.0), (-x, -y), (x, -y), (-x, y), (x, y)]
            .into_iter()
            .all(free)
}

/// A key that a person pressed, not the end of the press.
fn typed(e: &Event) -> bool {
    matches!(
        e,
        Event::Key { pressed: true, .. } | Event::Text(_) | Event::Ime(_) | Event::Paste(_)
    )
}

/// A text in lines of about the same length: no word stands alone on the last line.
fn balanced(ui: &mut Ui, text: impl Into<RichText>) {
    let text = egui::WidgetText::from(text.into());
    let lines = |wide| {
        let (text, wrap) = (text.clone(), Some(egui::TextWrapMode::Wrap));
        text.into_galley(ui, wrap, wide, TextStyle::Body).rows.len()
    };
    let (mut wide, least) = (ui.available_width(), ui.available_width() / 2.0);
    let count = lines(wide);
    while wide > least && lines(wide - 8.0) == count {
        wide -= 8.0;
    }
    ui.allocate_ui(vec2(wide, 0.0), |ui| ui.label(text));
}

enum Done {
    Picture(Option<Picture>),
    Sent(Result<(), String>),
}

/// The page. The text stays in it when the page closes, until it is sent.
pub struct Report {
    app: App,
    text: String,
    email: String,
    pictures: Vec<Picture>,
    state: State,
    error: String,
    shown: bool,
    /// The height of the error and the button.
    foot: f32,
    step: Step,
    /// The keys that closed the step and are still down.
    held: Vec<Key>,
    key: Option<String>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Report {
    pub fn new(app: App) -> Self {
        let (tx, rx) = channel();
        if std::env::var_os(OPEN_AT_START).is_some_and(|v| v == "1") {
            OPEN.store(true, SeqCst);
        }
        let new = app.seen.as_ref().is_some_and(|f| !f.exists());
        Report {
            step: if new { Step::Wait(None, 0) } else { Step::Off },
            app,
            text: String::new(),
            email: String::new(),
            pictures: Vec::new(),
            state: State::Write,
            error: String::new(),
            shown: false,
            foot: 56.0,
            held: Vec::new(),
            key: None,
            tx,
            rx,
        }
    }

    /// Call it first in each frame. True: the page is on the screen, and the app draws nothing.
    pub fn ui(&mut self, ui: &mut Ui) -> bool {
        let ctx = ui.ctx().clone();
        CTX.get_or_init(|| ctx.clone());
        while let Ok(done) = self.rx.try_recv() {
            match done {
                Done::Picture(Some(p)) if self.pictures.len() < PICTURES => self.pictures.push(p),
                Done::Picture(Some(_)) => {}
                Done::Picture(None) => {
                    self.error = "This picture does not open. Use a PNG, JPEG or WebP file.".into()
                }
                Done::Sent(Ok(())) => {
                    (self.state, self.text, self.pictures) =
                        (State::Sent, String::new(), Vec::new())
                }
                Done::Sent(Err(e)) => {
                    (self.state, self.error) = (State::Write, format!("{e} Your text stays here."))
                }
            }
        }
        // The app must see a window that closes: it asks about work that is not saved.
        if page_open()
            && (ctx.input(|i| i.viewport().close_requested())
                || ctx.input_mut(|i| i.consume_key(Default::default(), Key::Escape)))
        {
            OPEN.store(false, SeqCst);
        }
        let first = page_open() && !self.shown;
        self.shown = page_open();
        if first {
            if self.state == State::Sent {
                self.state = State::Write;
            }
            self.key = (self.app.key)().filter(|k| !k.is_empty());
            std::thread::spawn(move || {
                DEVICE.get_or_init(device);
                ctx.request_repaint();
            });
        }
        if self.shown {
            if let Step::Wait(until, _) = &mut self.step {
                *until = None; // the app is not quiet: it waits again when the page closes
            }
            self.draw(ui, first);
        }
        self.shown
    }

    /// The step that shows the button, one time for each install. Call it in each frame after the
    /// sign-in, before the app draws. It waits until the app is quiet, and lies over the app.
    pub fn step(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if !self.held.is_empty() {
            // Until the person lets go, its repeats are not for the app.
            self.held.retain(|k| ctx.input(|i| i.keys_down.contains(k)));
            ctx.input_mut(|i| {
                i.events.retain(|e| match e {
                    Event::Key { key, repeat, .. } => !(*repeat && self.held.contains(key)),
                    Event::Text(text) => !(text == " " && self.held.contains(&Key::Space)),
                    _ => true,
                });
            });
        }
        if let Step::Wait(until, drawn) = self.step {
            // An app that draws itself again and again plays, records or exports something.
            let drawn = drawn + u32::from(ctx.input(|i| i.events.is_empty()));
            let (until, drawn) = match until {
                Some(until) if quiet(ctx) && drawn <= 8 => (until, drawn),
                _ => {
                    let typed = ctx.input(|i| i.events.iter().any(typed));
                    let calm = if typed { CALM_KEY } else { CALM };
                    (until.unwrap_or(0.0).max(now + calm), 0)
                }
            };
            if now < until {
                self.step = Step::Wait(Some(until), drawn);
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
                return;
            }
            STEP.store(true, SeqCst);
            self.step = Step::Shown(true, ctx.memory(|m| m.focused()), now);
        }
        let Step::Shown(got_it, before, since) = self.step else {
            return;
        };
        // The window closes, or the app must ask something now.
        if !STEP.load(SeqCst) || ctx.input(|i| i.viewport().close_requested()) {
            STEP.store(false, SeqCst);
            self.step = Step::Off;
            return;
        }
        let id = Id::unique("publik-feedback-step");
        if ctx.memory(|m| m.top_modal_layer().is_some_and(|l| l.id != id)) {
            // A dialog of the app came: the step waits again.
            STEP.store(false, SeqCst);
            self.step = Step::Wait(None, 0);
            return;
        }
        // The person still writes, or the window comes back with this click.
        let away = |e: &Event| match e {
            Event::Text(text) => text != " ",
            Event::WindowFocused(front) => *front,
            _ => false,
        };
        let since = if ctx.input(|i| i.events.iter().any(away)) {
            now
        } else {
            since
        };
        let unseen = now - since < UNSEEN;
        // A key that is down since before the step is not for the step at any time.
        ctx.input_mut(|i| {
            i.events
                .retain(|e| !matches!(e, Event::Key { repeat, .. } if unseen || *repeat));
        });
        let turn = ctx.input_mut(|i| {
            [Key::Tab, Key::ArrowLeft, Key::ArrowRight]
                .iter()
                .map(|k| {
                    i.count_and_consume_key(Modifiers::NONE, *k)
                        + i.count_and_consume_key(Modifiers::SHIFT, *k)
                })
                .sum::<usize>()
                % 2
                == 1
        });
        let got_it = got_it != turn;
        self.step = Step::Shown(got_it, before, since);
        let card = egui::Modal::new(id)
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| self.card(ui, got_it));
        let closed = card.should_close();
        let (feedback, ok) = card.inner;
        if !unseen && (closed || feedback || ok) {
            if let Some(file) = &self.app.seen {
                let _ = file.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(file, "seen\n"); // not possible: the step comes at the next start
            }
            STEP.store(false, SeqCst);
            self.step = Step::Off;
            self.held = ctx.input(|i| {
                let keys = [Key::Enter, Key::Space, Key::Escape].into_iter();
                keys.filter(|k| i.keys_down.contains(k)).collect()
            });
            ctx.memory_mut(|m| match (before, m.focused()) {
                (Some(before), _) => m.request_focus(before),
                (None, Some(now)) => m.surrender_focus(now),
                _ => {}
            });
            if feedback {
                open();
            }
        }
        // The app draws below the step, but it gets no key and no wheel. (`behind` lets Quit pass.)
        ctx.input_mut(|i| {
            i.events.clear();
            i.raw.dropped_files.clear();
            i.smooth_scroll_delta = Vec2::ZERO;
        });
    }

    /// The card of the step. Gives back if `Send Feedback` and `Got It` were pressed.
    fn card(&self, ui: &mut Ui, got_it: bool) -> (bool, bool) {
        let (bg, fg) = look(ui);
        let page = ui.ctx().content_rect();
        let low = page.height() < 400.0;
        let (edge, gap) = if low { (16, 4.0) } else { (24, 10.0) };
        let wide = (page.width() - 24.0).min(440.0) - 32.0; // with its edges at most 440 px
        ui.ctx()
            .accesskit_node_builder(ui.layer_id().id, |dialog| dialog.set_label(STEP_TITLE));
        egui::Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, bg.lerp_to_gamma(fg, 0.3)))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(16, edge))
            .show(ui, |ui| {
                ui.set_width(wide);
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), egui::Sense::hover());
                    paint(ui.painter(), rect, (bg, fg), 0.07, false);
                    ui.add_space(gap);
                    ui.heading(RichText::new(STEP_TITLE).strong());
                    ui.add_space(gap);
                    let text = format!(
                        "Press this button at the top right at any time. Tell us what is broken, \
                         what you miss, or what you think of {}.",
                        self.app.name
                    );
                    balanced(ui, text);
                    ui.add_space(gap / 2.0);
                    let answer = "Leave your email, and we will respond to you within 24 hours.";
                    balanced(ui, RichText::new(answer).strong());
                    ui.add_space(2.0 * gap);
                    ui.horizontal(|ui| {
                        let size = vec2((wide - ui.spacing().item_spacing.x) / 2.0, 40.0);
                        let middle = egui::Layout::centered_and_justified(egui::Direction::TopDown);
                        let mut half = |button| {
                            let add = |ui: &mut Ui| ring(ui, button, fg);
                            ui.allocate_ui_with_layout(size, middle, add).inner
                        };
                        let feedback = half(Button::new("Send Feedback"));
                        let ok = half(main("Got It", bg, fg));
                        // The keyboard stays on the two buttons.
                        let on = if got_it { ok.id } else { feedback.id };
                        ui.memory_mut(|m| {
                            if !m.has_focus(on) {
                                m.request_focus(on);
                            }
                            let all = egui::EventFilter {
                                tab: true,
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                escape: true,
                            };
                            m.set_focus_lock_filter(on, all);
                        });
                        (feedback.clicked(), ok.clicked())
                    })
                    .inner
                })
                .inner
            })
            .inner
    }

    /// The lines below "Also sent:".
    fn details(&self, ctx: &Context) -> String {
        let (size, log) = (
            ctx.content_rect().size(),
            LOG.lock().unwrap_or_else(PoisonError::into_inner),
        );
        let device = DEVICE.get().map_or(std::env::consts::OS, String::as_str);
        let mut lines = vec![format!(
            "{} {} on {device}, {:.0} x {:.0}",
            self.app.name, self.app.version, size.x, size.y
        )];
        for (name, list, between) in [("Pages", &log[0], " > "), ("Messages", &log[1], " | ")] {
            if !list.is_empty() {
                lines.push(format!("{name}: {}", list.join(between)));
            }
        }
        cut(&lines.join("\n"), 950)
    }

    fn draw(&mut self, ui: &mut Ui, first: bool) {
        let (bg, fg) = look(ui);
        let page = ui.max_rect();
        ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, bg);
        let wide = (page.width() - 32.0).min(560.0);
        let top = if cfg!(target_os = "macos") {
            36.0
        } else {
            16.0
        }; // the title bar of a Mac lies over the page
        let column = Rect::from_min_max(
            pos2(page.center().x - wide / 2.0, page.top() + top),
            pos2(page.center().x + wide / 2.0, page.bottom() - 8.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
            let edge = egui::Margin::symmetric(4, 0); // room for the ring of the keyboard
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                if ring(ui, Button::new("Close"), fg).clicked() {
                    OPEN.store(false, SeqCst);
                }
                ui.heading(self.app.title);
            });
            ui.add_space(6.0);
            if self.state == State::Sent {
                egui::Frame::new().inner_margin(edge).show(ui, |ui| {
                    ui.heading("Report sent");
                    ui.label(format!(
                        "Thank you. It is now with the people who build {}.",
                        self.app.name
                    ));
                    if !self.email.trim().is_empty() {
                        ui.label(format!("{ANSWER}."));
                    }
                    ui.add_space(8.0);
                    if ring(ui, main("Done", bg, fg), fg).clicked() {
                        OPEN.store(false, SeqCst);
                    }
                });
                return;
            }
            let details = self.details(ui.ctx());
            // The error and the button stay in sight in a small window: the fields scroll above them.
            let high = (ui.available_height() - self.foot).max(60.0);
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .max_height(high)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(edge)
                        .show(ui, |ui| self.fields(ui, fg, first, &details));
                });
            let foot = egui::Frame::new()
                .inner_margin(edge)
                .show(ui, |ui| {
                    if !self.error.is_empty() {
                        ui.label(&self.error);
                    }
                    let free = self.state == State::Write;
                    let ready = free && self.text.trim().chars().count() >= LEAST;
                    let label = if free { "Send Report" } else { "Sending..." };
                    if ui
                        .add_enabled_ui(ready, |ui| ring(ui, main(label, bg, fg), fg))
                        .inner
                        .clicked()
                    {
                        self.send(ui.ctx(), &details);
                    }
                })
                .response
                .rect
                .height()
                + 16.0;
            if (foot - self.foot).abs() > 1.0 {
                self.foot = foot;
                ui.ctx().request_repaint();
            }
        });
    }

    fn fields(&mut self, ui: &mut Ui, fg: Color32, first: bool, details: &str) {
        ui.add_enabled_ui(self.state == State::Write, |ui| {
            let name = ui.label("What went wrong, or what is your idea?").id;
            let hint = "What did you do? What happened? What do you want to see?";
            let field = ui
                .add(
                    TextEdit::multiline(&mut self.text)
                        .hint_text(hint)
                        .desired_rows(7)
                        .desired_width(f32::INFINITY)
                        .margin(vec2(10.0, 8.0)),
                )
                .labelled_by(name);
            if field.changed() {
                self.text = cut(&self.text, MOST);
                self.error.clear();
            }
            if first {
                field.request_focus();
            }
            ui.add_space(8.0);
            ui.label("Screenshots (optional)");
            ui.horizontal_wrapped(|ui| {
                let mut gone = None;
                for (i, p) in self.pictures.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.set_max_width(120.0);
                        ui.add(
                            egui::Image::new(&p.small)
                                .max_size(vec2(120.0, 90.0))
                                .alt_text(format!("Screenshot {}", i + 1)),
                        );
                        let remove = ring(ui, Button::new("Remove"), fg);
                        remove.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("Remove Screenshot {}", i + 1),
                            )
                        });
                        if remove.clicked() {
                            gone = Some(i);
                        }
                    });
                }
                if let Some(i) = gone {
                    self.pictures.remove(i);
                }
                if self.pictures.len() < PICTURES
                    && ring(ui, Button::new("Add Screenshot"), fg).clicked()
                {
                    self.pick(ui.ctx());
                }
            });
            ui.add_space(8.0);
            let name = ui.label("Email (optional)").id;
            let field = ui
                .add(
                    TextEdit::singleline(&mut self.email)
                        .hint_text(ANSWER)
                        .char_limit(320)
                        .desired_width(f32::INFINITY)
                        .margin(vec2(10.0, 8.0)),
                )
                .labelled_by(name);
            if field.gained_focus() {
                field.scroll_to_me(None);
            }
        });
        ui.add_space(8.0);
        ui.small("Also sent:");
        ui.small(details);
        if self.key.is_some() {
            ui.small("The publik account of this app, so that we can answer you.");
        }
    }

    /// The system's file dialog. It must start on the main thread (macOS); the answer comes on its own thread.
    fn pick(&self, ctx: &Context) {
        let answer = rfd::AsyncFileDialog::new()
            .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
            .pick_files();
        self.add(ctx, || {
            pollster::block_on(answer)
                .into_iter()
                .flatten()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
    }

    /// Adds pictures in a thread. For the file dialog, and for an app with its own way to choose.
    pub fn add(&self, ctx: &Context, files: impl FnOnce() -> Vec<PathBuf> + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            for f in files().iter().take(PICTURES) {
                let _ = tx.send(Done::Picture(shrink(f, &ctx)));
                ctx.request_repaint();
            }
        });
    }

    fn send(&mut self, ctx: &Context, details: &str) {
        self.state = State::Sending;
        self.error.clear();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let edge = format!("publik-{:x}-{stamp:x}", std::process::id());
        let description = format!("{}\n\n{details}", self.text.trim());
        let mut fields = vec![
            ("appSlug", self.app.slug),
            ("surface", "in_app"),
            ("appVersion", &self.app.version),
            ("platform", std::env::consts::OS),
            ("description", &description),
        ];
        if !self.email.trim().is_empty() {
            fields.push(("email", self.email.trim()));
        }
        let body = form(&fields, &self.pictures, &edge);
        // publik reads the platform from the name of the client.
        let system = match std::env::consts::OS {
            "macos" => "Macintosh",
            "windows" => "Windows",
            _ => "Linux",
        };
        let agent = format!("{}/{} ({system})", self.app.name, self.app.version);
        let (url, key, tx, ctx) = (
            self.app.url.clone(),
            self.key.clone(),
            self.tx.clone(),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let _ = tx.send(Done::Sent(post(&url, &agent, key.as_deref(), &edge, &body)));
            ctx.request_repaint();
        });
    }
}

/// The app's own surface and text colors. Some apps have a text color that is near the surface.
pub(crate) fn colors(v: &egui::Visuals) -> (Color32, Color32) {
    let (bg, fg) = (v.panel_fill.to_opaque(), v.text_color());
    let (dark, near) = (
        bg.intensity() < 0.5,
        (bg.intensity() - fg.intensity()).abs() < 0.55,
    );
    (
        bg,
        if !near {
            fg
        } else if dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        },
    )
}

/// Sizes and colors of the page, all made from the app's two colors.
fn look(ui: &mut Ui) -> (Color32, Color32) {
    let (bg, fg) = colors(ui.visuals());
    let s = ui.style_mut();
    s.text_styles = [
        (TextStyle::Heading, 22.0),
        (TextStyle::Body, 15.0),
        (TextStyle::Button, 15.0),
        (TextStyle::Small, 13.0),
        (TextStyle::Monospace, 14.0),
    ]
    .map(|(name, size)| (name, egui::FontId::proportional(size)))
    .into();
    (
        s.spacing.item_spacing,
        s.spacing.button_padding,
        s.spacing.interact_size.y,
    ) = (vec2(8.0, 6.0), vec2(14.0, 6.0), 32.0);
    let v = &mut s.visuals;
    (
        v.override_text_color,
        v.weak_text_color,
        v.text_edit_bg_color,
    ) = (
        Some(fg),
        Some(bg.lerp_to_gamma(fg, 0.75)),
        Some(bg.lerp_to_gamma(fg, 0.05)),
    );
    let w = &mut v.widgets;
    for (w, fill, line) in [
        (&mut w.inactive, 0.08, 0.45),
        (&mut w.hovered, 0.16, 0.6),
        (&mut w.active, 0.22, 1.0),
    ] {
        (w.weak_bg_fill, w.bg_fill, w.expansion) =
            (bg.lerp_to_gamma(fg, fill), bg.lerp_to_gamma(fg, fill), 0.0);
        (w.bg_stroke, w.corner_radius) = (Stroke::new(1.0, bg.lerp_to_gamma(fg, line)), 8.into());
    }
    (bg, fg)
}

fn main(text: &str, bg: Color32, fg: Color32) -> Button<'static> {
    Button::new(RichText::new(text).color(bg).strong())
        .fill(fg)
        .min_size(vec2(0.0, 40.0))
}

/// A button that shows a ring when the keyboard is on it.
fn ring(ui: &mut Ui, button: Button<'_>, fg: Color32) -> Response {
    let r = ui.add(button);
    if r.has_focus() {
        if r.gained_focus() {
            r.scroll_to_me(None);
        }
        ui.painter().rect_stroke(
            r.rect.expand(2.0),
            10.0,
            Stroke::new(2.0, fg),
            egui::StrokeKind::Outside,
        );
    }
    r
}

/// The round button with the bug. In a bar: `button(ui, 32.0)`.
pub fn button(ui: &mut Ui, size: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, TITLE));
    let (over, focus) = (r.hovered() || r.is_pointer_button_down_on(), r.has_focus());
    let fill = if over { 0.18 } else { 0.07 };
    paint(ui.painter(), rect, colors(ui.visuals()), fill, focus);
    if r.clicked() {
        open();
    }
    r.on_hover_text(TITLE)
}

/// The circle and the bug. `fill`: how much of the text color is in the circle.
fn paint(p: &egui::Painter, rect: Rect, (bg, fg): (Color32, Color32), fill: f32, focus: bool) {
    let size = rect.width();
    let line = if focus {
        Stroke::new(2.0, fg)
    } else {
        Stroke::new(1.0, bg.lerp_to_gamma(fg, 0.3))
    };
    p.circle(
        rect.center(),
        size / 2.0 - 1.0,
        bg.lerp_to_gamma(fg, fill),
        line,
    );
    // The bug on a field of 24 x 24, drawn 20 px large (smaller in a low bar, larger in the step).
    let k = (size - 12.0).clamp(12.0, (size * 20.0 / 36.0).max(20.0)) / 24.0;
    let at = |x: f32, y: f32| rect.center() + vec2(x - 12.0, y - 13.0) * k;
    let ink = Stroke::new(1.8 * k.max(0.7), fg);
    p.rect_stroke(
        Rect::from_min_max(at(8.0, 8.0), at(16.0, 20.0)),
        4.0 * k,
        ink,
        egui::StrokeKind::Middle,
    );
    let head = (0..=8)
        .map(|i| (i as f32 * std::f32::consts::PI / 8.0).sin_cos())
        .map(|(s, c)| at(12.0 - 2.6 * c, 8.0 - 2.6 * s));
    p.line(head.collect(), ink);
    for (a, b, c, d) in [
        (12.0, 12.0, 12.0, 20.0),
        (8.0, 14.0, 3.5, 14.0),
        (16.0, 14.0, 20.5, 14.0),
        (8.3, 10.8, 5.0, 8.5),
        (15.7, 10.8, 19.0, 8.5),
        (8.5, 17.8, 5.5, 20.0),
        (15.5, 17.8, 18.5, 20.0),
    ] {
        p.line_segment([at(a, b), at(c, d)], ink);
    }
}

/// The button at the top right of the window, for a page with no bar. `free` is the distance from
/// the right edge and from the top. Dialogs and menus lie over it.
pub fn corner(ctx: &Context, free: Vec2) {
    egui::Area::new(egui::Id::unique("publik-report"))
        .order(egui::Order::Background)
        .anchor(egui::Align2::RIGHT_TOP, vec2(-free.x, free.y))
        .show(ctx, |ui| button(ui, 36.0));
}

#[cfg(test)]
#[path = "report_tests.rs"]
#[allow(clippy::unwrap_used)]
mod tests;
