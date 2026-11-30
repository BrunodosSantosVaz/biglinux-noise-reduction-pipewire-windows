//! The audio engine: what PipeWire and WirePlumber do for the original app.
//!
//! A *path* captures a device, resamples to the graphs' 48 kHz, optionally
//! cancels the speakers' echo (GTCRN-AEC, as `module-echo-cancel` does),
//! runs the filter graph the original code built and plays the result on a
//! device — the virtual cable for the microphone, the real speakers for the
//! system-audio filter. With the APO the microphone is already filtered by
//! Windows itself: the path then only feeds the meters and "Listen back". Settings changes become live control updates when the
//! graph's topology is unchanged, and a new graph otherwise, as the original
//! decides between a live update and a reload.

use crate::devices::{self, DeviceChoice, Mode};
use bl_live::agc::Gain;
use bl_live::chain::{RATE, mic_spec};
use bl_live::dsp;
use bl_aec::EchoCanceller;
use bl_chain::{Graph, GraphSpec, SearchPath};
use bl_core::config::{AppSettings, EchoMode};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

/// One DFN3 hop: the graph runs in 10 ms blocks.
const BLOCK: usize = 480;
/// How long "Listen back" waits before playing your voice (the original's 2 s).
const MONITOR_DELAY: usize = 2 * RATE as usize;

#[derive(Default)]
pub struct Meters {
    input: AtomicU32,
    output: AtomicU32,
    level: AtomicU32,
    pub running: AtomicBool,
    pub error: Mutex<Option<String>>,
}

impl Meters {
    pub fn input_peak(&self) -> f32 {
        f32::from_bits(self.input.swap(0, Ordering::Relaxed))
    }
    /// Peak of what the level controller meters, since the last call: the
    /// microphone as the other apps hear it (after the filter and the digital
    /// volume), or the microphone itself with the APO, which Windows filters.
    pub fn level_peak(&self) -> f32 {
        f32::from_bits(self.level.swap(0, Ordering::Relaxed))
    }
    #[cfg(test)]
    pub(crate) fn feed_level(&self, v: f32) {
        Self::bump(&self.level, v);
    }
    pub fn output_peak(&self) -> f32 {
        f32::from_bits(self.output.swap(0, Ordering::Relaxed))
    }
    fn bump(slot: &AtomicU32, v: f32) {
        let _ = slot.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
            (v > f32::from_bits(old)).then_some(v.to_bits())
        });
    }
}

enum Cmd {
    Controls(GraphSpec),
    Graph(Box<Graph>),
    Aec(Option<Box<EchoCanceller>>),
    Gain(f32),
    Monitor(Option<rtrb::Producer<f32>>, usize),
}

/// The ring a capture stream feeds, with its format. The stream itself stays
/// on the thread that built it (cpal streams are not `Send` everywhere).
struct Capture {
    rate: u32,
    channels: usize,
    ring: rtrb::Consumer<f32>,
}

fn capture(device: &cpal::Device, loopback: bool) -> Result<(cpal::Stream, Capture), String> {
    // WASAPI captures a render device in loopback when an input stream is
    // built on it; its format is the render format.
    let cfg = if loopback {
        device.default_output_config()
    } else {
        device.default_input_config()
    }
    .map_err(|e| e.to_string())?;
    let rate = cfg.sample_rate().0;
    let channels = cfg.channels() as usize;
    let (prod, ring) = rtrb::RingBuffer::<f32>::new(rate as usize * channels);
    let sc: cpal::StreamConfig = cfg.config();
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => input_stream::<f32>(device, &sc, prod),
        SampleFormat::I16 => input_stream::<i16>(device, &sc, prod),
        SampleFormat::I32 => input_stream::<i32>(device, &sc, prod),
        SampleFormat::U16 => input_stream::<u16>(device, &sc, prod),
        f => return Err(format!("unsupported sample format {f}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, Capture { rate, channels, ring }))
}

fn input_stream<T>(
    device: &cpal::Device,
    cfg: &cpal::StreamConfig,
    mut prod: rtrb::Producer<f32>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            cfg,
            move |data: &[T], _| {
                for &s in data {
                    // A full ring drops: the worker is behind, newer audio wins later.
                    let _ = prod.push(<f32 as FromSample<T>>::from_sample_(s));
                }
            },
            |e| log::warn!("capture: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

/// The ring a playback stream drains, with its format.
struct Playback {
    rate: u32,
    channels: usize,
    ring: rtrb::Producer<f32>,
}

fn playback(device: &cpal::Device) -> Result<(cpal::Stream, Playback), String> {
    let cfg = device.default_output_config().map_err(|e| e.to_string())?;
    let rate = cfg.sample_rate().0;
    let channels = cfg.channels() as usize;
    let (ring, cons) = rtrb::RingBuffer::<f32>::new(rate as usize * channels);
    let sc: cpal::StreamConfig = cfg.config();
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => output_stream::<f32>(device, &sc, cons),
        SampleFormat::I16 => output_stream::<i16>(device, &sc, cons),
        SampleFormat::I32 => output_stream::<i32>(device, &sc, cons),
        SampleFormat::U16 => output_stream::<u16>(device, &sc, cons),
        f => return Err(format!("unsupported sample format {f}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, Playback { rate, channels, ring }))
}

fn output_stream<T>(
    device: &cpal::Device,
    cfg: &cpal::StreamConfig,
    mut cons: rtrb::Consumer<f32>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    device
        .build_output_stream(
            cfg,
            move |data: &mut [T], _| {
                for s in data.iter_mut() {
                    *s = T::from_sample_(cons.pop().unwrap_or(0.0));
                }
            },
            |e| log::warn!("playback: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

/// One running path.
struct Path {
    tx: mpsc::Sender<Cmd>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    // Streams live as long as the path (dropping one stops it).
    _streams: Vec<cpal::Stream>,
    monitor: Option<cpal::Stream>,
    spec: GraphSpec,
    aec: bool,
    devices: (Option<String>, Option<String>, Option<String>),
}

impl Drop for Path {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

struct Worker {
    graph: Graph,
    aec: Option<Box<EchoCanceller>>,
    input: Capture,
    reference: Option<Capture>,
    /// `None` with the APO: nothing to play, the meters only.
    out: Option<Playback>,
    monitor: Option<(rtrb::Producer<f32>, usize)>,
    meters: Arc<Meters>,
    /// The digital part of the microphone volume: only on the microphone path.
    gain: Option<Gain>,
}

impl Worker {
    fn run(mut self, rx: mpsc::Receiver<Cmd>, stop: Arc<AtomicBool>) {
        let k = self.graph.n_inputs().max(1);
        let mut rs_in = dsp::Stream::new(self.input.rate, RATE, k);
        let mut rs_ref = self.reference.as_ref().map(|r| dsp::Stream::new(r.rate, RATE, 1));
        let mut rs_out = self.out.as_ref().map(|o| dsp::Stream::new(RATE, o.rate, 2));
        let mut fifo: Vec<Vec<f32>> = vec![Vec::new(); k];
        let mut fifo_ref: Vec<f32> = Vec::new();
        let mut raw = Vec::new();
        let mut planar: Vec<Vec<f32>> = vec![Vec::new(); k];
        let mut mono = Vec::new();
        let mut cleaned = vec![0.0f32; BLOCK];
        let mut outs = [vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]];
        let mut converted = [Vec::new(), Vec::new()];
        self.meters.running.store(true, Ordering::Relaxed);
        while !stop.load(Ordering::Relaxed) {
            for cmd in rx.try_iter() {
                match cmd {
                    Cmd::Controls(spec) => self.graph.apply_controls(&spec),
                    Cmd::Graph(g) => self.graph = *g,
                    Cmd::Aec(a) => self.aec = a,
                    Cmd::Gain(db) => {
                        if let Some(g) = self.gain.as_mut() {
                            g.set(db);
                        }
                    }
                    Cmd::Monitor(p, d) => {
                        self.monitor = p.map(|mut p| {
                            for _ in 0..d {
                                let _ = p.push(0.0);
                            }
                            (p, d)
                        })
                    }
                }
            }
            // Capture → planar graph inputs at 48 kHz.
            raw.clear();
            while let Ok(v) = self.input.ring.pop() {
                raw.push(v);
            }
            let ch = self.input.channels.max(1);
            for p in &mut planar {
                p.clear();
            }
            if k == 1 {
                dsp::downmix(&raw, ch, &mut planar[0]);
            } else {
                for frame in raw.chunks_exact(ch) {
                    for (i, p) in planar.iter_mut().enumerate() {
                        p.push(frame[i % ch]);
                    }
                }
            }
            let ins: Vec<&[f32]> = planar.iter().map(Vec::as_slice).collect();
            rs_in.process(&ins, &mut fifo);
            if let (Some(r), Some(rs)) = (self.reference.as_mut(), rs_ref.as_mut()) {
                raw.clear();
                while let Ok(v) = r.ring.pop() {
                    raw.push(v);
                }
                mono.clear();
                dsp::downmix(&raw, r.channels, &mut mono);
                let mut tmp = [std::mem::take(&mut fifo_ref)];
                rs.process(&[&mono], &mut tmp);
                fifo_ref = std::mem::take(&mut tmp[0]);
                // Keep the reference within 200 ms of the microphone.
                let max = RATE as usize / 5 + fifo[0].len();
                if fifo_ref.len() > max {
                    fifo_ref.drain(..fifo_ref.len() - max);
                }
            }
            if fifo[0].len() < BLOCK {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            while fifo[0].len() >= BLOCK {
                let in_peak = dsp::peak(&fifo[0][..BLOCK]);
                Meters::bump(&self.meters.input, in_peak);
                let mut gin: Vec<&[f32]> = Vec::with_capacity(k);
                if let Some(aec) = self.aec.as_mut() {
                    let mut reference = [0.0f32; BLOCK];
                    let n = fifo_ref.len().min(BLOCK);
                    reference[..n].copy_from_slice(&fifo_ref[..n]);
                    fifo_ref.drain(..n);
                    aec.process(&fifo[0][..BLOCK], &reference, &mut cleaned);
                    gin.push(&cleaned);
                } else {
                    gin.push(&fifo[0][..BLOCK]);
                }
                for f in fifo.iter().skip(1) {
                    gin.push(&f[..BLOCK]);
                }
                let [l, r] = &mut outs;
                let no = self.graph.n_outputs();
                if no >= 2 {
                    self.graph.process(&gin, &mut [l.as_mut_slice(), r.as_mut_slice()]);
                } else {
                    self.graph.process(&gin, &mut [l.as_mut_slice()]);
                    r.copy_from_slice(l);
                }
                for f in &mut fifo {
                    f.drain(..BLOCK);
                }
                if let Some(g) = self.gain.as_mut() {
                    g.process(l, r);
                }
                let out_peak = dsp::peak(l).max(dsp::peak(r));
                Meters::bump(&self.meters.output, out_peak);
                Meters::bump(&self.meters.level, if self.out.is_some() { out_peak } else { in_peak });
                if let Some((m, _)) = self.monitor.as_mut() {
                    for i in 0..BLOCK {
                        let _ = m.push(0.5 * (outs[0][i] + outs[1][i]));
                    }
                }
                let (Some(out), Some(rs_out)) = (self.out.as_mut(), rs_out.as_mut()) else {
                    continue;
                };
                for c in &mut converted {
                    c.clear();
                }
                rs_out.process(&[&outs[0], &outs[1]], &mut converted);
                let och = out.channels.max(1);
                for i in 0..converted[0].len() {
                    for c in 0..och {
                        let v = if och == 1 {
                            0.5 * (converted[0][i] + converted[1][i])
                        } else {
                            converted[c % 2][i]
                        };
                        let _ = out.ring.push(v);
                    }
                }
            }
        }
        self.meters.running.store(false, Ordering::Relaxed);
    }
}

pub struct Engine {
    mic: Option<Path>,
    system: Option<Path>,
    pub mic_meters: Arc<Meters>,
    pub system_meters: Arc<Meters>,
    search: SearchPath,
    model: std::path::PathBuf,
}

/// The settings PipeWire would run, after the original's echo rule.
pub fn effective(s: &AppSettings, speakers: &str) -> AppSettings {
    let mut s = s.clone();
    s.echo_cancel.enabled = match s.echo_cancel.mode {
        EchoMode::Always => true,
        EchoMode::Never => false,
        EchoMode::Automatic => devices::microphone_can_hear_it(speakers),
    };
    s.runtime_settings()
}

impl Engine {
    pub fn new(search: SearchPath, model: std::path::PathBuf) -> Self {
        Self {
            mic: None,
            system: None,
            mic_meters: Arc::default(),
            system_meters: Arc::default(),
            search,
            model,
        }
    }

    /// Drops every stream, so the next [`Engine::apply`] opens them again
    /// (after the Windows audio service restarted, old streams are dead).
    pub fn reset(&mut self) {
        self.mic = None;
        self.system = None;
    }

    /// Only the digital part of the microphone volume moved (it moves at every
    /// step of a calibration): no reconciling, no device enumeration.
    pub fn set_gain(&mut self, db: f32) {
        if let Some(p) = self.mic.as_ref() {
            let _ = p.tx.send(Cmd::Gain(db));
        }
        if cfg!(windows) {
            let mut e = bl_live::shared::read_extras();
            e.digital_db = db;
            let _ = bl_live::shared::write_extras(&e);
        }
    }

    /// Brings the engine to `s` with devices `d`, as the original's
    /// reconcile/live-update does for PipeWire.
    pub fn apply(&mut self, s: &AppSettings, d: &DeviceChoice) -> Result<(), String> {
        let speakers = devices::find_output(d.speakers.as_deref())
            .and_then(|x| x.name().ok())
            .unwrap_or_default();
        let eff = effective(s, &speakers);
        let r = self.apply_mic(&eff, d);
        if let Err(e) = &r {
            *self.mic_meters.error.lock().unwrap() = Some(e.clone());
        } else {
            *self.mic_meters.error.lock().unwrap() = None;
        }
        let rs = self.apply_system(&eff, d);
        *self.system_meters.error.lock().unwrap() = rs.as_ref().err().cloned();
        r
    }

    fn apply_mic(&mut self, eff: &AppSettings, d: &DeviceChoice) -> Result<(), String> {
        if d.mode == Mode::Apo {
            return self.apply_mic_apo(d);
        }
        let spec = mic_spec(eff)?;
        let virtual_out = d.virtual_out.clone().or_else(|| {
            devices::outputs().into_iter().find(|n| devices::is_virtual_cable(n))
        });
        let Some(virtual_out) = virtual_out else {
            self.mic = None;
            return Err("no-virtual-cable".into());
        };
        let want = (d.mic.clone(), Some(virtual_out.clone()), d.speakers.clone());
        let aec_on = eff.echo_cancel.enabled;
        let swap_aec = match self.mic.as_ref() {
            Some(p) if p.devices == want && p.aec != aec_on && aec_on => Some(Box::new(self.load_aec()?)),
            _ => None,
        };
        if let Some(p) = self.mic.as_mut()
            && p.devices == want
        {
            if p.spec.same_topology(&spec) {
                let _ = p.tx.send(Cmd::Controls(spec.clone()));
            } else {
                let g = Graph::build(&spec, RATE, &self.search)?;
                let _ = p.tx.send(Cmd::Graph(Box::new(g)));
            }
            let _ = p.tx.send(Cmd::Gain(d.digital_db));
            if p.aec != aec_on {
                let _ = p.tx.send(Cmd::Aec(swap_aec));
                p.aec = aec_on;
            }
            p.spec = spec;
            return Ok(());
        }
        self.mic = None;
        let input = devices::find_input(d.mic.as_deref()).ok_or("no-microphone")?;
        let output = devices::find_output(Some(&virtual_out)).ok_or("no-virtual-cable")?;
        let mut streams = Vec::new();
        let reference = if cfg!(windows) {
            devices::find_output(d.speakers.as_deref())
                .and_then(|dev| capture(&dev, true).ok())
                .map(|(st, c)| {
                    streams.push(st);
                    c
                })
        } else {
            None // loopback capture is a WASAPI feature
        };
        let aec = if aec_on { Some(Box::new(self.load_aec()?)) } else { None };
        let mut gain = Gain::new();
        gain.set(d.digital_db);
        let graph = Graph::build(&spec, RATE, &self.search)?;
        let (st_in, input) = capture(&input, false)?;
        let (st_out, out) = playback(&output)?;
        streams.extend([st_in, st_out]);
        self.mic = Some(start(
            Worker {
                graph,
                aec,
                input,
                reference,
                out: Some(out),
                monitor: None,
                meters: self.mic_meters.clone(),
                gain: Some(gain),
            },
            streams,
            spec,
            aec_on,
            want,
        ));
        Ok(())
    }

    /// With the APO, Windows filters the microphone for every application;
    /// the app opens it like any of them (which also wakes the APO up) for
    /// the meters and "Listen back", without filtering it a second time.
    fn apply_mic_apo(&mut self, d: &DeviceChoice) -> Result<(), String> {
        let want = (d.mic.clone(), None, None);
        if self.mic.as_ref().is_some_and(|p| p.devices == want) {
            return Ok(());
        }
        self.mic = None;
        let mut spec = GraphSpec::parse(bl_live::chain::PASSTHROUGH)?;
        spec.inputs.push(("copy_r".into(), "In".into()));
        let graph = Graph::build(&spec, RATE, &self.search)?;
        let input = devices::find_input(d.mic.as_deref()).ok_or("no-microphone")?;
        let (st_in, input) = capture(&input, false)?;
        self.mic = Some(start(
            Worker {
                graph,
                aec: None,
                input,
                reference: None,
                out: None,
                monitor: None,
                meters: self.mic_meters.clone(),
                gain: None,
            },
            vec![st_in],
            spec,
            false,
            want,
        ));
        Ok(())
    }

    fn apply_system(&mut self, eff: &AppSettings, d: &DeviceChoice) -> Result<(), String> {
        let (Some(cap), Some(play)) = (d.system_capture.clone(), d.system_play.clone()) else {
            self.system = None;
            return Ok(());
        };
        if !eff.output_filter.enabled {
            self.system = None;
            return Ok(());
        }
        let spec = GraphSpec::parse(&bl_core::pipeline::build_output_conf(eff))?;
        let want = (Some(cap.clone()), Some(play.clone()), None);
        if let Some(p) = self.system.as_mut()
            && p.devices == want
        {
            if p.spec.same_topology(&spec) {
                let _ = p.tx.send(Cmd::Controls(spec.clone()));
            } else {
                let g = Graph::build(&spec, RATE, &self.search)?;
                let _ = p.tx.send(Cmd::Graph(Box::new(g)));
            }
            p.spec = spec;
            return Ok(());
        }
        self.system = None;
        let input = devices::find_output(Some(&cap)).ok_or("system-capture")?;
        let output = devices::find_output(Some(&play)).ok_or("system-play")?;
        let graph = Graph::build(&spec, RATE, &self.search)?;
        let (st_in, input) = capture(&input, true)?;
        let (st_out, out) = playback(&output)?;
        self.system = Some(start(
            Worker {
                graph,
                aec: None,
                input,
                reference: None,
                out: Some(out),
                monitor: None,
                meters: self.system_meters.clone(),
                gain: None,
            },
            vec![st_in, st_out],
            spec,
            false,
            want,
        ));
        Ok(())
    }

    fn load_aec(&self) -> Result<EchoCanceller, String> {
        EchoCanceller::load(&self.model.to_string_lossy())
    }

    /// "Listen back": your filtered voice on the default output, 2 s later.
    pub fn set_monitor(&mut self, on: bool) -> Result<(), String> {
        let Some(p) = self.mic.as_mut() else {
            return Ok(());
        };
        if !on {
            p.monitor = None;
            let _ = p.tx.send(Cmd::Monitor(None, 0));
            return Ok(());
        }
        let dev = devices::find_output(None).ok_or("no-output")?;
        let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
        let rate = cfg.sample_rate().0;
        let ch = cfg.channels() as usize;
        // The monitor ring is mono at 48 kHz; the stream converts by nearest
        // sample, which is fine for listening back.
        let (prod, mut cons) = rtrb::RingBuffer::<f32>::new(MONITOR_DELAY + RATE as usize);
        let step = RATE as f64 / f64::from(rate);
        let mut acc = 0.0f64;
        let mut last = 0.0f32;
        let stream = dev
            .build_output_stream(
                &cfg.config(),
                move |data: &mut [f32], _| {
                    for frame in data.chunks_mut(ch) {
                        acc += step;
                        while acc >= 1.0 {
                            last = cons.pop().unwrap_or(0.0);
                            acc -= 1.0;
                        }
                        frame.fill(last);
                    }
                },
                |e| log::warn!("monitor: {e}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        p.monitor = Some(stream);
        let _ = p.tx.send(Cmd::Monitor(Some(prod), MONITOR_DELAY));
        Ok(())
    }
}

fn start(
    worker: Worker,
    streams: Vec<cpal::Stream>,
    spec: GraphSpec,
    aec: bool,
    devices: (Option<String>, Option<String>, Option<String>),
) -> Path {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let handle = std::thread::Builder::new()
        .name("filtrar-ruidos-audio".into())
        .spawn(move || worker.run(rx, s2))
        .expect("spawn audio worker");
    Path {
        tx,
        stop,
        worker: Some(handle),
        _streams: streams,
        monitor: None,
        spec,
        aec,
        devices,
    }
}
