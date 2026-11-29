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
use crate::sysinfo::{self, SysInfo};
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

const GREEN: egui::Color32 = egui::Color32::from_rgb(46, 160, 67);
const YELLOW: egui::Color32 = egui::Color32::from_rgb(210, 153, 34);
const RED: egui::Color32 = egui::Color32::from_rgb(218, 54, 51);
const BLUE: egui::Color32 = egui::Color32::from_rgb(56, 132, 244);

/// An administrator step running in the background.
enum Job {
    Enable,
    Disable,
    Restart,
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
    /// When the filter was (re)started on the microphone: Windows gets a grace
    /// time to show it works.
    apo_since: Instant,
    job: Option<(Job, mpsc::Receiver<Result<u32, String>>)>,
    job_error: Option<String>,
    about: bool,
    sys: Option<SysInfo>,
}

impl App {
    pub fn new(engine: Engine) -> Self {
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
            apo_since: Instant::now(),
            job: None,
            job_error: None,
            about: false,
            sys: None,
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
            let enabling = matches!(job, Job::Enable | Job::Restart);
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

    fn mode_section(&mut self, ui: &mut egui::Ui) {
        if !cfg!(windows) {
            return;
        }
        section(ui, &tr("How the clean voice reaches the apps"), "");
        let mut mode = self.devices.mode;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut mode, Mode::Apo, tr("Directly in the microphone (recommended)"));
            ui.selectable_value(&mut mode, Mode::Cable, tr("Virtual cable (VB-CABLE)"));
        });
        self.set_mode(mode);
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

    fn cleaning(&mut self, ui: &mut egui::Ui) {
        section(ui, &tr("Noise reduction"), &tr("Applications hear your voice with less background noise."));
        let nr = &self.settings.noise_reduction;
        let current = if !nr.enabled {
            0
        } else if nr.model == NoiseModel::Dpdfnet {
            2
        } else {
            1
        };
        let labels = [tr("Off"), tr("Light filter"), tr("High quality")];
        ui.horizontal_wrapped(|ui| {
            for (i, l) in labels.iter().enumerate() {
                if ui.selectable_label(current == i, l).clicked() && current != i {
                    let m = match i {
                        0 => None,
                        1 => Some(NoiseModel::Dfn3),
                        _ => Some(NoiseModel::Dpdfnet),
                    };
                    self.set_model(m);
                }
            }
        });

        section(ui, &tr("Intensity"), &tr("Lower values preserve more of the original sound."));
        let mut pct = (self.settings.noise_reduction.strength * 100.0).round();
        if ui
            .add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix("%").text(tr("How much noise to remove")))
            .changed()
        {
            self.settings.noise_reduction.strength = pct / 100.0;
            self.changed();
        }

        section(ui, &tr("Voice detection"), &tr("Mutes leftover noise while you are not talking."));
        let mut gate = self.voice_gate();
        if ui.checkbox(&mut gate, tr("On")).changed() {
            self.set_voice_gate(gate);
        }
        let names = [
            tr("Very sensitive"),
            tr("Sensitive"),
            tr("Normal"),
            tr("Strict"),
            tr("Very strict"),
        ];
        ui.add_enabled_ui(gate, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, n) in names.iter().enumerate() {
                    let level = i as u8 + 1;
                    if ui
                        .selectable_label(self.settings.noise_reduction.voice_sensitivity == level, n)
                        .clicked()
                    {
                        self.settings.noise_reduction.voice_sensitivity = level;
                        self.changed();
                    }
                }
            });
        });

        section(ui, &tr("Noise that still gets through"), "");
        let max = f32::from(bl_core::config::SILENCE_DEPTH_MAX);
        let mut part = (f32::from(self.settings.noise_reduction.silence_depth) / max * 100.0).round();
        if ui.add(egui::Slider::new(&mut part, 0.0..=100.0).suffix("%")).changed() {
            self.settings.noise_reduction.silence_depth = (part / 100.0 * max).round() as u8;
            self.changed();
        }
    }

    fn echo(&mut self, ui: &mut egui::Ui) {
        section(
            ui,
            &tr("Echo cancellation"),
            &tr("Prevents sound from your speakers returning through the microphone."),
        );
        let modes = [
            (EchoMode::Automatic, tr("Automatic")),
            (EchoMode::Always, tr("Always on")),
            (EchoMode::Never, tr("Off")),
        ];
        if self.devices.mode == Mode::Apo {
            ui.colored_label(
                YELLOW,
                tr("Directly in the microphone, echo cancellation is not available yet: the filter does not hear the speakers. Use headphones, or the virtual cable mode."),
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (m, l) in modes {
                if ui.selectable_label(self.settings.echo_cancel.mode == m, l).clicked() {
                    self.set_echo(m);
                }
            }
        });
    }

    fn voice(&mut self, ui: &mut egui::Ui) {
        section(ui, &tr("Voice sound"), &tr("Choose a ready-made sound, or customise your voice."));
        let preset = if !self.settings.equalizer.enabled {
            "flat".to_string()
        } else {
            self.settings.equalizer.preset.clone()
        };
        let presets = [("flat", tr("Natural")), ("podcast", tr("Podcast")), ("custom", tr("Custom"))];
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
                        changed |= ui
                            .add(egui::Slider::new(v, -40.0..=40.0).vertical().step_by(1.0).suffix(" dB"))
                            .changed();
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
    }

    fn advanced(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(tr("Advanced")).show(ui, |ui| {
            let mut c = false;
            let nr_model = self.settings.noise_reduction.model;
            ui.horizontal(|ui| {
                ui.label(tr("Model"));
                for (m, l) in [
                    (NoiseModel::Dfn3, "DFN3".to_string()),
                    (NoiseModel::Dfn3Ll, format!("DFN3-LL ({})", tr("Low latency"))),
                    (NoiseModel::Dpdfnet, "DPDFNet".to_string()),
                ] {
                    if ui.selectable_label(nr_model == m, l).clicked() && nr_model != m {
                        self.set_model(Some(m));
                    }
                }
            });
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
            ui.label(tr("Voice gate depth"));
            let mut depth = s.noise_reduction.voice_gate_depth_db;
            if ui
                .add(egui::Slider::new(&mut depth, 1..=bl_core::config::VOICE_GATE_DEPTH_MAX).suffix(" dB"))
                .changed()
            {
                s.noise_reduction.voice_gate_depth_db = depth;
                c = true;
            }
            ui.label(tr("Post filter"));
            c |= ui
                .add(egui::Slider::new(&mut s.noise_reduction.post_filter_beta, 0.0..=1.0).step_by(0.01))
                .changed();
            ui.label(tr("Startup mute (ms)"));
            c |= ui
                .add(egui::Slider::new(&mut s.noise_reduction.startup_mute_ms, 0..=1000))
                .changed();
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
        });
    }

    fn system_audio(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(tr("System audio")).show(ui, |ui| {
            ui.weak(tr(
                "Set a second virtual cable as Windows' playback device; the filtered sound plays on your speakers.",
            ));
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
        });
    }

    fn device_section(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(tr("Devices")).default_open(true).show(ui, |ui| {
            let (ins, outs) = (self.inputs.clone(), self.outputs.clone());
            let mut c = device_combo(ui, &tr("Real microphone"), &mut self.devices.mic, &ins, true);
            if self.devices.mode == Mode::Cable {
                c |= device_combo(ui, &tr("Filtered microphone goes to"), &mut self.devices.virtual_out, &outs, true);
                ui.weak(tr(
                    "Pick the virtual cable's input (for example “CABLE Input”). Then, in Discord, Meet or OBS, choose “CABLE Output” as the microphone.",
                ));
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

fn section(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.add_space(10.0);
    ui.strong(title);
    if !subtitle.is_empty() {
        ui.weak(subtitle);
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
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong(tr("Filter noise"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(format!("ℹ {}", tr("About"))).clicked() {
                        self.about = true;
                    }
                });
            });
        });
        self.about_window(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                self.mode_section(ui);
                ui.add_space(6.0);
                self.status(ui);
                ui.separator();
                self.cleaning(ui);
                self.echo(ui);
                self.voice(ui);
                ui.add_space(10.0);
                self.device_section(ui);
                self.advanced(ui);
                self.system_audio(ui);
            });
        });
        let _ = self.dirty;
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}
