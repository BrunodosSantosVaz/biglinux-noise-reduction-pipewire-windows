use bl_core::config::AppSettings;
fn main() {
    let mut s = AppSettings::default();
    let all = std::env::args().any(|a| a == "--all");
    if all {
        s.hpf.enabled = true;
        s.gate.enabled = true;
        s.compressor.enabled = true;
        s.equalizer.enabled = true;
        s.equalizer.bands = vec![3.0; s.equalizer.bands.len().max(10)];
        s.stereo.enabled = true;
        s.output_filter.enabled = true;
    }
    println!("##### MIC\n{}", bl_core::pipeline::build_mic_conf(&s));
    println!("##### OUTPUT\n{}", bl_core::pipeline::build_output_conf(&s));
}
