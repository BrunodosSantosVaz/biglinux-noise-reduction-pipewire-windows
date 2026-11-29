//! Runs the graphs the original BigLinux code renders through `bl-chain`, with
//! the plugin libraries installed on this machine (Linux) or shipped beside
//! the tests (Windows, `BL_LADSPA_DIR`).

use bl_chain::{Graph, GraphSpec, SearchPath};
use bl_core::config::{AppSettings, NoiseModel};

const SR: usize = 48_000;

/// The speech clip of speech-enhancement-native's test data; `BL_TESTDATA`
/// points elsewhere when the test binary runs on another machine.
fn speech() -> Vec<f32> {
    let dir = std::env::var("BL_TESTDATA").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../vendor/speech-enhancement-native/testdata").into()
    });
    std::fs::read(format!("{dir}/speech.pcm"))
        .expect("speech.pcm from speech-enhancement-native")
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
        .collect()
}

/// 2 s of noise, the speech over noise, 1 s of noise.
fn noisy() -> (Vec<f32>, std::ops::Range<usize>) {
    let s = speech();
    let mut x = vec![0.0f32; 2 * SR];
    x.extend(&s);
    x.extend(vec![0.0f32; SR]);
    let mut seed = 0x1234_5678u32;
    for v in x.iter_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *v += ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.06;
    }
    (x, (2 * SR + s.len() / 4)..(2 * SR + 3 * s.len() / 4))
}

fn search() -> SearchPath {
    let mut dirs = Vec::new();
    if let Some(d) = std::env::var_os("BL_LADSPA_DIR") {
        dirs.push(d.into());
    }
    SearchPath { dirs }
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

fn run(conf: &str, x: &[f32]) -> Vec<Vec<f32>> {
    let spec = GraphSpec::parse(conf).expect("parse");
    let mut g = Graph::build(&spec, SR as u32, &search()).expect("build");
    let mut outs = vec![vec![0.0f32; x.len()]; g.n_outputs()];
    // Uneven host blocks, as a sound card delivers them.
    let sizes = [441usize, 480, 1, 1024, 2000, 333];
    let mut off = 0;
    let mut k = 0;
    while off < x.len() {
        let len = sizes[k % sizes.len()].min(x.len() - off);
        let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[off..off + len]).collect();
        g.process(&[&x[off..off + len]], &mut o);
        off += len;
        k += 1;
    }
    outs
}

fn check_denoises(s: &AppSettings) {
    let conf = bl_core::pipeline::build_mic_conf(s);
    let (x, speech_part) = noisy();
    let outs = run(&conf, &x);
    assert_eq!(outs.len(), 2, "the mic graph fans out to FL/FR");
    assert_eq!(outs[0], outs[1], "both channels carry the same mono chain");
    let y = &outs[0];
    assert!(y.iter().all(|v| v.is_finite()));
    let noise_in = rms(&x[(SR + SR / 4)..2 * SR]);
    let noise_out = rms(&y[(SR + SR / 4)..2 * SR]);
    let speech_out = rms(&y[speech_part.clone()]);
    eprintln!(
        "{:?}: noise {:.1} dB -> {:.1} dB, speech out {:.1} dB",
        s.noise_reduction.model,
        20.0 * noise_in.log10(),
        20.0 * noise_out.max(1e-9).log10(),
        20.0 * speech_out.log10()
    );
    assert!(noise_out < noise_in * 0.1, "at least 20 dB less noise in the pause");
    assert!(speech_out > noise_in, "the voice survives");
}

#[test]
fn default_mic_graph_dfn3() {
    check_denoises(&AppSettings::default());
}

#[test]
fn mic_graph_dfn3_ll() {
    let mut s = AppSettings::default();
    s.noise_reduction.model = NoiseModel::Dfn3Ll;
    check_denoises(&s);
}

#[test]
fn mic_graph_dpdfnet() {
    let mut s = AppSettings::default();
    s.noise_reduction.model = NoiseModel::Dpdfnet;
    check_denoises(&s);
}

#[test]
fn mic_graph_with_every_stage() {
    let mut s = AppSettings::default();
    s.hpf.enabled = true;
    s.gate.enabled = true;
    s.compressor.enabled = true;
    s.equalizer.enabled = true;
    s.equalizer.bands = vec![2.0; s.equalizer.bands.len()];
    let conf = bl_core::pipeline::build_mic_conf(&s);
    let spec = GraphSpec::parse(&conf).unwrap();
    let labels: Vec<&str> = spec.nodes.iter().map(|n| n.label.as_str()).collect();
    for want in ["bq_highpass", "gate", "sc4m", "param_eq", "linear", "clamp", "copy"] {
        assert!(labels.contains(&want), "{want} in {labels:?}");
    }
    let (x, _) = noisy();
    let outs = run(&conf, &x);
    assert!(outs[0].iter().all(|v| v.is_finite() && v.abs() <= 1.0));
}

#[test]
fn output_graph_runs() {
    let mut s = AppSettings::default();
    s.output_filter.enabled = true;
    let conf = bl_core::pipeline::build_output_conf(&s);
    let spec = GraphSpec::parse(&conf).unwrap();
    let mut g = Graph::build(&spec, SR as u32, &search()).expect("build");
    let (x, _) = noisy();
    let mut outs = vec![vec![0.0f32; x.len()]; g.n_outputs()];
    let ins: Vec<&[f32]> = (0..g.n_inputs()).map(|_| x.as_slice()).collect();
    let mut o: Vec<&mut [f32]> = outs.iter_mut().map(|v| v.as_mut_slice()).collect();
    g.process(&ins, &mut o);
    assert!(outs.iter().all(|c| c.iter().all(|v| v.is_finite())));
}

#[test]
fn live_controls_follow_settings() {
    let mut a = AppSettings::default();
    let mut b = a.clone();
    b.noise_reduction.strength = 0.5;
    let sa = GraphSpec::parse(&bl_core::pipeline::build_mic_conf(&a)).unwrap();
    let sb = GraphSpec::parse(&bl_core::pipeline::build_mic_conf(&b)).unwrap();
    assert!(sa.same_topology(&sb), "strength is a live control");
    let mut g = Graph::build(&sa, SR as u32, &search()).unwrap();
    g.apply_controls(&sb);
    a.noise_reduction.enabled = false;
    let sc = GraphSpec::parse(&bl_core::pipeline::build_mic_conf(&a)).unwrap();
    assert!(!sa.same_topology(&sc), "turning the denoiser off drops its node");
}
