//! Runs the same input through one LADSPA label from two builds of a plugin
//! and reports how far apart the outputs are.
//! `compare_ladspa <a.so> <b.so> <label> [Port=value ...]`
use bl_chain::{Graph, GraphSpec, SearchPath};

fn conf(plugin: &str, label: &str, controls: &[(String, String)], ports: (&str, &str)) -> String {
    let c: String = controls.iter().map(|(k, v)| format!("\"{k}\" = {v}\n")).collect();
    format!(
        "{{ filter.graph = {{ nodes = [ {{ type = ladspa name = p plugin = \"{plugin}\" label = \"{label}\" control = {{ {c} }} }} ] \
         inputs = [ \"p:{}\" ] outputs = [ \"p:{}\" ] }} }}",
        ports.0, ports.1
    )
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (pa, pb, label) = (&a[0], &a[1], &a[2]);
    let controls: Vec<(String, String)> = a[3..]
        .iter()
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap();
            (k.to_string(), v.to_string())
        })
        .collect();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vendor/speech-enhancement-native/testdata/speech.pcm");
    let x: Vec<f32> = std::fs::read(path)
        .unwrap()
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
        .collect();
    let ports = (
        std::env::var("IN_PORT").unwrap_or("Input".into()),
        std::env::var("OUT_PORT").unwrap_or("Output".into()),
    );
    let run = |p: &str| {
        let spec = GraphSpec::parse(&conf(p, label, &controls, (&ports.0, &ports.1))).unwrap();
        let mut g = Graph::build(&spec, 48_000, &SearchPath::default()).unwrap();
        let mut y = vec![0.0f32; x.len()];
        for (xi, yi) in x.chunks(480).zip(y.chunks_mut(480)) {
            g.process(&[xi], &mut [yi]);
        }
        y
    };
    let (ya, yb) = (run(pa), run(pb));
    let sig: f64 = ya.iter().map(|v| f64::from(*v).powi(2)).sum();
    let err: f64 = ya.iter().zip(&yb).map(|(p, q)| f64::from(p - q).powi(2)).sum();
    let maxd = ya.iter().zip(&yb).map(|(p, q)| (p - q).abs()).fold(0.0f32, f32::max);
    println!("{label}: max |diff| {maxd:.2e}, SNR {:.1} dB", 10.0 * (sig / err.max(1e-30)).log10());
}
