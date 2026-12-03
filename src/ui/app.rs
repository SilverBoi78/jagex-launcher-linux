//! Launcher state and layout.
//!
//! Anything that touches the network — signing in, checking for client updates,
//! downloading — runs on a worker thread and reports back through [`Log`] and a channel,
//! so the window never blocks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use super::theme;
use crate::auth::session::SessionExpired;
use crate::clients::{self, JxEnv};
use crate::log::Log;
use crate::store::{Config, Session};

/// The clients the launcher can start.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Client {
    RuneLite,
    Rs3,
    Osrs,
}

impl Client {
    const ALL: [Client; 3] = [Client::RuneLite, Client::Rs3, Client::Osrs];

    fn title(self) -> &'static str {
        match self {
            Client::RuneLite => "RuneLite",
            Client::Rs3 => "RuneScape 3",
            Client::Osrs => "Old School",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Client::RuneLite => "Old School, third-party client",
            Client::Rs3 => "Official native Linux client",
            Client::Osrs => "Official client, via Wine",
        }
    }

    fn monogram(self) -> &'static str {
        match self {
            Client::RuneLite => "RL",
            Client::Rs3 => "RS3",
            Client::Osrs => "OS",
        }
    }

    fn badge(self) -> theme::Badge {
        match self {
            Client::RuneLite => theme::Badge::Blue,
            Client::Rs3 => theme::Badge::Gold,
            Client::Osrs => theme::Badge::Green,
        }
    }
}

/// Messages from worker threads back to the UI.
enum Event {
    LoggedIn(Box<Session>),
    SessionRefreshed(Box<Session>),
    LoggedOut,
    Done,
}

pub struct App {
    session: Option<Session>,
    config: Config,
    log: Log,
    selected_character: Option<String>,
    /// One network operation at a time, so buttons can be disabled while it runs.
    busy: Arc<AtomicBool>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    show_settings: bool,
    /// Whether the full log is expanded above the status bar.
    show_log: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let log = Log::new();

        let session = match Session::load() {
            Ok(session) => session,
            Err(e) => {
                log.error(e);
                None
            }
        };
        let config = Config::load().unwrap_or_else(|e| {
            log.error(e);
            Config::default()
        });

        let selected_character = session.as_ref().and_then(|s| {
            s.selected_character
                .clone()
                .filter(|name| s.account.character_names().contains(name))
                .or_else(|| s.account.character_names().first().cloned())
        });

        match &session {
            Some(_) => log.info("signed in — ready to play"),
            None => log.info("not signed in"),
        }

        let (tx, rx) = channel();
        Self {
            session,
            config,
            log,
            selected_character,
            busy: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
            show_settings: false,
            show_log: false,
        }
    }

    fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Runs `task` on a worker thread, holding the busy flag for its duration.
    ///
    /// Returns without doing anything if an operation is already in flight, so a double
    /// click cannot start two downloads.
    fn spawn<F>(&self, ctx: &egui::Context, task: F)
    where
        F: FnOnce(&Log, &Sender<Event>) -> anyhow::Result<()> + Send + 'static,
    {
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let log = self.log.clone();
        let tx = self.tx.clone();
        let busy = self.busy.clone();
        let ctx = ctx.clone();

        std::thread::spawn(move || {
            if let Err(e) = task(&log, &tx) {
                log.error(format!("{e:#}"));
            }
            busy.store(false, Ordering::SeqCst);
            let _ = tx.send(Event::Done);
            ctx.request_repaint();
        });
    }

    fn sign_in(&mut self, ctx: &egui::Context) {
        self.spawn(ctx, |log, tx| {
            log.info("opening the sign-in window...");
            let session = run_login_window()?;
            session.save()?;
            log.info("signed in");
            let _ = tx.send(Event::LoggedIn(Box::new(session)));
            Ok(())
        });
    }

    fn sign_out(&mut self, ctx: &egui::Context) {
        self.spawn(ctx, |log, tx| {
            Session::clear()?;
            log.info("signed out");
            let _ = tx.send(Event::LoggedOut);
            Ok(())
        });
    }

    /// Re-reads the character list, which also proves the stored session is still valid.
    fn refresh_characters(&mut self, ctx: &egui::Context) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.spawn(ctx, move |log, tx| {
            let crate::store::AccountSession::Jagex { session_id, .. } = &session.account else {
                return Ok(()); // legacy accounts have no character list to refresh
            };
            let session_id = session_id.clone();

            let client = crate::login::http_client()?;
            match crate::auth::session::fetch_accounts(&client, &session_id) {
                Ok(accounts) => {
                    let mut session = session;
                    session.account = crate::store::AccountSession::Jagex {
                        session_id,
                        accounts,
                    };
                    session.save()?;
                    log.info("character list refreshed");
                    let _ = tx.send(Event::SessionRefreshed(Box::new(session)));
                }
                Err(e) if e.downcast_ref::<SessionExpired>().is_some() => {
                    // A lapsed session is not an error to shrug at — it means the stored
                    // credentials are useless and the user has to sign in again.
                    log.error(format!("{e:#}"));
                    Session::clear()?;
                    let _ = tx.send(Event::LoggedOut);
                }
                // Anything else (offline, Jagex having a bad minute) says nothing about
                // the session itself, so keep it rather than signing the user out.
                Err(e) => return Err(e),
            }
            Ok(())
        });
    }

    fn launch(&mut self, ctx: &egui::Context, which: Client) {
        let (Some(session), Some(character)) =
            (self.session.clone(), self.selected_character.clone())
        else {
            self.log.error("sign in and pick a character first");
            return;
        };
        let config = self.config.clone();
        let close_after = config.close_after_launch;
        let ctx_for_close = ctx.clone();

        self.spawn(ctx, move |log, tx| {
            let client = crate::login::http_client()?;

            // A legacy account hands its access token to the game, so it has to be fresh.
            let mut session = session;
            if clients::refresh_tokens_if_needed(&mut session, &client, log)? {
                let _ = tx.send(Event::SessionRefreshed(Box::new(session.clone())));
            }

            // A Jagex account hands over its game session instead, which can lapse while
            // the launcher still looks signed in. Starting the game with a dead one only
            // gets "failed to log in" at the client's login screen, so check it first.
            if let Err(e) = clients::check_game_session(&mut session, &client) {
                if e.downcast_ref::<SessionExpired>().is_some() {
                    Session::clear()?;
                    let _ = tx.send(Event::LoggedOut);
                    anyhow::bail!("your game session has expired — sign in again, then press Play");
                }
                return Err(e.context("could not check the game session with Jagex"));
            }
            session.selected_character = Some(character.clone());
            session.save()?;
            let _ = tx.send(Event::SessionRefreshed(Box::new(session.clone())));

            let jx = JxEnv::for_character(&session, &character)?;

            let (launch, wrapper) = match which {
                Client::RuneLite => (
                    clients::runelite::prepare(config.runelite_custom_jar.as_deref(), false, log)?,
                    config.runelite_launch_command.clone(),
                ),
                Client::Rs3 => (
                    clients::rs3::prepare(
                        &client,
                        config.rs3_package_repo.as_deref(),
                        config.rs3_config_uri.as_deref(),
                        log,
                    )?,
                    config.rs3_launch_command.clone(),
                ),
                Client::Osrs => (
                    clients::osrs::prepare(&client, log)?,
                    config.osrs_launch_command.clone(),
                ),
            };

            clients::spawn(launch, &jx, wrapper.as_deref(), log)?;

            if close_after {
                ctx_for_close.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Ok(())
        });

        // Remember the choice for next time.
        if let Some(session) = &mut self.session {
            session.selected_character = self.selected_character.clone();
            if let Err(e) = session.save() {
                self.log.error(e);
            }
        }
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::LoggedIn(session) | Event::SessionRefreshed(session) => {
                    let names = session.account.character_names();
                    // Keep the current pick if it still exists, else fall back to the first.
                    if !self
                        .selected_character
                        .as_ref()
                        .is_some_and(|c| names.contains(c))
                    {
                        self.selected_character = names.first().cloned();
                    }
                    self.session = Some(*session);
                }
                Event::LoggedOut => {
                    self.session = None;
                    self.selected_character = None;
                }
                Event::Done => {}
            }
        }
    }

    fn save_config(&self) {
        if let Err(e) = self.config.save() {
            self.log.error(e);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_events();

        let ctx = ui.ctx().clone();
        let p = theme::palette(ui);

        // Downloads update the log from a worker thread; keep repainting while they run.
        if self.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        egui::Panel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .inner_margin(egui::Margin::symmetric(18, 12)),
            )
            .show(ui, |ui| self.header(ui, &ctx));

        // The first bottom panel added sits lowest, so the status bar goes in before the
        // log it expands into.
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .inner_margin(egui::Margin::symmetric(18, 8)),
            )
            .show(ui, |ui| self.status_bar(ui));

        if self.show_log {
            egui::Panel::bottom("log")
                .resizable(true)
                .default_size(170.0)
                .min_size(80.0)
                .frame(
                    egui::Frame::new()
                        .fill(p.sunken)
                        .inner_margin(egui::Margin::symmetric(18, 10)),
                )
                .show(ui, |ui| self.log_pane(ui));
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.bg)
                    .inner_margin(egui::Margin::symmetric(18, 16)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.show_settings {
                            self.settings_pane(ui);
                        } else {
                            self.home(ui, &ctx);
                        }
                    });
            });
    }
}

impl App {
    /// Product name on the left; the account and window-level actions on the right.
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = theme::palette(ui);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    egui::RichText::new("rsclient")
                        .text_style(theme::title_style())
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    egui::RichText::new("RuneScape launcher for Linux")
                        .small()
                        .weak(),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Right-to-left: the first widget added is the rightmost.
                ui.toggle_value(&mut self.show_settings, "⚙ Settings")
                    .on_hover_text("Launcher settings");

                if let Some(session) = &self.session {
                    let account = session
                        .account_name
                        .clone()
                        .or_else(|| self.selected_character.clone())
                        .unwrap_or_else(|| "Signed in".to_string());

                    if ui
                        .add_enabled(!self.is_busy(), egui::Button::new("Sign out"))
                        .clicked()
                    {
                        self.sign_out(ctx);
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&account).strong().color(p.text));
                    theme::avatar(ui, &account);
                }
            });
        });
    }

    /// The main view: who you are playing as, then one card per client.
    fn home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.session.is_some() {
            self.character_picker(ui, ctx);
        } else {
            self.welcome(ui, ctx);
        }

        ui.add_space(18.0);
        theme::section_label(ui, "Games");
        ui.add_space(2.0);

        let ready = self.session.is_some() && self.selected_character.is_some() && !self.is_busy();
        for which in Client::ALL {
            self.client_card(ui, ctx, which, ready);
            ui.add_space(4.0);
        }
    }

    fn character_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let names = self
            .session
            .as_ref()
            .map(|s| s.account.character_names())
            .unwrap_or_default();

        theme::section_label(ui, "Playing as");
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let selected = self
                .selected_character
                .clone()
                .unwrap_or_else(|| "—".to_string());
            egui::ComboBox::from_id_salt("character")
                .selected_text(egui::RichText::new(selected).strong())
                .show_ui(ui, |ui| {
                    for name in &names {
                        ui.selectable_value(&mut self.selected_character, Some(name.clone()), name);
                    }
                });

            if ui
                .add_enabled(!self.is_busy(), egui::Button::new("⟳"))
                .on_hover_text("Re-read the character list and check the session")
                .clicked()
            {
                self.refresh_characters(ctx);
            }

            let count = match names.len() {
                1 => "1 character on this account".to_string(),
                n => format!("{n} characters on this account"),
            };
            ui.label(egui::RichText::new(count).small().weak());
        });
    }

    /// Shown in place of the character picker until the user signs in.
    fn welcome(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = theme::palette(ui);
        theme::card(p)
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Welcome").heading().color(p.text));
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(
                        "Sign in with your Jagex account to pick a character and play. \
                         You sign in on Jagex's own page, and your session is kept only \
                         on this computer.",
                    )
                    .weak(),
                );
                ui.add_space(10.0);
                if ui
                    .add_enabled(
                        !self.is_busy(),
                        theme::primary_button(p, "Sign in with Jagex")
                            .min_size(egui::vec2(0.0, 38.0)),
                    )
                    .clicked()
                {
                    self.sign_in(ctx);
                }
            });
    }

    fn client_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, which: Client, ready: bool) {
        let p = theme::palette(ui);
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::badge(ui, which.badge(), which.monogram());
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add_space(3.0);
                    ui.label(
                        egui::RichText::new(which.title())
                            .text_style(theme::title_style())
                            .color(p.text),
                    );
                    ui.label(egui::RichText::new(which.subtitle()).small().weak());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Only an action that is actually available gets the accent colour;
                    // a faded gold button reads as broken rather than unavailable.
                    let button = if ready {
                        theme::primary_button(p, "▶  Play")
                    } else {
                        egui::Button::new("▶  Play")
                    };
                    let play = ui.add_enabled(ready, button.min_size(egui::vec2(104.0, 38.0)));
                    if play.clicked() {
                        self.launch(ctx, which);
                    }
                    if self.session.is_none() {
                        play.on_disabled_hover_text("Sign in first");
                    }
                });
            });
        });
    }

    fn settings_pane(&mut self, ui: &mut egui::Ui) {
        let p = theme::palette(ui);
        let mut changed = false;

        ui.horizontal(|ui| {
            if ui.button("Back").clicked() {
                self.show_settings = false;
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Settings").heading().color(p.text));
        });
        ui.add_space(12.0);

        theme::section_label(ui, "General");
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            changed |= ui
                .checkbox(
                    &mut self.config.close_after_launch,
                    "Close the launcher after starting a game",
                )
                .changed();
        });
        ui.add_space(14.0);

        theme::section_label(ui, "Clients");
        ui.label(
            egui::RichText::new(
                "Launch wrappers run the game through another command. Use %command% \
                 where the game's own command should go; without it, the wrapper is \
                 used as a prefix.",
            )
            .small()
            .weak(),
        );
        ui.add_space(4.0);

        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            client_heading(ui, Client::RuneLite);
            changed |= field(
                ui,
                "Custom RuneLite jar",
                "runelite_jar",
                &mut self.config.runelite_custom_jar,
                "Empty — download and update automatically",
            );
            changed |= field(
                ui,
                "Launch wrapper",
                "wrap_rl",
                &mut self.config.runelite_launch_command,
                "e.g. gamemoderun %command%",
            );
        });
        ui.add_space(6.0);

        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            client_heading(ui, Client::Rs3);
            changed |= field(
                ui,
                "Package repository",
                "rs3_repo",
                &mut self.config.rs3_package_repo,
                crate::clients::rs3::DEFAULT_PACKAGE_REPO,
            );
            changed |= field(
                ui,
                "Config URI",
                "rs3_config",
                &mut self.config.rs3_config_uri,
                crate::clients::rs3::DEFAULT_CONFIG_URI,
            );
            changed |= field(
                ui,
                "Launch wrapper",
                "wrap_rs3",
                &mut self.config.rs3_launch_command,
                "e.g. gamemoderun %command%",
            );
        });
        ui.add_space(6.0);

        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            client_heading(ui, Client::Osrs);
            changed |= field(
                ui,
                "Launch wrapper",
                "wrap_osrs",
                &mut self.config.osrs_launch_command,
                "e.g. gamemoderun %command%",
            );
        });

        if changed {
            self.save_config();
        }
    }

    /// One line at the bottom: what the launcher last did, and a toggle for the full log.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = theme::palette(ui);
        let last = self.log.snapshot().pop().unwrap_or_default();
        let is_error = last.starts_with("error:");

        ui.horizontal(|ui| {
            if self.is_busy() {
                ui.spinner();
            } else {
                let color = if is_error {
                    p.danger
                } else if self.session.is_some() {
                    p.success
                } else {
                    p.muted
                };
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.0, color);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let toggle = if self.show_log {
                    "Hide log"
                } else {
                    "Show log"
                };
                if ui
                    .add(egui::Button::new(egui::RichText::new(toggle).small()).frame(false))
                    .clicked()
                {
                    self.show_log = !self.show_log;
                }

                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let text = egui::RichText::new(last).small();
                    let text = if is_error {
                        text.color(p.danger)
                    } else {
                        text.weak()
                    };
                    ui.add(egui::Label::new(text).truncate());
                });
            });
        });
    }

    fn log_pane(&mut self, ui: &mut egui::Ui) {
        let p = theme::palette(ui);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for line in self.log.snapshot() {
                    let color = if line.starts_with("error:") {
                        p.danger
                    } else {
                        p.muted
                    };
                    ui.label(egui::RichText::new(line).monospace().color(color));
                }
            });
    }
}

/// A client's name, heading its block of settings.
fn client_heading(ui: &mut egui::Ui, which: Client) {
    let p = theme::palette(ui);
    ui.label(
        egui::RichText::new(which.title())
            .text_style(theme::title_style())
            .color(p.text),
    );
    ui.add_space(2.0);
}

/// A labelled text field bound to an `Option<String>`, where empty means `None`.
fn field(ui: &mut egui::Ui, label: &str, id: &str, value: &mut Option<String>, hint: &str) -> bool {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(label).small().weak());
    let mut text = value.clone().unwrap_or_default();
    let response = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id_salt(id)
            .hint_text(hint.to_owned())
            .margin(egui::Margin::symmetric(10, 7))
            .desired_width(f32::INFINITY),
    );
    if response.changed() {
        *value = Some(text).filter(|t| !t.trim().is_empty());
        true
    } else {
        false
    }
}

/// Runs the login window as a child process and reads back the session it prints.
///
/// The webview needs a GTK main loop of its own, which cannot coexist with the one
/// driving this window — see the module docs in `main.rs`.
fn run_login_window() -> anyhow::Result<Session> {
    use anyhow::{Context, bail};

    let exe = std::env::current_exe().context("could not locate the rsclient binary")?;
    let output = std::process::Command::new(exe)
        .arg("login")
        .output()
        .context("could not start the sign-in window")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        bail!(
            "sign-in failed: {}",
            if message.is_empty() {
                "the sign-in window exited unexpectedly"
            } else {
                message
            }
        );
    }

    serde_json::from_slice(&output.stdout)
        .context("could not read the session from the sign-in window")
}
