//! The egui side of the publik module: the gate panel every Craft app draws before its own UI
//! (`Gate`), and the AI settings every Craft app shows in its preferences (`AiState`: the two
//! cards publik API / your own key, the disclosure, the first-run card, the own-key form).
//! The host renders both inside its own window; this module never opens windows itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use egui::{Color32, FontFamily, FontId, RichText, Ui};

/// The gate card's own ink: one look on every host, whatever its theme. A host's heading font
/// may lack Latin glyphs (VectorCraft drew the title as empty boxes) and its text colour may sit
/// close to its background (GridCraft, PdfCraft and WordCraft drew dark grey on black), so the
/// card names its font family and its colours instead of inheriting them.
#[derive(Clone, Copy)]
struct CardInk {
    fg: Color32,
    soft: Color32,
    fill: Color32,
    line: Color32,
}

impl CardInk {
    fn for_ui(ui: &Ui) -> Self {
        if ui.visuals().dark_mode {
            Self {
                fg: Color32::from_rgb(236, 236, 240),
                soft: Color32::from_rgb(176, 176, 182),
                fill: Color32::from_rgb(20, 20, 22),
                line: Color32::from_rgb(58, 58, 64),
            }
        } else {
            Self {
                fg: Color32::from_rgb(24, 24, 27),
                soft: Color32::from_rgb(95, 95, 102),
                fill: Color32::from_rgb(247, 247, 248),
                line: Color32::from_rgb(214, 214, 220),
            }
        }
    }

    fn text(&self, s: impl Into<String>, size: f32, color: Color32) -> RichText {
        RichText::new(s)
            .font(FontId::new(size, FontFamily::Proportional))
            .color(color)
    }

    fn heading(&self, s: impl Into<String>) -> RichText {
        self.text(s, 22.0, self.fg).strong()
    }

    fn body(&self, s: impl Into<String>) -> RichText {
        self.text(s, 15.0, self.fg)
    }

    fn note(&self, s: impl Into<String>) -> RichText {
        self.text(s, 13.0, self.soft)
    }
}

use crate::client::{Fail, Reply};
use crate::credential::{self, Credential};
use crate::gate::{self, GateUi, Passed, Screen};
use crate::own_key::{self, Service};
use crate::report::{self, Report};
use crate::settings::{AiSettings, PROVIDER_OWN, PROVIDER_PUBLIK};
use crate::{
    AppInfo, Choice, Provider, CTA_ADD_PLAN, CTA_LATER, CTA_SIGN_IN, DISCLOSURE, DISCLOSURE_DATA,
    DISCLOSURE_VERSION, WHY_IT_COSTS,
};

// ---- the gate ---------------------------------------------------------------------------------

/// The screen the gate worker wants on screen, and where the press goes.
struct Shown {
    screen: Screen,
    pressed: Arc<Mutex<Option<&'static str>>>,
}

/// `GateUi` over a shared slot: the worker thread parks a screen in it, the egui host draws the
/// slot each frame and writes the pressed button back.
struct SlotUi {
    slot: Arc<Mutex<Option<Shown>>>,
}

impl GateUi for SlotUi {
    fn show(&mut self, screen: &Screen, done: Arc<AtomicBool>) -> Option<&'static str> {
        let pressed = Arc::new(Mutex::new(None));
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(Shown {
            screen: screen.clone(),
            pressed: pressed.clone(),
        });
        let answer = loop {
            if let Some(id) = pressed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
            {
                break Some(id);
            }
            if done.load(Ordering::SeqCst) {
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
        answer
    }

    fn open_url(&mut self, url: &str) {
        gate::open_in_browser(url);
    }
}

/// Sign in with publik, for an egui app: `gate::ensure_signed_in` on a worker thread, drawn by
/// the host each frame until it passes.
///
/// ```ignore
/// // in the app's state:
/// gate: craft_publik::ui::Gate::new(app_info()),
/// // first thing in the frame, before any UI the app owns:
/// if !self.gate.ui(ui) { return; }
/// ```
///
/// The gate also draws the page "Report a Bug" (`report`) in place of the app, before and after
/// the sign-in. One time for each install, on the first quiet main page after the sign-in, it shows
/// the step "Found a bug? Have an idea?" over the app. The app puts `report::button(ui, 32.0)` at
/// the right end of its top bar and calls `report::open()` from its Help menu. An app that has its
/// shortcuts in `logic` wraps that call in `report::behind`.
pub struct Gate {
    app: AppInfo,
    slot: Arc<Mutex<Option<Shown>>>,
    rx: Option<Receiver<Passed>>,
    pub(crate) passed: Option<Passed>,
    pub(crate) report: Report,
}

/// The page "Report a Bug" of this app. `step`: with the step that shows the button one time. Its
/// mark lies next to `ai.json`, or in publik's folder when the app names no folder.
pub(crate) fn report_of(app: &AppInfo, step: bool) -> Report {
    let slug = app.slug;
    let mark = |dir: &std::path::PathBuf| dir.join(format!("{slug}-feedback-step"));
    let dir = app.config_dir.clone().or_else(credential::publik_dir);
    Report::new(report::App {
        slug,
        name: app.name,
        version: app.version.to_string(),
        url: crate::api_url(app.endpoints.report),
        title: app.endpoints.report_title,
        key: Box::new(move || credential::read(slug).map(|c| c.key)),
        seen: dir.as_ref().filter(|_| step).map(mark),
    })
}

impl Gate {
    /// Starts the gate at once, on a worker thread.
    pub fn new(app: AppInfo) -> Self {
        #[cfg(target_os = "macos")]
        crate::dock::install(report::open);
        let mut g = Gate {
            report: report_of(&app, true),
            app,
            slot: Arc::new(Mutex::new(None)),
            rx: None,
            passed: None,
        };
        g.start();
        g
    }

    fn start(&mut self) {
        let (tx, rx) = channel();
        let app = self.app.clone();
        let mut ui = SlotUi {
            slot: self.slot.clone(),
        };
        self.rx = Some(rx);
        self.passed = None;
        std::thread::spawn(move || {
            let p = gate::ensure_signed_in(&app, &mut ui);
            let _ = tx.send(p);
        });
    }

    /// A gate that is already past, for a unit test that builds the host's app struct without a
    /// window. It signs nobody in and counts nobody; never use it on a start-up path.
    #[doc(hidden)]
    pub fn for_test(app: AppInfo) -> Self {
        Gate {
            report: report_of(&app, false),
            app,
            slot: Arc::new(Mutex::new(None)),
            rx: None,
            passed: Some(Passed {
                wallet: serde_json::Value::Null,
                choice: None,
            }),
        }
    }

    /// True once the gate passed in this process.
    pub fn passed(&self) -> bool {
        self.passed.is_some()
    }

    /// The wallet and the choice the gate saw, once it passed.
    pub fn result(&self) -> Option<&Passed> {
        self.passed.as_ref()
    }

    /// Drive the gate without drawing (a host that draws the gate itself). True: passed.
    pub fn poll(&mut self) -> bool {
        if let Some(p) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.passed = Some(p);
            self.rx = None;
        }
        if self.rx.is_none() && gate::take_ask_again() {
            self.start();
        }
        self.passed.is_some()
    }

    /// Draw the gate into `ui` when it has not passed. Returns true when the host may draw its
    /// own UI (the gate passed), false when the gate or the page "Report a Bug" is on screen.
    pub fn ui(&mut self, ui: &mut Ui) -> bool {
        let passed = self.poll();
        if self.report.ui(ui) {
            return false;
        }
        if passed {
            self.report.step(ui.ctx());
            return true;
        }
        let top = if cfg!(target_os = "macos") {
            36.0
        } else {
            16.0
        };
        if !ui.visuals().dark_mode {
            // The app draws nothing yet, and the window's own clear color is near black.
            let bg = report::colors(ui.visuals()).0;
            ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, bg);
        }
        report::corner(ui.ctx(), egui::vec2(16.0, top));
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        let shown = self
            .slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|s| (s.screen.clone(), s.pressed.clone()));
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.25).max(24.0));
            ui.set_max_width(460.0);
            let ink = CardInk::for_ui(ui);
            egui::Frame::group(ui.style())
                .fill(ink.fill)
                .stroke(egui::Stroke::new(1.0, ink.line))
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().min(428.0));
                    ui.with_layout(
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| match &shown {
                            None => {
                                ui.label(ink.heading("Sign in with publik"));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(ink.body("Connecting to publik…"));
                                });
                            }
                            Some((s, pressed)) => {
                                ui.label(ink.heading(s.title));
                                ui.add_space(6.0);
                                ui.label(ink.body(s.body.as_str()));
                                if let Some(n) = s.note {
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        if n.starts_with("Waiting") {
                                            ui.spinner();
                                        }
                                        ui.label(ink.note(n));
                                    });
                                }
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    for (i, (id, label)) in s.buttons.iter().enumerate() {
                                        let clicked = if i == 0 {
                                            AiState::primary(ui, label).clicked()
                                        } else {
                                            ui.add(egui::Button::new(ink.body(*label))).clicked()
                                        };
                                        if clicked {
                                            *pressed
                                                .lock()
                                                .unwrap_or_else(PoisonError::into_inner) =
                                                Some(*id);
                                        }
                                    }
                                });
                            }
                        },
                    );
                });
        });
        false
    }
}

// ---- the AI settings --------------------------------------------------------------------------

/// Which screen of the setup flow is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Pick,
    Disclosure,
    Provisioning,
    Card,
    OwnKey,
    Probing,
}

/// What the host should do after drawing a frame of the flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// Open this URL in the system browser (always a publikhq.com link, or the dashboard).
    OpenUrl(String),
    /// The flow finished or was dismissed: close the host window.
    Close,
}

/// A notice a feature left behind (a 402, a retired key): one message, at most one link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub message: String,
    pub link_label: String,
    pub link_url: Option<String>,
}

enum Event {
    Provisioned(Box<Result<Credential, String>>),
    Probed(Result<Vec<String>, String>),
}

/// The live balance and claim state, or why the read failed.
type WalletRead = Result<(Option<i64>, String), String>;

pub struct AiState {
    pub app: AppInfo,
    pub settings: AiSettings,
    pub credential: Option<Credential>,
    pub step: Step,
    pub error: Option<String>,
    pub notice: Option<Notice>,
    /// The last call's "Charged $x · $y left" line, for status bars.
    pub last_charge: String,
    pub key_draft: String,
    pub base_url_draft: String,
    pub model_draft: String,
    pub show_key: bool,
    pub advanced: bool,
    probed: Option<Vec<String>>,
    rx: Option<Receiver<Event>>,
    /// One live read of the wallet per session, so the balance line is not the snapshot from
    /// minting ("$0.00 · link this computer…" on a computer that was linked weeks ago).
    wallet_rx: Option<Receiver<WalletRead>>,
    wallet_checked: bool,
}

impl AiState {
    pub fn new(app: AppInfo) -> Self {
        let settings = AiSettings::load(app.settings_path().as_deref());
        let credential = credential::read(app.slug);
        let mut s = AiState {
            app,
            settings,
            credential,
            step: Step::Pick,
            error: None,
            notice: None,
            last_charge: String::new(),
            key_draft: String::new(),
            base_url_draft: String::new(),
            model_draft: String::new(),
            show_key: false,
            advanced: false,
            probed: None,
            rx: None,
            wallet_rx: None,
            wallet_checked: false,
        };
        s.key_draft = s.settings.own_key.clone();
        s.base_url_draft = s.settings.own_base_url.clone();
        s.model_draft = s.settings.own_model.clone();
        s
    }

    /// Re-read the credential file (the gate may have written it since `new`).
    pub fn reload_credential(&mut self) {
        self.credential = credential::read(self.app.slug);
    }

    pub fn provider(&self) -> Provider {
        crate::resolve(&self.app, &self.settings)
    }

    /// The answer the person gave the gate's plan screen, if any.
    pub fn choice(&self) -> Option<Choice> {
        crate::choice(&self.app, &self.settings)
    }

    /// Show the setup flow on this launch: nothing usable yet and the flow never ran to an end.
    /// After "Use my own key" at the gate, this opens the own-key form.
    pub fn wants_first_run(&self) -> bool {
        !self.settings.setup_done && !self.provider().is_set_up()
    }

    /// A publik install set up from this flow (not from the gate) and never shown its first-run
    /// card.
    pub fn owes_first_card(&self) -> bool {
        self.settings.provider == PROVIDER_PUBLIK
            && self.provider().is_publik()
            && self.credential.is_some()
            && !self.settings.first_card_shown
    }

    pub fn begin(&mut self) {
        self.error = None;
        self.reload_credential();
        self.step = if self.owes_first_card() {
            Step::Card
        } else if self.choice() == Some(Choice::OwnKey) && !self.provider().is_set_up() {
            Step::OwnKey
        } else {
            Step::Pick
        };
    }

    fn save(&mut self) {
        if let Err(e) = self.settings.save(self.app.settings_path().as_deref()) {
            self.error = Some(format!("Could not save AI settings: {e}"));
        }
    }

    /// Read the live balance and claim state once per session, in the background. The pane
    /// keeps showing the credential's snapshot until the answer lands; a failed read changes
    /// nothing. Safe to call every frame.
    pub fn refresh_wallet(&mut self, ctx: &egui::Context) {
        if self.wallet_checked || self.credential.is_none() {
            return;
        }
        let p = self.provider();
        if !p.is_publik() {
            return;
        }
        self.wallet_checked = true;
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.wallet_rx = Some(rx);
        std::thread::spawn(move || {
            let r = crate::client::wallet(&p)
                .map(|v| {
                    (
                        v["balance_micros"].as_i64(),
                        v["claim_state"].as_str().unwrap_or("").to_string(),
                    )
                })
                .map_err(|f| f.message);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    /// Drain finished background work. Call once per frame before drawing.
    pub fn poll(&mut self) {
        if let Some(wrx) = self.wallet_rx.take() {
            match wrx.try_recv() {
                Ok(Ok((micros, state))) => {
                    if let Some(c) = &mut self.credential {
                        if micros.is_some() {
                            c.balance_micros = micros;
                        }
                        if !state.is_empty() {
                            c.claim_state = state;
                        }
                        let _ = credential::write(self.app.slug, c);
                    }
                }
                Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => self.wallet_rx = Some(wrx),
            }
        }
        let Some(rx) = self.rx.take() else { return };
        let mut done = false;
        loop {
            let ev = match rx.try_recv() {
                Ok(ev) => ev,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    done = true;
                    self.error =
                        Some("The background task stopped unexpectedly. Try again.".into());
                    if matches!(self.step, Step::Provisioning | Step::Probing) {
                        self.step = Step::Pick;
                    }
                    break;
                }
            };
            done = true;
            match ev {
                Event::Provisioned(r) => match *r {
                    Ok(c) => {
                        self.credential = Some(c);
                        self.use_publik();
                    }
                    Err(e) => {
                        self.error = Some(e);
                        self.step = Step::Pick;
                    }
                },
                Event::Probed(Ok(ids)) => {
                    let service = Service::detect(&self.key_draft);
                    if self.model_draft.trim().is_empty() {
                        self.model_draft = own_key::pick_model(service, &ids);
                    }
                    self.probed = Some(ids);
                    self.settings.provider = PROVIDER_OWN.into();
                    self.settings.own_key = self.key_draft.trim().to_string();
                    self.settings.own_base_url = self.base_url_draft.trim().to_string();
                    self.settings.own_model = self.model_draft.trim().to_string();
                    self.settings.setup_done = true;
                    crate::set_choice(&self.app, Some(Choice::OwnKey));
                    self.save();
                    self.error = None;
                    self.step = Step::OwnKey;
                }
                Event::Probed(Err(e)) => {
                    self.error = Some(e);
                    self.step = Step::OwnKey;
                }
            }
        }
        if !done {
            self.rx = Some(rx);
        }
    }

    /// The person chose publik API with a credential on disk: store the choice, show the card.
    fn use_publik(&mut self) {
        self.settings.provider = PROVIDER_PUBLIK.into();
        self.settings.disclosure_accepted = DISCLOSURE_VERSION;
        self.settings.setup_done = true;
        crate::set_choice(&self.app, Some(Choice::Publik));
        self.save();
        self.error = None;
        self.step = Step::Card;
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    fn start_provision(&mut self, ctx: &egui::Context) {
        self.reload_credential();
        if self.credential.is_some() {
            // The gate provisioned this computer at start-up.
            self.use_publik();
            return;
        }
        let (tx, rx) = channel();
        let app = self.app.clone();
        let ctx = ctx.clone();
        self.rx = Some(rx);
        self.step = Step::Provisioning;
        std::thread::spawn(move || {
            let r = crate::provision::provision(&app);
            let _ = tx.send(Event::Provisioned(Box::new(r)));
            ctx.request_repaint();
        });
    }

    fn start_probe(&mut self, ctx: &egui::Context) {
        let key = self.key_draft.trim().to_string();
        let service = Service::detect(&key);
        let base = if self.base_url_draft.trim().is_empty() {
            service.base_url().to_string()
        } else {
            self.base_url_draft.trim().to_string()
        };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.rx = Some(rx);
        self.step = Step::Probing;
        std::thread::spawn(move || {
            let r = own_key::probe(service, &base, &key);
            let _ = tx.send(Event::Probed(r));
            ctx.request_repaint();
        });
    }

    /// Record a failed call: a 402 or a retired key becomes the notice; the person keeps working.
    pub fn note_fail(&mut self, f: &Fail) {
        if f.status == 402 || f.reprovision || f.status == 401 {
            self.notice = Some(Notice {
                message: f.message.clone(),
                link_label: f.link_label.clone(),
                link_url: f.link_url.clone(),
            });
        }
        if f.reprovision {
            credential::forget(self.app.slug);
            self.credential = None;
            gate::ask_again();
        }
    }

    /// Record a successful call: live balance and claim state, and the charge line.
    pub fn note_reply(&mut self, r: &Reply) {
        self.last_charge = r.charge_line();
        if let Some(c) = &mut self.credential {
            if let Some(b) = r.balance_micros {
                c.balance_micros = Some(b);
            }
            if let Some(s) = &r.claim_state {
                c.claim_state = s.clone();
            }
        }
        self.notice = None;
    }

    pub fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    pub fn status_line(&self) -> String {
        let p = self.provider();
        match (&p, &self.credential) {
            (Provider::Publik { .. }, Some(c)) => format!(
                "publik API · {}",
                crate::balance_line(c.balance_micros, &c.claim_state)
            ),
            _ => p.label(),
        }
    }

    /// The blue button, the same on every host: white words on publik's blue, in the
    /// proportional family, whatever the host's selection colours are.
    fn primary(ui: &mut Ui, label: &str) -> egui::Response {
        let text = RichText::new(label)
            .font(FontId::new(15.0, FontFamily::Proportional))
            .strong()
            .color(Color32::WHITE);
        ui.add(
            egui::Button::new(text)
                .fill(Color32::from_rgb(59, 130, 246))
                .min_size(egui::vec2(0.0, 26.0)),
        )
    }

    // ---- the setup flow -------------------------------------------------------------------------

    /// Draw the current step. The host wraps this in its own dialog window.
    pub fn setup_ui(&mut self, ui: &mut Ui) -> Action {
        self.poll();
        let ctx = ui.ctx().clone();
        self.refresh_wallet(&ctx);
        ui.set_max_width(460.0);
        match self.step {
            Step::Pick => self.pick_ui(ui),
            Step::Disclosure => self.disclosure_ui(ui, &ctx),
            Step::Provisioning => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Setting up publik API on this computer…");
                });
                Action::None
            }
            Step::Card => self.card_ui(ui),
            Step::OwnKey | Step::Probing => self.own_key_ui(ui, &ctx),
        }
    }

    fn pick_ui(&mut self, ui: &mut Ui) -> Action {
        let mut action = Action::None;
        ui.label(format!("{} can use AI for a few of its tools. Pick how, or come back to this later from Options.", self.app.name));
        ui.add_space(8.0);
        let current = self.provider();
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("publik API").strong());
                if current.is_publik() {
                    ui.label(RichText::new("· in use").weak());
                }
            });
            ui.label(
                "No key to paste. Priced per use in dollars from your publik plan or balance.",
            );
            ui.add_space(4.0);
            if self.app.can_provision() {
                if Self::primary(ui, "Connect your plan").clicked() {
                    self.error = None;
                    self.step = Step::Disclosure;
                }
            } else {
                ui.label(RichText::new("This build has no publik API app token.").weak());
            }
        });
        ui.add_space(6.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Your own key").strong());
                if matches!(current, Provider::Own { .. }) {
                    ui.label(RichText::new("· in use").weak());
                }
            });
            ui.label("Paste a key from OpenAI, OpenRouter, Groq, Google or Anthropic. Billed by that service, not by publik.");
            ui.add_space(4.0);
            if ui.button("Use my own key").clicked() {
                self.error = None;
                self.step = Step::OwnKey;
            }
        });
        if let Some(e) = &self.error {
            ui.add_space(6.0);
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(CTA_LATER).clicked() {
                self.settings.setup_done = true;
                self.save();
                action = Action::Close;
            }
        });
        action
    }

    fn disclosure_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) -> Action {
        ui.label(RichText::new("Before publik API is set up").strong());
        ui.add_space(4.0);
        ui.label(DISCLOSURE);
        ui.add_space(4.0);
        ui.label(DISCLOSURE_DATA);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label("The terms: ");
            ui.hyperlink_to("publikhq.com/terms", "https://publikhq.com/terms#api");
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if Self::primary(ui, "Continue").clicked() {
                self.start_provision(ctx);
            }
            if ui.button("Back").clicked() {
                self.step = Step::Pick;
            }
        });
        Action::None
    }

    fn card_ui(&mut self, ui: &mut Ui) -> Action {
        let mut action = Action::None;
        let Some(c) = self.credential.clone() else {
            self.step = Step::Pick;
            return Action::None;
        };
        ui.label(RichText::new("publik API is set up on this computer").strong());
        ui.add_space(4.0);
        ui.label(
            RichText::new(crate::balance_line(
                c.balance_micros.or(Some(0)),
                &c.claim_state,
            ))
            .strong(),
        );
        ui.add_space(4.0);
        ui.label(if c.cost_sentence.is_empty() {
            WHY_IT_COSTS
        } else {
            c.cost_sentence.as_str()
        });
        ui.add_space(8.0);
        let claimed = c.claim_state == "claimed";
        ui.horizontal(|ui| {
            if claimed {
                if !c.add_credit_url.is_empty() && Self::primary(ui, CTA_ADD_PLAN).clicked() {
                    action = Action::OpenUrl(c.add_credit_url.clone());
                }
            } else if !c.claim_url.is_empty() && Self::primary(ui, CTA_SIGN_IN).clicked() {
                action = Action::OpenUrl(c.claim_url.clone());
            }
            if ui
                .button(if claimed { "Done" } else { CTA_LATER })
                .clicked()
            {
                action = Action::Close;
            }
        });
        if !self.settings.first_card_shown {
            self.settings.first_card_shown = true;
            self.save();
        }
        action
    }

    fn own_key_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) -> Action {
        let mut action = Action::None;
        let probing = self.step == Step::Probing;
        ui.label(RichText::new("Your own key").strong());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_enabled(
                !probing,
                egui::TextEdit::singleline(&mut self.key_draft)
                    .password(!self.show_key)
                    .desired_width(300.0)
                    .hint_text("sk-…, sk-or-…, gsk_…, AIza…, sk-ant-…"),
            );
            ui.checkbox(&mut self.show_key, "Show");
        });
        let service = Service::detect(&self.key_draft);
        if !self.key_draft.trim().is_empty() {
            ui.label(RichText::new(format!("Looks like a {} key.", service.name())).weak());
        }
        ui.add_space(2.0);
        ui.collapsing("Advanced", |ui| {
            egui::Grid::new("craft_publik_own_advanced")
                .num_columns(2)
                .spacing(egui::vec2(12.0, 6.0))
                .show(ui, |ui| {
                    ui.label("Base URL");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.base_url_draft)
                            .desired_width(300.0)
                            .hint_text(service.base_url()),
                    );
                    ui.end_row();
                    ui.label("Model");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.model_draft)
                            .desired_width(300.0)
                            .hint_text(service.default_model()),
                    );
                    ui.end_row();
                });
        });
        if let Some(ids) = &self.probed {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "The key works: {} models available. Using {}.",
                    ids.len(),
                    self.settings.own_model
                ))
                .color(ui.visuals().hyperlink_color),
            );
        }
        if let Some(e) = &self.error {
            ui.add_space(4.0);
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if probing {
                ui.spinner();
                ui.label("Checking the key…");
            } else {
                let can = !self.key_draft.trim().is_empty()
                    && (service != Service::Other || !self.base_url_draft.trim().is_empty());
                if ui
                    .add_enabled(can, egui::Button::new("Check and use this key"))
                    .clicked()
                {
                    self.error = None;
                    self.probed = None;
                    self.start_probe(ctx);
                }
                if self.probed.is_some() && ui.button("Done").clicked() {
                    action = Action::Close;
                }
                if ui.button("Back").clicked() {
                    self.step = Step::Pick;
                }
            }
        });
        action
    }

    // ---- the preferences section ----------------------------------------------------------------

    /// The AI section of the app's Options page. `open_setup` is set when the person wants the flow.
    pub fn options_ui(&mut self, ui: &mut Ui, open_setup: &mut bool) -> Action {
        self.poll();
        if self.credential.is_none() {
            self.reload_credential();
        }
        self.refresh_wallet(ui.ctx());
        let mut action = Action::None;
        let p = self.provider();
        let cred = self.credential.clone();
        ui.label(self.status_line());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .button(if p.is_set_up() {
                    "Change…"
                } else {
                    "Set up AI…"
                })
                .clicked()
            {
                self.begin();
                *open_setup = true;
            }
            match (&p, &cred) {
                (Provider::Publik { .. }, Some(c)) => {
                    if c.claim_state == "claimed" {
                        if !c.add_credit_url.is_empty() && ui.button(CTA_ADD_PLAN).clicked() {
                            action = Action::OpenUrl(c.add_credit_url.clone());
                        }
                    } else if !c.claim_url.is_empty() && ui.button(CTA_SIGN_IN).clicked() {
                        action = Action::OpenUrl(c.claim_url.clone());
                    }
                    if ui.button("Dashboard").clicked() {
                        action = Action::OpenUrl(crate::DASHBOARD_URL.into());
                    }
                }
                (Provider::Own { .. }, _) => {
                    let remove = ui.button("Remove key").clicked();
                    if remove {
                        self.settings.own_key = String::new();
                        self.settings.provider = String::new();
                        self.key_draft = String::new();
                        self.probed = None;
                        crate::set_choice(&self.app, None);
                        self.save();
                    }
                }
                _ => {}
            }
            if cred.is_some() && ui.button("Sign out of publik on this computer").clicked() {
                // Forgets this computer's key; the gate asks for a sign-in again at once.
                credential::forget(self.app.slug);
                self.credential = None;
                self.settings.provider = String::new();
                self.settings.first_card_shown = false;
                self.save();
                gate::ask_again();
            }
        });
        if let Some(c) = &self.credential {
            if p.is_publik() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(if c.cost_sentence.is_empty() {
                        WHY_IT_COSTS
                    } else {
                        c.cost_sentence.as_str()
                    })
                    .weak(),
                );
            }
        }
        if let Some(n) = self.notice.clone() {
            ui.add_space(6.0);
            ui.colored_label(ui.visuals().warn_fg_color, &n.message);
            if let Some(u) = &n.link_url {
                if ui.button(&n.link_label).clicked() {
                    action = Action::OpenUrl(u.clone());
                }
            }
        }
        action
    }

    /// A small bar a feature shows under its result: the notice (with its one link) or the charge.
    pub fn result_bar(&mut self, ui: &mut Ui) -> Action {
        if self.credential.is_none() {
            self.reload_credential();
        }
        self.refresh_wallet(ui.ctx());
        self.poll();
        let mut action = Action::None;
        if let Some(n) = self.notice.clone() {
            ui.colored_label(ui.visuals().warn_fg_color, &n.message);
            ui.horizontal(|ui| {
                if let Some(u) = &n.link_url {
                    if Self::primary(ui, &n.link_label).clicked() {
                        action = Action::OpenUrl(u.clone());
                    }
                }
                if ui.button("Dismiss").clicked() {
                    self.notice = None;
                }
            });
        } else if !self.last_charge.is_empty() {
            ui.label(RichText::new(&self.last_charge).weak());
        }
        action
    }
}

/// Run `f` on a thread and get its answer later. The host polls the receiver each frame.
pub fn spawn<T: Send + 'static>(
    ctx: &egui::Context,
    f: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let r = f();
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    rx
}
