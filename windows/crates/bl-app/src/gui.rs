//! The window: the original app's settings, in its own words (its gettext
//! catalogues), with each control writing `AppSettings` by the same rules as
//! the original `biglinux-microphone-cli set <key>` (src/bin/cli.rs).

use crate::devices::{self, DeviceChoice};
use crate::engine::Engine;
use crate::i18n::tr;
use bl_core::config::{
    AppSettings, EQ_BANDS_HZ, EchoMode, NoiseModel, StereoMode, eq_preset_bands,
};
use eframe::egui;

const VB_CABLE_URL: &str = "https://vb-audio.com/Cable/";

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
        };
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
        self.apply();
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
            ui.hyperlink_to(tr("Download VB-CABLE"), VB_CABLE_URL);
        }
        self.in_level = (self.in_level * 0.85).max(self.engine.mic_meters.input_peak());
        self.out_level = (self.out_level * 0.85).max(self.engine.mic_meters.output_peak());
        meter(ui, &tr("Input"), self.in_level);
        meter(ui, &tr("Output"), self.out_level);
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
            c |= device_combo(ui, &tr("Filtered microphone goes to"), &mut self.devices.virtual_out, &outs, true);
            ui.weak(tr(
                "Pick the virtual cable's input (for example “CABLE Input”). Then, in Discord, Meet or OBS, choose “CABLE Output” as the microphone.",
            ));
            c |= device_combo(ui, &tr("Speakers (echo reference)"), &mut self.devices.speakers, &outs, true);
            if c {
                self.devices.save();
                self.apply();
            }
        });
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
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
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
