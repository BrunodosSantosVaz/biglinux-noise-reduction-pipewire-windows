//! The window: the original app's settings, in its own words (its gettext
//! catalogues), with each control writing `AppSettings` by the same rules as
//! the original `biglinux-microphone-cli set <key>` (src/bin/cli.rs).
//!
//! On top of them, the Windows part: how the voice reaches the other apps
//! (the APO on the real microphone, or a virtual cable), the APO's health with
//! the virtual cable offered when Windows does not run it, and About.

use crate::apo::{self, Endpoint, Health};
use crate::devices::{self, DeviceChoice, Mode};
use crate::engine::Engine;
use crate::i18n::tr;
use crate::level::{self, Level};
use crate::sysinfo::{self, SysInfo};
use crate::tray::{self, Tray};
use bl_core::config::{
    AppSettings, EQ_BANDS_HZ, EchoMode, NoiseModel, StereoMode, eq_preset_bands,
};
use eframe::egui;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const VB_CABLE_URL: &str = "https://vb-audio.com/Cable/";
const DEVELOPER: &str = "Bruno dos Santos Vaz";
const DEVELOPER_URL: &str = "https://github.com/BrunodosSantosVaz";
const REPO_URL: &str = "https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows";
const ORIGINAL_URL: &str = "https://github.com/biglinux/biglinux-noise-reduction-pipewire";

/// What the level thread depends on: the microphone, its range, the filter.
type LevelKey = (Option<String>, Option<(f32, f32)>, bool);

const GREEN: egui::Color32 = egui::Color32::from_rgb(46, 160, 67);
const YELLOW: egui::Color32 = egui::Color32::from_rgb(210, 153, 34);
const RED: egui::Color32 = egui::Color32::from_rgb(218, 54, 51);
const BLUE: egui::Color32 = egui::Color32::from_rgb(56, 132, 244);

/// An administrator step running in the background.
enum Job {
    Enable,
    Disable,
    Restart,
    /// The same on the default speakers (the echo reference's tap).
    EnableOut,
    DisableOut,
}

pub struct App {
    settings: AppSettings,
    devices: DeviceChoice,
    engine: Engine,
    inputs: Vec<String>,
    outputs: Vec<String>,
    monitor: bool,
    in_level: f32,
    out_level: f32,
    dirty: bool,
    /// The APO on the chosen microphone, polled about once a second.
    apo: (Option<Endpoint>, Health),
    apo_polled: Option<Instant>,
    /// The APO on the default speakers.
    spk: (Option<Endpoint>, Health),
    /// When the filter was (re)started on the microphone: Windows gets a grace
    /// time to show it works.
    apo_since: Instant,
    job: Option<(Job, mpsc::Receiver<Result<u32, String>>)>,
    job_error: Option<String>,
    about: bool,
    sys: Option<SysInfo>,
    level: Level,
    /// Whether the last calibration was already saved.
    cal_saved: bool,
    /// The range spinners (percent).
    limits: (u16, u16),
    level_sent: Option<LevelKey>,
    /// The range the spinners were last filled from.
    limits_of: Option<(f32, f32)>,
    icon: egui::TextureHandle,
    tray: Option<Tray>,
    /// Started with `--tray`: the window goes to the notification area at once
    /// (eframe shows it on the first frame whatever `with_visible` says).
    hide_first: bool,
}

impl App {
    pub fn new(engine: Engine, ctx: &egui::Context) -> Self {
        let icon = ctx.load_texture(
            "icon",
            egui::ColorImage::from_rgba_unmultiplied([tray::ICON_SIZE; 2], tray::ICON_RGBA),
            egui::TextureOptions::LINEAR,
        );
        let level = Level::start(engine.mic_meters.clone(), DeviceChoice::load().digital_db);
        let tray = Tray::new(ctx);
        if tray.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        let mut app = Self {
            settings: AppSettings::load(),
            devices: DeviceChoice::load(),
            engine,
            inputs: devices::inputs(),
            outputs: devices::outputs(),
            monitor: false,
            in_level: 0.0,
            out_level: 0.0,
            dirty: false,
            apo: (None, Health::Unavailable),
            apo_polled: None,
            spk: (None, Health::Unavailable),
            apo_since: Instant::now(),
            job: None,
            job_error: None,
            about: false,
            sys: None,
            level,
            cal_saved: true,
            limits: (80, 120),
            level_sent: None,
            limits_of: None,
            icon,
            tray,
            hide_first: cfg!(windows) && std::env::args().any(|a| a == "--tray"),
        };
        if !cfg!(windows) {
            app.devices.mode = Mode::Cable;
        }
        app.mirror();
        app.apply();
        app
    }

    fn apply(&mut self) {
        if let Err(e) = self.engine.apply(&self.settings, &self.devices) {
            log::warn!("apply: {e}");
        }
    }

    fn changed(&mut self) {
        self.dirty = true;
        if let Err(e) = self.settings.save() {
            log::warn!("save settings: {e}");
        }
        self.mirror();
        self.apply();
    }

    /// The APO cannot read the user's settings: copy the effective ones to
    /// `%ProgramData%\FiltrarRuidos`, where every running APO picks them up.
    fn mirror(&self) {
        if cfg!(windows)
            && let Err(e) = bl_live::shared::write_settings(&bl_live::chain::apo_settings(&self.settings))
        {
            log::warn!("mirror settings for the APO: {e}");
        }
        if cfg!(windows) {
            let speakers = devices::find_output(None).and_then(|d| cpal::traits::DeviceTrait::name(&d).ok()).unwrap_or_default();
            let echo = crate::engine::effective(&self.settings, &speakers).echo_cancel.enabled;
            let _ = bl_live::shared::write_extras(&bl_live::shared::Extras { digital_db: self.devices.digital_db, echo });
        }
    }

    // ── The rules of cli.rs ────────────────────────────────────────────

    /// "denoiser" + "model": the row offers Off / DFN3 / DPDFNet (and the
    /// low-latency DFN3 under Advanced). Both chains follow the model.
    fn set_model(&mut self, model: Option<NoiseModel>) {
        match model {
            None => self.settings.noise_reduction.enabled = false,
            Some(m) => {
                self.settings.noise_reduction.enabled = true;
                self.settings.mic_bypass = false;
                self.settings.noise_reduction.model = m;
                self.settings.output_filter.noise_reduction.model = m;
            }
        }
        self.changed();
    }

    /// "voice-gate": each model keeps its own choice.
    fn voice_gate(&self) -> bool {
        let nr = &self.settings.noise_reduction;
        if nr.model.is_dfn3() { nr.voice_gate } else { nr.dpdfnet_voice_gate }
    }
    fn set_voice_gate(&mut self, on: bool) {
        let nr = &mut self.settings.noise_reduction;
        if nr.model.is_dfn3() {
            nr.voice_gate = on;
        } else {
            nr.dpdfnet_voice_gate = on;
        }
        self.changed();
    }

    /// "echo": a mode other than off lifts the master bypass.
    fn set_echo(&mut self, mode: EchoMode) {
        self.settings.echo_cancel.mode = mode;
        if mode != EchoMode::Never {
            self.settings.mic_bypass = false;
        }
        self.changed();
    }

    /// "mic-eq-preset" + "mic-equalizer": Natural turns the equalizer off.
    fn set_preset(&mut self, id: &str) {
        if id == "custom" {
            "custom".clone_into(&mut self.settings.equalizer.preset);
        } else if let Some(b) = eq_preset_bands(id) {
            self.settings.equalizer.bands = b.to_vec();
            id.clone_into(&mut self.settings.equalizer.preset);
        }
        let on = id != "flat";
        self.settings.equalizer.enabled = on;
        if on {
            self.settings.mic_bypass = false;
        }
        self.changed();
    }

    /// "voice-changer": both fields, as the original toggle writes them.
    fn set_voice_changer(&mut self, on: bool) {
        let st = &mut self.settings.stereo;
        st.enabled = on;
        st.mode = if on { StereoMode::VoiceChanger } else { StereoMode::Mono };
        if on {
            self.settings.mic_bypass = false;
        }
        self.changed();
    }

    // ── Layout ─────────────────────────────────────────────────────────

    fn status(&mut self, ui: &mut egui::Ui) {
        if self.devices.mode == Mode::Apo {
            self.apo_card(ui);
        } else {
            self.cable_status(ui);
        }
        self.in_level = (self.in_level * 0.85).max(self.engine.mic_meters.input_peak());
        self.out_level = (self.out_level * 0.85).max(self.engine.mic_meters.output_peak());
        if self.devices.mode == Mode::Apo {
            meter(ui, &tr("Your microphone"), self.in_level);
        } else {
            meter(ui, &tr("Input"), self.in_level);
            meter(ui, &tr("Output"), self.out_level);
        }
        let peak = self.in_level;
        ui.label(if peak < 0.003 {
            tr("No sound")
        } else if peak < 0.05 {
            tr("Sound detected — speak normally")
        } else if peak < 0.7 {
            tr("Good level")
        } else if peak < 0.95 {
            tr("Near the limit — lower the microphone volume")
        } else {
            tr("Too loud — lower the microphone volume")
        });
        ui.horizontal(|ui| {
            if ui.toggle_value(&mut self.monitor, tr("Listen back")).changed() {
                let _ = self.engine.set_monitor(self.monitor);
            }
            ui.weak(tr("2 s later — use headphones"));
        });
    }

    fn cable_status(&mut self, ui: &mut egui::Ui) {
        let err = self.engine.mic_meters.error.lock().unwrap().clone();
        let text = match err.as_deref() {
            Some("no-virtual-cable") => {
                tr("No virtual cable found. Install VB-CABLE (free) and open this app again.")
            }
            Some("no-microphone") => tr("No microphone available"),
            Some(e) => format!("{} ({e})", tr("The microphone filter is not ready")),
            None if !self.settings.noise_reduction.enabled || self.settings.mic_bypass => {
                tr("Off — background noise is not reduced")
            }
            None => tr("On — reducing background noise"),
        };
        ui.heading(text);
        if err.as_deref() == Some("no-virtual-cable") {
            ui.hyperlink_to(format!("⬇ {}", tr("Download VB-CABLE")), VB_CABLE_URL);
        }
        // The APO left on this microphone would filter the voice twice.
        if matches!(self.apo.1, Health::Working(_) | Health::Starting | Health::NotLoaded | Health::EnhancementsOff) {
            card(ui, YELLOW, |ui| {
                ui.label(tr("The filter is still on directly in this microphone, so the voice would be filtered twice."));
                if ui.add_enabled(self.job.is_none(), egui::Button::new(tr("Turn off in the microphone"))).clicked() {
                    self.start_job(Job::Disable);
                }
            });
        }
    }

    // ── The APO ───────────────────────────────────────────────────────

    fn poll_apo(&mut self) {
        if let Some((job, rx)) = &self.job
            && let Ok(r) = rx.try_recv()
        {
            let enabling = matches!(job, Job::Enable | Job::Restart | Job::EnableOut);
            self.job = None;
            self.job_error = match r {
                Ok(0) => None,
                Ok(_) => Some(tr("Windows did not accept the change. Details are in %ProgramData%\\FiltrarRuidos\\last-error.txt.")),
                Err(e) if e == "cancelled" => Some(tr("Administrator permission was not given.")),
                Err(e) => Some(e),
            };
            if enabling {
                self.apo_since = Instant::now();
            }
            // The audio service restarted: every stream must be opened again.
            self.engine.reset();
            self.apply();
            self.apo_polled = None;
        }
        if self.apo_polled.is_none_or(|t| t.elapsed() > Duration::from_millis(1500)) {
            self.apo = apo::health(self.devices.mic.as_deref(), self.apo_since);
            self.spk = apo::speaker_health(self.apo_since);
            self.apo_polled = Some(Instant::now());
        }
    }

    #[cfg(windows)]
    fn start_job(&mut self, job: Job) {
        let id = self.apo.0.as_ref().map(|e| e.id.clone()).unwrap_or_default();
        let args = match job {
            Job::Enable => format!("--apo-enable \"{id}\""),
            Job::Disable => format!("--apo-disable \"{id}\""),
            Job::Restart => "--apo-restart-audio".into(),
            Job::EnableOut | Job::DisableOut => {
                let out = self.spk.0.as_ref().map(|e| e.id.clone()).unwrap_or_default();
                let flag = if matches!(job, Job::EnableOut) { "--apo-enable-out" } else { "--apo-disable-out" };
                format!("{flag} \"{out}\"")
            }
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(apo::run_elevated(&args));
        });
        self.job_error = None;
        self.job = Some((job, rx));
    }

    #[cfg(not(windows))]
    fn start_job(&mut self, _job: Job) {}

    fn apo_card(&mut self, ui: &mut egui::Ui) {
        let mic = self
            .apo
            .0
            .as_ref()
            .map(|e| e.name.clone())
            .or_else(|| self.devices.mic.clone())
            .unwrap_or_else(|| tr("System default"));
        if self.job.is_some() {
            card(ui, BLUE, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.strong(tr("Applying… confirm Windows' permission request."));
                });
                ui.weak(tr("The PC's sound stops for a few seconds while Windows restarts its audio service."));
            });
            return;
        }
        let busy = self.job.is_some();
        let health = self.apo.1.clone();
        match health {
            Health::Working(st) => card(ui, GREEN, |ui| {
                ui.heading(format!("✔ {}", tr("Working: the filter is on directly in the microphone")));
                ui.label(format!(
                    "{} «{mic}».",
                    tr("Discord, Meet, OBS and every other app already get the clean voice. In them, keep choosing your own microphone:")
                ));
                ui.weak(format!("{} Hz · {} {} · {}", st.rate, st.channels, tr("channels"), model_label(&st.model)));
                if let Some(e) = &st.error {
                    ui.colored_label(YELLOW, format!("{}: {e}", tr("The filter is passing the microphone through")));
                }
                if ui.add_enabled(!busy, egui::Button::new(tr("Turn off in the microphone"))).clicked() {
                    self.start_job(Job::Disable);
                }
            }),
            Health::Off => card(ui, BLUE, |ui| {
                ui.heading(tr("The filter is not on in this microphone yet"));
                ui.label(format!("{} «{mic}».", tr("Turn it on once and every app gets the clean voice from")));
                if ui.add_enabled(!busy, egui::Button::new(format!("🛡 {}", tr("Turn on in the microphone")))).clicked() {
                    self.start_job(Job::Enable);
                }
                ui.weak(tr("Windows asks for administrator permission. The PC's sound stops for a few seconds while the audio service restarts."));
            }),
            Health::Starting => card(ui, YELLOW, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.strong(tr("Checking that Windows loaded the filter…"));
                });
                ui.weak(tr("Speak into the microphone or wait a few seconds."));
            }),
            Health::EnhancementsOff => card(ui, RED, |ui| {
                ui.heading(format!("✖ {}", tr("Audio enhancements are disabled for this microphone")));
                ui.label(tr("Windows skips every effect, this filter included (Sound settings → microphone → Advanced → “Disable all enhancements”)."));
                if ui.add_enabled(!busy, egui::Button::new(tr("Turn on again"))).clicked() {
                    self.start_job(Job::Enable);
                }
                self.cable_fallback(ui);
            }),
            Health::NotLoaded | Health::NotInstalled => card(ui, RED, |ui| {
                ui.heading(format!("✖ {}", tr("Windows did not load the filter in this microphone")));
                ui.label(if health == Health::NotInstalled {
                    tr("The filter component is not installed. Reinstall the app.")
                } else {
                    tr("Some audio drivers do not accept effects from other programs, or the microphone is used in “raw” mode.")
                });
                ui.horizontal_wrapped(|ui| {
                    if health != Health::NotInstalled {
                        if ui.add_enabled(!busy, egui::Button::new(tr("Try again"))).clicked() {
                            self.start_job(Job::Restart);
                        }
                        if ui.add_enabled(!busy, egui::Button::new(tr("Turn off in the microphone"))).clicked() {
                            self.start_job(Job::Disable);
                        }
                    }
                });
                self.cable_fallback(ui);
            }),
            Health::Unavailable => card(ui, YELLOW, |ui| {
                ui.heading(tr("No microphone available"));
                self.cable_fallback(ui);
            }),
        }
        if let Some(e) = &self.job_error {
            ui.colored_label(RED, e);
        }
    }

    /// The way out when the APO does not work: the virtual cable.
    fn cable_fallback(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.strong(tr("Alternative: a virtual cable"));
        let has_cable = self.outputs.iter().any(|n| devices::is_virtual_cable(n));
        if has_cable {
            ui.label(tr("VB-CABLE is installed: the app can filter the voice and send it through the cable."));
            if ui.button(format!("🔌 {}", tr("Use the virtual cable (VB-CABLE)"))).clicked() {
                self.set_mode(Mode::Cable);
            }
        } else {
            ui.label(tr("Install VB-CABLE (free), restart the PC and choose “Virtual cable” here. In the other apps, the microphone is then “CABLE Output”."));
            ui.hyperlink_to(format!("⬇ {}", tr("Download VB-CABLE (free)")), VB_CABLE_URL);
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.devices.mode != mode {
            self.devices.mode = mode;
            self.devices.save();
            self.engine.reset();
            self.apply();
            self.apo_polled = None;
        }
    }

    // ── About ─────────────────────────────────────────────────────────

    fn report(&mut self) -> String {
        let sys = self.sys.get_or_insert_with(sysinfo::collect).clone();
        let mode = match self.devices.mode {
            Mode::Apo => tr("Directly in the microphone (APO)"),
            Mode::Cable => tr("Virtual cable (VB-CABLE)"),
        };
        let health = match &self.apo.1 {
            Health::Working(st) => format!("{} ({} Hz, {} {}, {})", tr("working"), st.rate, st.channels, tr("channels"), st.model),
            Health::Off => tr("off in this microphone"),
            Health::Starting => tr("checking"),
            Health::EnhancementsOff => tr("enhancements disabled"),
            Health::NotLoaded => tr("not loaded by Windows"),
            Health::NotInstalled => tr("not installed"),
            Health::Unavailable => "—".into(),
        };
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.display().to_string())).unwrap_or_default();
        let have = |p: &str| if std::path::Path::new(&exe_dir).join(p).exists() { tr("yes") } else { tr("no") };
        let mic = self.apo.0.as_ref().map(|e| e.name.clone()).or_else(|| self.devices.mic.clone()).unwrap_or_else(|| tr("System default"));
        let nr = &self.settings.noise_reduction;
        let filter = if nr.enabled && !self.settings.mic_bypass { format!("{:?}", nr.model) } else { tr("Off") };
        [
            format!("{} {}", tr("Filter noise for Windows"), env!("CARGO_PKG_VERSION")),
            format!("{}: {} ({})", tr("System"), sys.os, sys.arch),
            format!("{}: {} ({} {})", tr("Processor"), sys.cpu, sys.cores, tr("threads")),
            format!("{}: {:.1} GB", tr("Memory"), sys.ram_gb),
            format!("{}: {mode} — {health}", tr("Mode")),
            format!("{}: {mic}", tr("Microphone")),
            format!("{}: {filter}", tr("Noise reduction")),
            format!(
                "{}: APO {} · DPDFNet {} · {} {}",
                tr("Components"),
                have(apo::APO_DLL),
                have("models/dpdfnet2_48khz_hr-w8a16/weights.bin"),
                tr("echo"),
                have(&format!("models/{}", bl_aec::MODEL_FILE)),
            ),
            format!("{}: {exe_dir}", tr("Folder")),
        ]
        .join("\n")
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let report = self.report();
        let mut open = self.about;
        egui::Window::new(tr("About"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.heading(format!("🎙 {}", tr("Filter noise for Windows")));
                    ui.label(format!("{} {}", tr("Version"), env!("CARGO_PKG_VERSION")));
                    ui.weak(tr("Unofficial port of BigLinux's microphone noise reduction (DeepFilterNet3 and DPDFNet)."));
                });
                ui.separator();
                egui::Grid::new("about-links").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.strong(tr("Developer"));
                    ui.horizontal(|ui| {
                        ui.label(DEVELOPER);
                        ui.hyperlink_to("github.com/BrunodosSantosVaz", DEVELOPER_URL);
                    });
                    ui.end_row();
                    ui.strong(tr("Project"));
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to(tr("Repository"), REPO_URL);
                        ui.hyperlink_to("Wiki", format!("{REPO_URL}/wiki"));
                        ui.hyperlink_to(tr("Report a problem"), format!("{REPO_URL}/issues/new"));
                    });
                    ui.end_row();
                    ui.strong(tr("Original"));
                    ui.hyperlink_to(tr("BigLinux “Filter noise” (biglinux-noise-reduction-pipewire)"), ORIGINAL_URL);
                    ui.end_row();
                    ui.strong(tr("License"));
                    ui.label("GPL-3.0-or-later");
                    ui.end_row();
                });
                ui.separator();
                ui.strong(tr("System information"));
                ui.add(egui::Label::new(egui::RichText::new(&report).monospace().small()).wrap());
                ui.horizontal(|ui| {
                    if ui.button(format!("📋 {}", tr("Copy"))).clicked() {
                        ui.ctx().copy_text(report.clone());
                    }
                    ui.weak(tr("Paste it in bug reports."));
                });
            });
        self.about = open;
    }

    // ── The sidebar: the same groups of rows as the original ───────────

    fn noise_group(&mut self, ui: &mut egui::Ui) {
        let on = self.settings.noise_reduction.enabled && !self.settings.mic_bypass;
        let mut want = on;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.strong(format!("☁ {}", tr("Noise reduction")));
                ui.weak(if on { tr("On") } else { tr("Off") });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(switch(&mut want));
            });
        });
        if want != on {
            self.set_model(want.then_some(self.settings.noise_reduction.model));
        }
        ui.add_enabled_ui(on, |ui| {
            ui.add_space(4.0);
            ui.label(tr("AI method"));
            let current = self.settings.noise_reduction.model;
            let methods = [
                (NoiseModel::Dfn3, "DeepFilterNet3 (DFN3)", tr("Light filter"), tr("DFN3: good for most situations, with a clean voice of good quality. The lightest, it works well on older computers.")),
                (NoiseModel::Dpdfnet, "DPDFNet", tr("High quality"), tr("DPDFNet: the strongest cleanup, with a steady quiet background. Uses about four times the processing of DFN3.")),
                (NoiseModel::Dfn3Ll, "DFN3-LL", tr("Low latency"), tr("DFN3 with the lowest delay, for calls and games. It leaves a little more noise than DFN3.")),
            ];
            for (m, name, kind, about) in methods {
                let sel = on && current == m;
                let r = egui::Frame::group(ui.style())
                    .stroke(egui::Stroke::new(if sel { 2.0_f32 } else { 1.0 }, if sel { BLUE } else { ui.visuals().widgets.noninteractive.bg_stroke.color }))
                    .fill(if sel { BLUE.gamma_multiply(0.10) } else { egui::Color32::TRANSPARENT })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.strong(format!("{name} — {kind}"));
                        ui.weak(about);
                    })
                    .response
                    .interact(egui::Sense::click());
                if r.clicked() && !sel {
                    self.set_model(Some(m));
                }
            }
            ui.add_space(6.0);
            let mut pct = (self.settings.noise_reduction.strength * 100.0).round();
            ui.horizontal(|ui| {
                ui.label(tr("How much noise to remove"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.weak(format!("{pct:.0}%")));
            });
            ui.weak(tr("Lower values preserve more of the original sound."));
            ui.spacing_mut().slider_width = ui.available_width() - 8.0;
            if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).show_value(false)).changed() {
                self.settings.noise_reduction.strength = pct / 100.0;
                self.changed();
            }
            ui.add_space(6.0);
            self.voice_gate_ui(ui);
        });
    }

    /// "Noise that still gets through": the original's voice gate. Detection
    /// toward *sensitive* keeps quiet voices and lets more noise through;
    /// toward *strict* mutes more noise and may cut faint words.
    fn voice_gate_ui(&mut self, ui: &mut egui::Ui) {
        let mut gate = self.voice_gate();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.strong(tr("Noise that still gets through"));
                ui.weak(tr("Mutes leftover noise while you are not talking."));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(switch(&mut gate));
            });
        });
        if gate != self.voice_gate() {
            self.set_voice_gate(gate);
        }
        ui.add_enabled_ui(gate, |ui| {
            let names = [tr("Very sensitive"), tr("Sensitive"), tr("Normal"), tr("Strict"), tr("Very strict")];
            let mut level = self.settings.noise_reduction.voice_sensitivity.clamp(1, 5);
            ui.horizontal(|ui| {
                ui.label(tr("Voice detection"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.weak(&names[usize::from(level) - 1]));
            });
            ui.spacing_mut().slider_width = ui.available_width() - 8.0;
            if ui.add(egui::Slider::new(&mut level, 1..=5).show_value(false)).changed() {
                self.settings.noise_reduction.voice_sensitivity = level;
                self.changed();
            }
            ui.horizontal(|ui| {
                ui.small(format!("◀ {}", tr("keeps quiet voices, more noise gets through")));
            });
            ui.small(format!("{} ▶", tr("mutes more noise, may cut faint words")));
        });
    }

    fn echo_row(&mut self, ui: &mut egui::Ui) {
        let modes = [
            (EchoMode::Automatic, tr("Automatic")),
            (EchoMode::Always, tr("Always on")),
            (EchoMode::Never, tr("Off")),
        ];
        let now = modes.iter().find(|(m, _)| *m == self.settings.echo_cancel.mode).map(|(_, l)| l.clone()).unwrap_or_default();
        row(ui, "echo", "🔈", &tr("Echo cancellation"), &now, |ui| {
            ui.weak(tr("Prevents sound from your speakers returning through the microphone."));
            ui.horizontal_wrapped(|ui| {
                for (m, l) in modes {
                    if ui.selectable_label(self.settings.echo_cancel.mode == m, l).clicked() {
                        self.set_echo(m);
                    }
                }
            });
            if self.devices.mode == Mode::Apo && self.settings.echo_cancel.mode != EchoMode::Never {
                self.speaker_card(ui);
            }
        });
    }

    /// Echo cancellation directly in the microphone needs the sound the
    /// speakers play: a second APO on them copies it for the microphone's.
    fn speaker_card(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let busy = self.job.is_some();
        let name = self.spk.0.as_ref().map_or_else(|| tr("System default"), |e| e.name.clone());
        let echo = match &self.apo.1 {
            Health::Working(st) => Some((st.echo, st.echo_ref)),
            _ => None,
        };
        match self.spk.1.clone() {
            Health::Working(_) => card(ui, GREEN, |ui| {
                ui.strong(format!("✔ {} «{name}»", tr("The speakers pass their sound to the microphone filter")));
                ui.weak(match echo {
                    Some((true, true)) => tr("Echo cancellation is working."),
                    Some((true, false)) => tr("Waiting for sound from the speakers…"),
                    _ => tr("Turn on the filter in the microphone to cancel the echo."),
                });
                if ui.add_enabled(!busy, egui::Button::new(tr("Turn off in the speakers"))).clicked() {
                    self.start_job(Job::DisableOut);
                }
            }),
            Health::Off => card(ui, BLUE, |ui| {
                ui.strong(tr("Echo cancellation needs a filter in the speakers too"));
                ui.label(format!("{} «{name}».", tr("It only listens to what plays on")));
                if ui.add_enabled(!busy, egui::Button::new(format!("🛡 {}", tr("Turn on in the speakers")))).clicked() {
                    self.start_job(Job::EnableOut);
                }
                ui.weak(tr("Windows asks for administrator permission. The PC's sound stops for a few seconds while the audio service restarts. Headphones do not need this."));
            }),
            Health::Starting => card(ui, YELLOW, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.strong(tr("Checking that Windows loaded the filter…"));
                });
                ui.weak(tr("Play some sound or wait a few seconds."));
            }),
            Health::EnhancementsOff => card(ui, RED, |ui| {
                ui.strong(format!("✖ {}", tr("Audio enhancements are disabled for this microphone")));
                ui.weak(tr("Windows skips every effect, this filter included (Sound settings → microphone → Advanced → “Disable all enhancements”)."));
            }),
            Health::NotLoaded | Health::NotInstalled => card(ui, RED, |ui| {
                ui.strong(format!("✖ {}", tr("Windows did not load the filter in this microphone")));
                if ui.add_enabled(!busy, egui::Button::new(tr("Try again"))).clicked() {
                    self.start_job(Job::Restart);
                }
                if ui.add_enabled(!busy, egui::Button::new(tr("Turn off in the speakers"))).clicked() {
                    self.start_job(Job::DisableOut);
                }
            }),
            Health::Unavailable => {
                ui.weak(tr("No microphone available"));
            }
        }
    }

    fn mic_row(&mut self, ui: &mut egui::Ui) {
        let now = self.devices.mic.clone().unwrap_or_else(|| tr("System default"));
        row(ui, "mic", "🎤", &tr("Microphone in use"), &now, |ui| {
            let (ins, outs) = (self.inputs.clone(), self.outputs.clone());
            let mut c = device_combo(ui, &tr("Real microphone"), &mut self.devices.mic, &ins, true);
            if self.devices.mode == Mode::Cable {
                c |= device_combo(ui, &tr("Filtered microphone goes to"), &mut self.devices.virtual_out, &outs, true);
                ui.weak(tr("Pick the virtual cable's input (for example “CABLE Input”). Then, in Discord, Meet or OBS, choose “CABLE Output” as the microphone."));
                c |= device_combo(ui, &tr("Speakers (echo reference)"), &mut self.devices.speakers, &outs, true);
            }
            if c {
                self.devices.save();
                self.apo_since = Instant::now();
                self.apo_polled = None;
                self.apply();
            }
        });
    }

    fn voice_row(&mut self, ui: &mut egui::Ui) {
        let preset = if self.settings.equalizer.enabled { self.settings.equalizer.preset.clone() } else { "flat".into() };
        let presets = [("flat", tr("Natural")), ("podcast", tr("Podcast")), ("custom", tr("Custom"))];
        let now = presets.iter().find(|(id, _)| *id == preset).map(|(_, l)| l.clone()).unwrap_or_else(|| tr("Custom"));
        row(ui, "voice", "🎵", &tr("Voice sound"), &now, |ui| {
            ui.weak(tr("Choose a ready-made sound, or customise your voice."));
            ui.horizontal_wrapped(|ui| {
                for (id, l) in presets {
                    if ui.selectable_label(preset == id, l).clicked() {
                        self.set_preset(id);
                    }
                }
            });
            if self.settings.equalizer.enabled && self.settings.equalizer.preset == "custom" {
                ui.weak(tr("Up boosts a band, down reduces it. 0 dB leaves it unchanged."));
                ui.horizontal(|ui| {
                    let mut changed = false;
                    let n = self.settings.equalizer.bands.len().min(EQ_BANDS_HZ.len());
                    for i in 0..n {
                        ui.vertical(|ui| {
                            let v = &mut self.settings.equalizer.bands[i];
                            changed |= ui.add(egui::Slider::new(v, -40.0..=40.0).vertical().step_by(1.0).show_value(false)).changed();
                            let hz = EQ_BANDS_HZ[i];
                            ui.small(if hz >= 1000 { format!("{}k", hz / 1000) } else { hz.to_string() });
                        });
                    }
                    if changed {
                        "custom".clone_into(&mut self.settings.equalizer.preset);
                        self.changed();
                    }
                });
            }
        });
    }

    // ── The microphone volume, as in the original ──────────────────────

    /// The calibration is kept per microphone, by its endpoint.
    fn mic_key(&self) -> Option<String> {
        self.apo.0.as_ref().map(Endpoint::key)
    }

    fn window(&self) -> Option<(f32, f32)> {
        self.settings.mic_calibration.devices.get(&self.mic_key()?).and_then(|d| d.window())
    }

    /// Tells the level thread what it needs, and takes what it found.
    fn sync_level(&mut self) {
        let key: LevelKey = (self.apo.0.as_ref().map(|e| e.id.clone()), self.window(), self.settings.noise_reduction.enabled);
        if self.level_sent.as_ref() != Some(&key) {
            self.level.send(level::Cmd::Setup { endpoint: key.0.clone(), window: key.1, noise_reduction: key.2 });
            self.level_sent = Some(key);
        }
        // The part of the volume the hardware cannot do reaches the filter.
        let d = self.level.digital_db();
        if (d - self.devices.digital_db).abs() > 0.05 {
            self.devices.digital_db = d;
            self.engine.set_gain(d);
            // Saved once the calibration is over, not at every step of it.
            if self.level.state().calibrating.is_none() {
                self.devices.save();
            }
        }
        // A finished calibration becomes this microphone's everyday volume.
        if !self.cal_saved
            && let Some(r) = self.level.state().result
        {
            self.cal_saved = true;
            self.devices.save();
            if let (Ok(o), Some(key)) = (&r, self.mic_key())
                && o.heard_speech
            {
                // With limits drawn, the result is another place the person speaks
                // from: the limits stretch to hold it (the original's "position"
                // pass). Without limits it starts the microphone's everyday volume.
                let entry = self.settings.mic_calibration.devices.entry(key).or_default();
                if entry.window().is_some() {
                    entry.add_place(o.volume, None);
                    self.limits = entry.window().map_or(self.limits, |(l, h)| ((l * 100.0).round() as u16, (h * 100.0).round() as u16));
                } else {
                    entry.start_round(o.volume, None);
                }
                if let Err(e) = self.settings.save() {
                    log::warn!("save calibration: {e}");
                }
            }
        }
    }

    fn set_window_percent(&mut self, range: Option<(u16, u16)>) {
        let Some(key) = self.mic_key() else { return };
        let entry = self.settings.mic_calibration.devices.entry(key).or_default();
        match range {
            Some((lo, hi)) => {
                if let Err(e) = entry.set_window_percent(f32::from(lo), f32::from(hi)) {
                    log::warn!("level range: {e}");
                    return;
                }
            }
            None => entry.clear_window(),
        }
        if let Err(e) = self.settings.save() {
            log::warn!("save level range: {e}");
        }
    }

    /// "Adjust volume": speak for a few seconds and the volume is set for
    /// this voice and this microphone.
    fn adjust_volume_ui(&mut self, ui: &mut egui::Ui) {
        let st = self.level.state();
        if let Some(t) = st.calibrating {
            let total = level::CALIBRATION_SECS as f32;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.strong(tr("Listening to your voice"));
            });
            ui.add(egui::ProgressBar::new((t / total).min(1.0)).text(format!("{} / {} s", t.round(), total.round())));
            ui.weak(tr("Speak at the volume and distance you normally use."));
            if ui.button(tr("Cancel")).clicked() {
                self.level.send(level::Cmd::Cancel);
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(st.available, egui::Button::new(format!("🔊 {}", tr("Adjust volume")))).clicked() {
                self.cal_saved = false;
                self.level.send(level::Cmd::Calibrate);
            }
            match &st.result {
                Some(Ok(o)) if o.heard_speech => {
                    ui.weak(format!("✔ {} — {:.0}%", tr("Your microphone is adjusted"), o.volume * 100.0));
                }
                Some(Ok(_)) => {
                    ui.weak(tr("I did not hear you. Speak normally and try again."));
                }
                Some(Err(e)) if e == "cancelled" => {}
                Some(Err(e)) => {
                    ui.colored_label(YELLOW, format!("{}: {e}", tr("I could not adjust the microphone")));
                }
                None => {}
            }
        });
    }

    /// "Microphone volume": the knob, "Follow my voice" and its range, and
    /// "Adjust volume", as the original's card.
    fn volume_row(&mut self, ui: &mut egui::Ui) {
        let st = self.level.state();
        let window = self.window();
        let calibrated = self
            .mic_key()
            .and_then(|k| self.settings.mic_calibration.devices.get(&k).map(|d| d.volume))
            .unwrap_or(0.0)
            > 0.0;
        let now = match (window, st.volume) {
            (Some(_), _) => tr("Automatic"),
            (None, Some(v)) => format!("{:.0}%", v * 100.0),
            _ => String::new(),
        };
        row(ui, "volume", "🔊", &tr("Microphone volume"), &now, |ui| {
            if !st.available {
                ui.weak(tr("No microphone available"));
                return;
            }
            ui.weak(match window {
                Some((lo, hi)) => tr("Follows your voice between %(low)d%% and %(high)d%%")
                    .replace("%(low)d", &format!("{:.0}", lo * 100.0))
                    .replace("%(high)d", &format!("{:.0}", hi * 100.0))
                    .replace("%%", "%"),
                None if calibrated => tr("Adjusted for your voice"),
                None => tr("Not adjusted yet — measure once for this microphone"),
            });
            let mut follow = window.is_some();
            if !follow {
                let mut pct = (st.volume.unwrap_or(1.0) * 100.0).round();
                ui.horizontal(|ui| {
                    ui.label(tr("Microphone volume"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.weak(format!("{pct:.0}%")));
                });
                ui.spacing_mut().slider_width = ui.available_width() - 8.0;
                if ui.add(egui::Slider::new(&mut pct, 0.0..=300.0).show_value(false)).changed() {
                    self.level.send(level::Cmd::SetVolume(pct / 100.0));
                }
            }
            ui.horizontal(|ui| {
                ui.label(tr("Follow my voice"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(switch(&mut follow));
                });
            });
            if follow != window.is_some() {
                if follow {
                    let here = (st.volume.unwrap_or(1.0) * 100.0).round() as i32;
                    self.limits = ((here - 20).clamp(0, 299) as u16, (here + 20).clamp(1, 300) as u16);
                    self.set_window_percent(Some(self.limits));
                } else {
                    self.set_window_percent(None);
                }
            }
            if let Some((lo, hi)) = window {
                // The spinners show the saved range, and follow it when a
                // calibration stretches it.
                if self.limits_of != window {
                    self.limits_of = window;
                    self.limits = ((lo * 100.0).round() as u16, (hi * 100.0).round() as u16);
                }
                ui.horizontal(|ui| {
                    ui.label(tr("Minimum volume (%)"));
                    ui.add(egui::DragValue::new(&mut self.limits.0).range(0..=299));
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Maximum volume (%)"));
                    ui.add(egui::DragValue::new(&mut self.limits.1).range(1..=300));
                });
                let ok = self.limits.0 < self.limits.1;
                if ui.add_enabled(ok, egui::Button::new(tr("Apply volume limits"))).clicked() {
                    self.set_window_percent(Some(self.limits));
                }
            }
            ui.add_space(4.0);
            self.adjust_volume_ui(ui);
        });
    }

    fn more_rows(&mut self, ui: &mut egui::Ui) {
        row(ui, "advanced", "🛠", &tr("Advanced adjustments"), "", |ui| self.advanced(ui));
        row(ui, "system", "🖥", &tr("System audio"), "", |ui| self.system_audio(ui));
        if cfg!(windows) {
            let now = if self.devices.mode == Mode::Apo { tr("Directly in the microphone (APO)") } else { tr("Virtual cable (VB-CABLE)") };
            row(ui, "mode", "🔌", &tr("How the clean voice reaches the apps"), &now, |ui| {
                let mut mode = self.devices.mode;
                ui.selectable_value(&mut mode, Mode::Apo, tr("Directly in the microphone (recommended)"));
                ui.selectable_value(&mut mode, Mode::Cable, tr("Virtual cable (VB-CABLE)"));
                self.set_mode(mode);
            });
        }
    }

    fn advanced(&mut self, ui: &mut egui::Ui) {
        let mut c = false;
        let s = &mut self.settings;
        c |= ui.checkbox(&mut s.hpf.enabled, tr("Remove low rumble")).changed();
        ui.add_enabled_ui(s.hpf.enabled, |ui| {
            c |= ui.add(egui::Slider::new(&mut s.hpf.frequency, 20.0..=300.0).suffix(" Hz")).changed();
        });
        c |= ui.checkbox(&mut s.gate.enabled, tr("Noise gate")).changed();
        ui.add_enabled_ui(s.gate.enabled, |ui| {
            let max = f32::from(bl_core::config::GATE_INTENSITY_MAX);
            let mut p = (f32::from(s.gate.intensity) / max * 100.0).round();
            if ui.add(egui::Slider::new(&mut p, 0.0..=100.0).suffix("%")).changed() {
                s.gate.intensity = (p / 100.0 * max).round() as u8;
                c = true;
            }
        });
        c |= ui.checkbox(&mut s.compressor.enabled, tr("Compressor")).changed();
        ui.add_enabled_ui(s.compressor.enabled, |ui| {
            let mut p = (s.compressor.intensity * 100.0).round();
            if ui.add(egui::Slider::new(&mut p, 0.0..=100.0).suffix("%")).changed() {
                s.compressor.intensity = p / 100.0;
                c = true;
            }
        });
        ui.separator();
        // The pause expander only runs while the voice gate is off.
        ui.label(tr("Quiet pauses"));
        ui.weak(tr("How hard the pauses between words are muted. Higher mutes more. Not used while “Noise that still gets through” is on."));
        let max = f32::from(bl_core::config::SILENCE_DEPTH_MAX);
        let mut part = (f32::from(s.noise_reduction.silence_depth) / max * 100.0).round();
        if ui.add(egui::Slider::new(&mut part, 0.0..=100.0).suffix("%")).changed() {
            s.noise_reduction.silence_depth = (part / 100.0 * max).round() as u8;
            c = true;
        }
        ui.label(tr("Voice gate depth"));
        let mut depth = s.noise_reduction.voice_gate_depth_db;
        if ui.add(egui::Slider::new(&mut depth, 1..=bl_core::config::VOICE_GATE_DEPTH_MAX).suffix(" dB")).changed() {
            s.noise_reduction.voice_gate_depth_db = depth;
            c = true;
        }
        ui.label(tr("Post filter"));
        c |= ui.add(egui::Slider::new(&mut s.noise_reduction.post_filter_beta, 0.0..=1.0).step_by(0.01)).changed();
        ui.label(tr("Startup mute (ms)"));
        c |= ui.add(egui::Slider::new(&mut s.noise_reduction.startup_mute_ms, 0..=1000)).changed();
        if c {
            self.changed();
        }
        ui.separator();
        let mut vc = self.settings.stereo.enabled && self.settings.stereo.mode == StereoMode::VoiceChanger;
        if ui.checkbox(&mut vc, tr("Change voice")).changed() {
            self.set_voice_changer(vc);
        }
        ui.add_enabled_ui(vc, |ui| {
            ui.horizontal(|ui| {
                ui.small(tr("Deeper"));
                let mut w = self.settings.stereo.width;
                if ui.add(egui::Slider::new(&mut w, 0.0..=1.0).show_value(false)).changed() {
                    self.settings.stereo.width = w;
                    self.changed();
                }
                ui.small(tr("Higher"));
            });
        });
    }

    fn system_audio(&mut self, ui: &mut egui::Ui) {
        ui.weak(tr("Set a second virtual cable as Windows' playback device; the filtered sound plays on your speakers."));
        let mut c = false;
        let mut voices = self.settings.output_filter.noise_reduction.enabled && self.settings.output_filter.enabled;
        if ui.checkbox(&mut voices, tr("Filter voices in what you hear")).changed() {
            // "output-voices": turns the master on with it, never off.
            self.settings.output_filter.noise_reduction.enabled = voices;
            self.settings.output_filter.enabled |= voices;
            c = true;
        }
        if ui.checkbox(&mut self.settings.output_filter.enabled, tr("On")).changed() {
            c = true;
        }
        let outs = self.outputs.clone();
        c |= device_combo(ui, &tr("Capture from"), &mut self.devices.system_capture, &outs, false);
        c |= device_combo(ui, &tr("Play on"), &mut self.devices.system_play, &outs, false);
        if c {
            self.devices.save();
            self.changed();
        }
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.image((self.icon.id(), egui::vec2(28.0, 28.0)));
            ui.heading(tr("Filter noise"));
        });
        ui.add_space(8.0);
        group(ui, |ui| self.noise_group(ui));
        group(ui, |ui| {
            ui.strong(format!("🎤 {}", tr("Microphone")));
            ui.add_space(4.0);
            self.status(ui);
        });
        group(ui, |ui| {
            self.echo_row(ui);
            ui.separator();
            self.mic_row(ui);
        });
        group(ui, |ui| {
            self.voice_row(ui);
            ui.separator();
            self.volume_row(ui);
        });
        group(ui, |ui| self.more_rows(ui));
        if ui.button(format!("ℹ {}", tr("About"))).clicked() {
            self.about = true;
        }
        ui.add_space(8.0);
    }
}

/// A rounded group of rows, like the original's boxed lists.
fn group(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).rounding(10.0).inner_margin(egui::Margin::same(10.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
    ui.add_space(8.0);
}

/// A row that shows its current value and opens its card in place; the
/// whole row is the button, as in the original.
fn row(ui: &mut egui::Ui, id: &str, icon: &str, title: &str, value: &str, body: impl FnOnce(&mut egui::Ui)) {
    let id = ui.make_persistent_id(id);
    let mut open = ui.data_mut(|d| d.get_persisted::<bool>(id)).unwrap_or(false);
    let width = ui.available_width();
    let head = ui.allocate_ui_with_layout(egui::vec2(width, 0.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        // Drawn, not typed: the font has no down-pointing triangle.
        let (arrow, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
        let c = arrow.center();
        let pts = if open {
            vec![c + egui::vec2(-4.5, -2.5), c + egui::vec2(4.5, -2.5), c + egui::vec2(0.0, 3.5)]
        } else {
            vec![c + egui::vec2(-2.5, -4.5), c + egui::vec2(-2.5, 4.5), c + egui::vec2(3.5, 0.0)]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, ui.visuals().weak_text_color(), egui::Stroke::NONE));
        ui.vertical(|ui| {
            ui.strong(format!("{icon} {title}"));
            if !value.is_empty() {
                ui.weak(value);
            }
        });
    });
    let rect = egui::Rect::from_min_max(head.response.rect.min, egui::pos2(head.response.rect.min.x + width, head.response.rect.max.y));
    let click = ui.interact(rect, id.with("row"), egui::Sense::click());
    if click.hovered() {
        ui.output_mut(|o| o.cursor_icon = egui::CursorIcon::PointingHand);
    }
    if click.clicked() {
        open = !open;
    }
    ui.data_mut(|d| d.insert_persisted(id, open));
    if open {
        ui.indent(id, |ui| {
            ui.add_space(4.0);
            body(ui);
            ui.add_space(4.0);
        });
    }
}

/// An on/off switch.
fn switch(on: &mut bool) -> impl egui::Widget + '_ {
    move |ui: &mut egui::Ui| {
        let size = egui::vec2(40.0, 22.0);
        let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let bg = if *on { BLUE } else { ui.visuals().widgets.inactive.bg_fill };
        ui.painter().rect_filled(rect, 11.0, bg);
        let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
        ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.5, egui::Color32::WHITE);
        resp
    }
}


/// A framed, coloured status box.
fn card(ui: &mut egui::Ui, color: egui::Color32, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .stroke(egui::Stroke::new(1.5_f32, color))
        .fill(color.gamma_multiply(0.08))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn model_label(model: &str) -> String {
    match model {
        "Dfn3" => "DeepFilterNet3".into(),
        "Dfn3Ll" => format!("DeepFilterNet3 ({})", tr("Low latency")),
        "Dpdfnet" => "DPDFNet".into(),
        _ => tr("Noise reduction off"),
    }
}

fn meter(ui: &mut egui::Ui, label: &str, peak: f32) {
    ui.horizontal(|ui| {
        ui.label(format!("{label}:"));
        let db = 20.0 * peak.max(1e-5).log10();
        let fill = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
        ui.add(egui::ProgressBar::new(fill).desired_width(220.0).text(format!("{db:.0} dB")));
    });
}

fn device_combo(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<String>,
    options: &[String],
    allow_default: bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let shown = value.clone().unwrap_or_else(|| tr("System default"));
        egui::ComboBox::from_id_salt(label)
            .selected_text(shown)
            .width(280.0)
            .show_ui(ui, |ui| {
                if allow_default && ui.selectable_label(value.is_none(), tr("System default")).clicked() {
                    *value = None;
                    changed = true;
                }
                for o in options {
                    if ui.selectable_label(value.as_deref() == Some(o), o).clicked() {
                        *value = Some(o.clone());
                        changed = true;
                    }
                }
            });
    });
    changed
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if cfg!(windows) {
            self.poll_apo();
        }
        self.sync_level();
        if std::mem::take(&mut self.hide_first) && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        // The window's close button leaves the app in the notification area.
        if self.tray.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        self.about_window(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // One column, centred, as wide as a phone-sized settings page.
                let side = ((ui.available_width() - 640.0) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_max_width(640.0_f32.min(ui.available_width()));
                        self.page(ui);
                    });
                });
            });
        });
        let _ = self.dirty;
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}
