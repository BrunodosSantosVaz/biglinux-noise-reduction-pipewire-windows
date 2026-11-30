//! The APO's work: the original graph on the audio thread, rebuilt or updated
//! when the app changes the settings, and a status the app reads to tell the
//! user the filter is working.

use bl_chain::{Graph, GraphSpec, SearchPath};
use bl_core::config::AppSettings;
use bl_aec::EchoCanceller;
use bl_live::chain::{self, Processor, RATE};
use bl_live::{dsp, echoref};
use bl_live::shared::{self, ApoStatus};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Once};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

enum Cmd {
    Graph(Box<Graph>),
    Controls(Box<GraphSpec>),
    Gain(f32),
    Aec(Option<Box<EchoCanceller>>),
}

/// What the audio thread hands back to be freed elsewhere (held only to be
/// dropped by the watcher).
#[allow(dead_code)]
enum Trash {
    Graph(Box<Graph>),
    Spec(Box<GraphSpec>),
    Aec(Option<Box<EchoCanceller>>),
}

#[derive(Default)]
struct Stats {
    frames: AtomicU64,
    in_peak: AtomicU32,
    out_peak: AtomicU32,
    failed: AtomicBool,
}

impl Stats {
    fn bump(slot: &AtomicU32, v: f32) {
        let _ = slot.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
            (v > f32::from_bits(old)).then_some(v.to_bits())
        });
    }
}

/// The folder this DLL was loaded from: `ladspa\` and `models\` are beside it.
pub fn module_dir() -> PathBuf {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleFileNameW, GetModuleHandleExW,
    };
    unsafe {
        let mut module = std::ptr::null_mut();
        let anchor = module_dir as *const () as *const u16;
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            anchor,
            &mut module,
        ) == 0
        {
            return PathBuf::new();
        }
        let mut buf = vec![0u16; 32_768];
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        let path = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
        path.parent().map(PathBuf::from).unwrap_or_default()
    }
}

/// The DLL's file path (for self-registration).
pub fn module_path() -> PathBuf {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleFileNameW, GetModuleHandleExW,
    };
    unsafe {
        let mut module = std::ptr::null_mut();
        let anchor = module_path as *const () as *const u16;
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            anchor,
            &mut module,
        );
        let mut buf = vec![0u16; 32_768];
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    }
}

/// The DPDFNet engine reads its weights from `DPDFNET_NATIVE_MODEL`; inside
/// the audio service nobody sets it, so point it at the shipped model.
fn init_env() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("DPDFNET_NATIVE_MODEL").is_none() {
            let model = module_dir().join("models").join("dpdfnet2_48khz_hr-w8a16");
            // SAFETY: SetEnvironmentVariableW is thread-safe on Windows.
            unsafe { std::env::set_var("DPDFNET_NATIVE_MODEL", model) };
        }
    });
}

fn search_path() -> SearchPath {
    let mut dirs = Vec::new();
    if let Some(d) = std::env::var_os("BL_LADSPA_DIR") {
        dirs.push(PathBuf::from(d));
    }
    dirs.push(module_dir().join("ladspa"));
    SearchPath { dirs }
}

/// The settings the app mirrored, or the original's defaults.
fn current_settings() -> AppSettings {
    shared::read_settings().unwrap_or_else(|| chain::apo_settings(&AppSettings::default()))
}

fn model_name(s: &AppSettings) -> String {
    if bl_core::pipeline::mic_chain_wanted(s) && s.noise_reduction.enabled {
        format!("{:?}", s.noise_reduction.model)
    } else {
        "off".into()
    }
}

fn passthrough() -> (GraphSpec, Graph) {
    let mut s = AppSettings::default();
    s.mic_bypass = true;
    let spec = chain::mic_spec(&s.runtime_settings()).expect("pass-through graph");
    let g = Graph::build(&spec, RATE, &SearchPath { dirs: vec![] }).expect("builtin copy");
    (spec, g)
}

/// The settings' graph, or the pass-through and the reason.
fn build(s: &AppSettings, search: &SearchPath) -> (GraphSpec, Graph, Option<String>) {
    match chain::mic_spec(s).and_then(|spec| Graph::build(&spec, RATE, search).map(|g| (spec, g))) {
        Ok((spec, g)) => (spec, g, None),
        Err(e) => {
            let (spec, g) = passthrough();
            (spec, g, Some(e))
        }
    }
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp_of(path: std::path::PathBuf) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn stamp() -> (Stamp, Stamp) {
    (stamp_of(shared::settings_file()), stamp_of(shared::extras_file()))
}

/// One locked APO: the audio-thread half and the watcher thread.
pub struct Mic {
    proc: Processor,
    cmds: rtrb::Consumer<Cmd>,
    trash: rtrb::Producer<Trash>,
    stats: Arc<Stats>,
    stop: Arc<AtomicBool>,
    watcher: Option<JoinHandle<()>>,
    scratch: Vec<f32>,
}

impl Mic {
    pub fn start(rate: u32, channels: usize, max_frames: usize, endpoint: String) -> Mic {
        init_env();
        let search = search_path();
        let settings = current_settings();
        let (spec, graph, error) = build(&settings, &search);
        let mut proc = Processor::new(graph, rate, channels);
        proc.set_gain(shared::read_extras().digital_db);
        echoref::init();
        let (cmd_tx, cmds) = rtrb::RingBuffer::new(8);
        let (trash, trash_rx) = rtrb::RingBuffer::new(16);
        let stats = Arc::new(Stats::default());
        let stop = Arc::new(AtomicBool::new(false));
        let watcher = Watcher {
            cmds: cmd_tx,
            trash: trash_rx,
            stats: stats.clone(),
            stop: stop.clone(),
            spec,
            stamp: stamp(),
            search,
            echo: false,
            status: ApoStatus {
                version: env!("CARGO_PKG_VERSION").into(),
                pid: std::process::id(),
                endpoint,
                rate,
                channels: channels as u32,
                model: model_name(&settings),
                error,
                ..Default::default()
            },
        };
        let watcher = std::thread::Builder::new()
            .name("filtrar-ruidos-apo".into())
            .spawn(move || {
                let mut watcher = watcher;
                watcher.extras();
                watcher.run()
            })
            .ok();
        Mic {
            proc,
            cmds,
            trash,
            stats,
            stop,
            watcher,
            scratch: Vec::with_capacity(max_frames.max(4096) * channels.max(1)),
        }
    }

    pub fn channels(&self) -> usize {
        self.proc.channels()
    }

    pub fn latency_hns(&self) -> i64 {
        (self.proc.latency_frames() as i64 * 10_000_000) / i64::from(self.proc.rate().max(1))
    }

    /// The audio thread: never blocks, never panics out, frees nothing.
    pub fn process(&mut self, input: Option<&[f32]>, output: &mut [f32], same_buffer: bool) {
        while let Ok(cmd) = self.cmds.pop() {
            match cmd {
                Cmd::Graph(mut g) => {
                    self.proc.exchange_graph(&mut g);
                    let _ = self.trash.push(Trash::Graph(g));
                }
                Cmd::Controls(spec) => {
                    self.proc.apply_controls(&spec);
                    let _ = self.trash.push(Trash::Spec(spec));
                }
                Cmd::Gain(db) => self.proc.set_gain(db),
                Cmd::Aec(mut a) => {
                    self.proc.exchange_aec(&mut a);
                    let _ = self.trash.push(Trash::Aec(a));
                }
            }
        }
        let n = output.len() / self.proc.channels();
        if self.stats.failed.load(Ordering::Relaxed) {
            match input {
                Some(x) if !same_buffer => output.copy_from_slice(&x[..output.len()]),
                Some(_) => {}
                None => output.fill(0.0),
            }
            return;
        }
        // In place: keep a copy of the input before the output overwrites it.
        let input = match input {
            Some(x) if same_buffer => {
                self.scratch.clear();
                self.scratch.extend_from_slice(x);
                Some(&self.scratch[..])
            }
            other => other,
        };
        let proc = &mut self.proc;
        match catch_unwind(AssertUnwindSafe(|| proc.process(input, output))) {
            Ok((i, o)) => {
                Stats::bump(&self.stats.in_peak, i);
                Stats::bump(&self.stats.out_peak, o);
                self.stats.frames.fetch_add(n as u64, Ordering::Relaxed);
            }
            Err(_) => {
                // Never take the microphone down: from now on, pass it through.
                self.stats.failed.store(true, Ordering::Relaxed);
                match input {
                    Some(x) => output.copy_from_slice(&x[..output.len()]),
                    None => output.fill(0.0),
                }
            }
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.watcher.take() {
            let _ = w.join();
        }
    }
}

/// Follows the settings file and reports the status, off the audio thread.
struct Watcher {
    cmds: rtrb::Producer<Cmd>,
    trash: rtrb::Consumer<Trash>,
    stats: Arc<Stats>,
    stop: Arc<AtomicBool>,
    spec: GraphSpec,
    stamp: (Stamp, Stamp),
    search: SearchPath,
    status: ApoStatus,
    /// The echo canceller the audio thread has.
    echo: bool,
}

impl Watcher {
    fn run(mut self) {
        let mut tick = 0u64;
        let mut last_frames = 0u64;
        while !self.stop.load(Ordering::Relaxed) {
            while let Ok(t) = self.trash.pop() {
                drop(t);
            }
            let st = stamp();
            if st.1 != self.stamp.1 {
                self.extras();
            }
            if st.0 != self.stamp.0 {
                self.reload();
            }
            self.stamp = st;
            if tick % 2 == 0 {
                let frames = self.stats.frames.load(Ordering::Relaxed);
                let now = shared::now_ms();
                if frames != last_frames {
                    self.status.last_audio_ms = now;
                    last_frames = frames;
                }
                self.status.echo = self.echo;
                self.status.echo_ref = self.echo && echoref::alive_within(3_000);
                self.status.frames = frames;
                self.status.written_ms = now;
                self.status.input_db = shared::to_db(f32::from_bits(self.stats.in_peak.swap(0, Ordering::Relaxed)));
                self.status.output_db = shared::to_db(f32::from_bits(self.stats.out_peak.swap(0, Ordering::Relaxed)));
                if self.stats.failed.load(Ordering::Relaxed) {
                    self.status.error = Some("the filter stopped after an internal error; passing the microphone through".into());
                }
                let _ = shared::write_status(&self.status);
            }
            tick += 1;
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Automatic volume, and the echo canceller (loaded here, off the audio thread).
    fn extras(&mut self) {
        let e = shared::read_extras();
        let _ = self.cmds.push(Cmd::Gain(e.digital_db));
        if e.echo != self.echo {
            let aec = e.echo.then(|| {
                let model = module_dir().join("models").join(bl_aec::MODEL_FILE);
                EchoCanceller::load(&model.to_string_lossy())
            });
            match aec {
                Some(Err(err)) => self.status.error = Some(format!("echo cancellation: {err}")),
                other => {
                    let aec = other.and_then(Result::ok).map(Box::new);
                    if self.cmds.push(Cmd::Aec(aec)).is_ok() {
                        self.echo = e.echo;
                    }
                }
            }
        }
    }

    fn reload(&mut self) {
        let s = current_settings();
        self.status.model = model_name(&s);
        match chain::mic_spec(&s) {
            Ok(spec) if spec.same_topology(&self.spec) => {
                let _ = self.cmds.push(Cmd::Controls(Box::new(spec.clone())));
                self.spec = spec;
                self.status.error = None;
            }
            _ => {
                let (spec, g, error) = build(&s, &self.search);
                if self.cmds.push(Cmd::Graph(Box::new(g))).is_ok() {
                    self.spec = spec;
                }
                self.status.error = error;
            }
        }
    }
}

/// The speakers' side: passes the sound through untouched and hands a copy
/// to the microphone's echo canceller ([`echoref`]).
pub struct Tap {
    rate: u32,
    channels: usize,
    rs: dsp::Stream,
    mono: Vec<f32>,
    mono48: Vec<Vec<f32>>,
    stats: Arc<Stats>,
    stop: Arc<AtomicBool>,
    reporter: Option<JoinHandle<()>>,
}

impl Tap {
    fn start(rate: u32, channels: usize, endpoint: String) -> Tap {
        echoref::init();
        let stats = Arc::new(Stats::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st) = (stats.clone(), stop.clone());
        let reporter = std::thread::Builder::new()
            .name("filtrar-ruidos-apo-out".into())
            .spawn(move || {
                let mut status = ApoStatus {
                    version: env!("CARGO_PKG_VERSION").into(),
                    pid: std::process::id(),
                    endpoint,
                    rate,
                    channels: channels as u32,
                    model: "speaker".into(),
                    ..Default::default()
                };
                let mut last = 0u64;
                while !st.load(Ordering::Relaxed) {
                    let frames = s.frames.load(Ordering::Relaxed);
                    let now = shared::now_ms();
                    if frames != last {
                        status.last_audio_ms = now;
                        last = frames;
                    }
                    status.frames = frames;
                    status.written_ms = now;
                    status.input_db = shared::to_db(f32::from_bits(s.in_peak.swap(0, Ordering::Relaxed)));
                    let _ = shared::write_status(&status);
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
            .ok();
        let cap = rate.max(RATE) as usize;
        Tap {
            rate,
            channels: channels.max(1),
            rs: dsp::Stream::new(rate, RATE, 1),
            mono: Vec::with_capacity(cap),
            mono48: vec![Vec::with_capacity(cap)],
            stats,
            stop,
            reporter,
        }
    }

    fn process(&mut self, input: Option<&[f32]>, output: &mut [f32], same_buffer: bool) {
        match input {
            Some(x) if !same_buffer => output.copy_from_slice(&x[..output.len()]),
            Some(_) => {}
            None => output.fill(0.0),
        }
        let n = output.len() / self.channels;
        self.mono.clear();
        dsp::downmix(&output[..n * self.channels], self.channels, &mut self.mono);
        self.mono48[0].clear();
        let _ = self.rate;
        self.rs.process(&[&self.mono], &mut self.mono48);
        echoref::push(&self.mono48[0]);
        Stats::bump(&self.stats.in_peak, dsp::peak(&self.mono));
        self.stats.frames.fetch_add(n as u64, Ordering::Relaxed);
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.reporter.take() {
            let _ = w.join();
        }
    }
}

/// What the audio engine locked: the microphone's filter or the speakers' tap.
pub enum Live {
    Mic(Box<Mic>),
    Speaker(Box<Tap>),
}

impl Live {
    /// Playback endpoint ids are `{0.0.0.…}`, capture ones `{0.0.1.…}`.
    pub fn start(rate: u32, channels: usize, max_frames: usize, endpoint_id: String) -> Live {
        let key = shared::endpoint_key(&endpoint_id);
        if endpoint_id.starts_with("{0.0.0.") {
            Live::Speaker(Box::new(Tap::start(rate, channels, key)))
        } else {
            Live::Mic(Box::new(Mic::start(rate, channels, max_frames, key)))
        }
    }

    pub fn channels(&self) -> usize {
        match self {
            Live::Mic(m) => m.channels(),
            Live::Speaker(t) => t.channels,
        }
    }

    pub fn latency_hns(&self) -> i64 {
        match self {
            Live::Mic(m) => m.latency_hns(),
            Live::Speaker(_) => 0,
        }
    }

    pub fn process(&mut self, input: Option<&[f32]>, output: &mut [f32], same_buffer: bool) {
        match self {
            Live::Mic(m) => m.process(input, output, same_buffer),
            Live::Speaker(t) => t.process(input, output, same_buffer),
        }
    }
}
