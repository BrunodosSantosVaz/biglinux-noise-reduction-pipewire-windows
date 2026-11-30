//! The microphone chain outside PipeWire: which graph the original runs, and
//! a processor that runs it on a device stream.

use crate::agc::Gain;
use crate::dsp;
use bl_aec::EchoCanceller;
use bl_chain::{Graph, GraphSpec};
use bl_core::config::AppSettings;

/// The graphs' rate (PipeWire's default clock rate on BigLinux).
pub const RATE: u32 = 48_000;

/// A graph that only fans the microphone out to two channels: what applications
/// receive when every filter is off (on Linux they then read the raw microphone).
pub const PASSTHROUGH: &str = r#"{ filter.graph = { nodes = [
    { type = builtin name = "copy_l" plugin = "builtin" label = "copy" }
    { type = builtin name = "copy_r" plugin = "builtin" label = "copy" }
  ]
  links = [ ]
  inputs = [ "copy_l:In" ]
  outputs = [ "copy_l:Out" "copy_r:Out" ] } }"#;

/// The microphone graph for already-effective settings: the original chain
/// when it is wanted, the pass-through otherwise.
pub fn mic_spec(eff: &AppSettings) -> Result<GraphSpec, String> {
    if bl_core::pipeline::mic_chain_wanted(eff) {
        GraphSpec::parse(&bl_core::pipeline::build_mic_conf(eff))
    } else {
        // Copy fans out: the copy_r input follows copy_l's input.
        let mut spec = GraphSpec::parse(PASSTHROUGH)?;
        spec.inputs.push(("copy_r".into(), "In".into()));
        Ok(spec)
    }
}

/// The settings the APO runs: the original's runtime rules, without echo
/// cancellation (inside the microphone's effects the APO does not hear the
/// speakers, so there is no reference to cancel).
pub fn apo_settings(s: &AppSettings) -> AppSettings {
    let mut s = s.clone();
    s.echo_cancel.enabled = false;
    s.runtime_settings()
}

/// Runs a 48 kHz mono-in graph on interleaved device frames of any rate and
/// channel count, returning as many frames as it is given. Off 48 kHz the
/// stream is resampled both ways behind a fixed 25 ms delay.
pub struct Processor {
    graph: Graph,
    gain: Gain,
    aec: Option<Box<EchoCanceller>>,
    reference: Vec<f32>,
    cleaned: Vec<f32>,
    rate: u32,
    channels: usize,
    rs: Option<(dsp::Stream, dsp::Stream)>,
    mono: Vec<f32>,
    fifo48: Vec<Vec<f32>>,
    out48: [Vec<f32>; 2],
    fifo_out: Vec<Vec<f32>>,
    prefill: usize,
}

impl Processor {
    pub fn new(graph: Graph, rate: u32, channels: usize) -> Self {
        let resample = rate != RATE;
        let prefill = if resample { rate as usize * 25 / 1000 } else { 0 };
        let cap = rate.max(RATE) as usize;
        let mut fifo_out = vec![Vec::with_capacity(cap); 2];
        for f in &mut fifo_out {
            f.resize(prefill, 0.0);
        }
        Self {
            graph,
            gain: Gain::new(),
            aec: None,
            reference: Vec::with_capacity(cap),
            cleaned: Vec::with_capacity(cap),
            rate,
            channels: channels.max(1),
            rs: resample.then(|| (dsp::Stream::new(rate, RATE, 1), dsp::Stream::new(RATE, rate, 2))),
            mono: Vec::with_capacity(cap),
            fifo48: vec![Vec::with_capacity(cap)],
            out48: [Vec::with_capacity(cap), Vec::with_capacity(cap)],
            fifo_out,
            prefill,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The delay the stream adapters add, in device frames (the graph's own
    /// look-ahead comes on top, as on Linux).
    pub fn latency_frames(&self) -> usize {
        self.prefill
    }

    /// Swaps the running graph with `graph`: the caller gets the old one
    /// back in the same allocation, to free it away from the audio thread.
    pub fn exchange_graph(&mut self, graph: &mut Graph) {
        std::mem::swap(&mut self.graph, graph);
    }

    /// Swaps the echo canceller (`None` = off); the caller gets the old one
    /// back, to free it away from the audio thread.
    pub fn exchange_aec(&mut self, aec: &mut Option<Box<EchoCanceller>>) {
        std::mem::swap(&mut self.aec, aec);
    }

    pub fn echo_cancelling(&self) -> bool {
        self.aec.is_some()
    }

    /// The digital volume, in dB, applied after the filter.
    pub fn set_gain(&mut self, db: f32) {
        self.gain.set(db);
    }

    /// A settings change that keeps the graph's shape: new control values only.
    pub fn apply_controls(&mut self, spec: &GraphSpec) {
        self.graph.apply_controls(spec);
    }

    /// Filters `output.len() / channels` interleaved frames. `None` input is
    /// silence. Returns the input and output peaks.
    pub fn process(&mut self, input: Option<&[f32]>, output: &mut [f32]) -> (f32, f32) {
        let ch = self.channels;
        let n = output.len() / ch;
        self.mono.clear();
        match input {
            Some(x) => dsp::downmix(&x[..(n * ch).min(x.len())], ch, &mut self.mono),
            None => {}
        }
        self.mono.resize(n, 0.0);
        let in_peak = dsp::peak(&self.mono);
        match self.rs.as_mut() {
            None => {
                cancel_echo(&mut self.aec, &mut self.mono, &mut self.reference, &mut self.cleaned);
                run_graph(&mut self.graph, &self.mono, &mut self.out48);
                let [l, r] = &mut self.out48;
                self.gain.process(l, r);
                interleave(&self.out48[0], &self.out48[1], 0, n, ch, output);
            }
            Some((rs_in, rs_out)) => {
                rs_in.process(&[&self.mono], &mut self.fifo48);
                if !self.fifo48[0].is_empty() {
                    cancel_echo(&mut self.aec, &mut self.fifo48[0], &mut self.reference, &mut self.cleaned);
                    run_graph(&mut self.graph, &self.fifo48[0], &mut self.out48);
                    self.fifo48[0].clear();
                    let [l, r] = &mut self.out48;
                    self.gain.process(l, r);
                    rs_out.process(&[&self.out48[0], &self.out48[1]], &mut self.fifo_out);
                }
                let take = self.fifo_out[0].len().min(n);
                interleave(&self.fifo_out[0], &self.fifo_out[1], 0, take, ch, output);
                output[take * ch..n * ch].fill(0.0);
                for f in &mut self.fifo_out {
                    f.drain(..take);
                }
                // Clock drift guard: never let the delay grow past 30 ms extra.
                let max = self.prefill + self.rate as usize * 3 / 100;
                let len = self.fifo_out[0].len();
                if len > max {
                    for f in &mut self.fifo_out {
                        f.drain(..len - self.prefill);
                    }
                }
            }
        }
        let mut out_peak = 0.0f32;
        for v in output[..n * ch].iter_mut() {
            if !v.is_finite() {
                *v = 0.0;
            }
            *v = v.clamp(-1.0, 1.0);
            out_peak = out_peak.max(v.abs());
        }
        (in_peak, out_peak)
    }
}

/// Removes the speakers' echo from `mic` (48 kHz mono) in place.
fn cancel_echo(aec: &mut Option<Box<EchoCanceller>>, mic: &mut [f32], reference: &mut Vec<f32>, out: &mut Vec<f32>) {
    let Some(aec) = aec.as_mut() else { return };
    reference.resize(mic.len(), 0.0);
    out.resize(mic.len(), 0.0);
    crate::echoref::pull(reference);
    aec.process(mic, reference, out);
    mic.copy_from_slice(out);
}

fn run_graph(graph: &mut Graph, x: &[f32], out: &mut [Vec<f32>; 2]) {
    for o in out.iter_mut() {
        o.clear();
        o.resize(x.len(), 0.0);
    }
    // Every graph input hears the microphone (the pass-through has two).
    let ins = [x, x, x, x];
    let k = graph.n_inputs().clamp(1, ins.len());
    let [l, r] = out;
    if graph.n_outputs() >= 2 {
        graph.process(&ins[..k], &mut [l.as_mut_slice(), r.as_mut_slice()]);
    } else {
        graph.process(&ins[..k], &mut [l.as_mut_slice()]);
        r.copy_from_slice(l);
    }
}

/// Frames `from..from + n` of the stereo pair to `ch` interleaved channels:
/// FL/FR on the first two, their mix on a mono device and on extra channels.
fn interleave(l: &[f32], r: &[f32], from: usize, n: usize, ch: usize, out: &mut [f32]) {
    for i in 0..n {
        let (a, b) = (l[from + i], r[from + i]);
        let frame = &mut out[i * ch..(i + 1) * ch];
        if ch == 1 {
            frame[0] = 0.5 * (a + b);
        } else {
            frame[0] = a;
            frame[1] = b;
            for v in &mut frame[2..] {
                *v = 0.5 * (a + b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_chain::SearchPath;

    fn passthrough() -> Graph {
        let spec = mic_spec(&AppSettings { mic_bypass: true, ..Default::default() }.runtime_settings()).unwrap();
        Graph::build(&spec, RATE, &SearchPath { dirs: vec![] }).unwrap()
    }

    fn tone(rate: u32, ch: usize, secs: f32) -> Vec<f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n)
            .flat_map(|i| {
                let v = 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
                std::iter::repeat_n(v, ch)
            })
            .collect()
    }

    fn run(rate: u32, ch: usize, period: usize) -> (Processor, Vec<f32>, Vec<f32>) {
        let mut p = Processor::new(passthrough(), rate, ch);
        let x = tone(rate, ch, 1.0);
        let mut y = vec![0.0f32; x.len()];
        for (i, o) in x.chunks(period * ch).zip(y.chunks_mut(period * ch)) {
            p.process(Some(i), o);
        }
        (p, x, y)
    }

    #[test]
    fn passthrough_at_48k_is_exact() {
        let (p, x, y) = run(48_000, 2, 480);
        assert_eq!(p.latency_frames(), 0);
        assert_eq!(x, y);
    }

    #[test]
    fn resamples_44k1_with_fixed_delay() {
        for (ch, period) in [(1, 441), (2, 441), (4, 128), (2, 1000)] {
            let (p, x, y) = run(44_100, ch, period);
            assert_eq!(p.latency_frames(), 1102);
            assert_eq!(x.len(), y.len());
            // After the delay the tone comes back at the same level.
            let tail = &y[y.len() / 2..];
            let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!((peak - 0.5).abs() < 0.05, "ch {ch} period {period}: peak {peak}");
            assert!(y[..ch * 100].iter().all(|v| *v == 0.0), "starts with the fixed delay");
        }
    }

    #[test]
    fn mono_device_gets_the_mix() {
        let (_, x, y) = run(48_000, 1, 480);
        assert_eq!(x, y);
    }
}
