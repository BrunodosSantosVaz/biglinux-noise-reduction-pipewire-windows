//! The PipeWire builtin nodes the BigLinux graphs use, ported from
//! `spa/plugins/filter-graph/plugin_builtin.c`, `audio-dsp-c.c` and
//! `spa/plugins/audioconvert/biquad.c` (PipeWire 1.6.11). Same ports, same
//! ranges, same coefficient formulas and the same float/double precision.

use crate::plugin::{Dir, Plugin, PortInfo};
use crate::spa_json::Value;
use std::ptr;

const BIQUAD_DEFAULT_Q: f64 = 0.707106781186548;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BqType {
    None,
    Lowpass,
    Highpass,
    Bandpass,
    Lowshelf,
    Highshelf,
    Peaking,
    Notch,
    Allpass,
}

impl BqType {
    /// `bq_type_from_name`.
    pub fn from_name(name: &str) -> Self {
        match name {
            "bq_lowpass" => Self::Lowpass,
            "bq_highpass" => Self::Highpass,
            "bq_bandpass" => Self::Bandpass,
            "bq_lowshelf" => Self::Lowshelf,
            "bq_highshelf" => Self::Highshelf,
            "bq_peaking" => Self::Peaking,
            "bq_notch" => Self::Notch,
            "bq_allpass" => Self::Allpass,
            _ => Self::None,
        }
    }
}

/// `struct biquad`.
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    pub ty: BqType,
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
    x1: f32,
    x2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        let mut bq = Self {
            ty: BqType::None,
            b0: 0.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            x1: 0.0,
            x2: 0.0,
        };
        bq.set(BqType::None, 0.0, 0.0, 0.0);
        bq
    }
}

impl Biquad {
    fn set_coefficient(&mut self, b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) {
        let a0_inv = 1.0 / a0;
        self.b0 = (b0 * a0_inv) as f32;
        self.b1 = (b1 * a0_inv) as f32;
        self.b2 = (b2 * a0_inv) as f32;
        self.a1 = (a1 * a0_inv) as f32;
        self.a2 = (a2 * a0_inv) as f32;
    }

    /// `biquad_set`: `freq` is a fraction of Nyquist.
    pub fn set(&mut self, ty: BqType, freq: f64, q: f64, gain: f64) {
        self.ty = ty;
        self.x1 = 0.0;
        self.x2 = 0.0;
        match ty {
            BqType::Lowpass => self.lowpass(freq, q),
            BqType::Highpass => self.highpass(freq, q),
            BqType::Bandpass => self.bandpass(freq, q),
            BqType::Lowshelf => self.lowshelf(freq, q, gain),
            BqType::Highshelf => self.highshelf(freq, q, gain),
            BqType::Peaking => self.peaking(freq, q, gain),
            BqType::Notch => self.notch(freq, q),
            BqType::Allpass => self.allpass(freq, q),
            BqType::None => self.set_coefficient(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        }
    }

    fn lowpass(&mut self, cutoff: f64, mut q: f64) {
        let cutoff = cutoff.clamp(0.0, 1.0);
        if cutoff == 1.0 || cutoff == 0.0 {
            self.set_coefficient(cutoff, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            q = BIQUAD_DEFAULT_Q;
        }
        let w0 = std::f64::consts::PI * cutoff;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        let b0 = (1.0 - k) / 2.0;
        let b1 = 1.0 - k;
        let b2 = (1.0 - k) / 2.0;
        self.set_coefficient(b0, b1, b2, 1.0 + alpha, -2.0 * k, 1.0 - alpha);
    }

    fn highpass(&mut self, cutoff: f64, mut q: f64) {
        let cutoff = cutoff.clamp(0.0, 1.0);
        if cutoff == 1.0 || cutoff == 0.0 {
            self.set_coefficient(1.0 - cutoff, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            q = BIQUAD_DEFAULT_Q;
        }
        let w0 = std::f64::consts::PI * cutoff;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        let b0 = (1.0 + k) / 2.0;
        let b1 = -(1.0 + k);
        let b2 = (1.0 + k) / 2.0;
        self.set_coefficient(b0, b1, b2, 1.0 + alpha, -2.0 * k, 1.0 - alpha);
    }

    fn bandpass(&mut self, frequency: f64, q: f64) {
        let frequency = frequency.max(0.0);
        let q = q.max(0.0);
        if frequency <= 0.0 || frequency >= 1.0 {
            self.set_coefficient(0.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            self.set_coefficient(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        let w0 = std::f64::consts::PI * frequency;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        self.set_coefficient(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * k, 1.0 - alpha);
    }

    fn lowshelf(&mut self, frequency: f64, mut q: f64, db_gain: f64) {
        let frequency = frequency.clamp(0.0, 1.0);
        let a = 10.0f64.powf(db_gain / 40.0);
        if frequency == 1.0 {
            self.set_coefficient(a * a, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if frequency <= 0.0 {
            self.set_coefficient(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            q = BIQUAD_DEFAULT_Q;
        }
        let w0 = std::f64::consts::PI * frequency;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        let k2 = 2.0 * a.sqrt() * alpha;
        let a_plus_one = a + 1.0;
        let a_minus_one = a - 1.0;
        let b0 = a * (a_plus_one - a_minus_one * k + k2);
        let b1 = 2.0 * a * (a_minus_one - a_plus_one * k);
        let b2 = a * (a_plus_one - a_minus_one * k - k2);
        let a0 = a_plus_one + a_minus_one * k + k2;
        let a1 = -2.0 * (a_minus_one + a_plus_one * k);
        let a2 = a_plus_one + a_minus_one * k - k2;
        self.set_coefficient(b0, b1, b2, a0, a1, a2);
    }

    fn highshelf(&mut self, frequency: f64, mut q: f64, db_gain: f64) {
        let frequency = frequency.clamp(0.0, 1.0);
        let a = 10.0f64.powf(db_gain / 40.0);
        if frequency == 1.0 {
            self.set_coefficient(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if frequency <= 0.0 {
            self.set_coefficient(a * a, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            q = BIQUAD_DEFAULT_Q;
        }
        let w0 = std::f64::consts::PI * frequency;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        let k2 = 2.0 * a.sqrt() * alpha;
        let a_plus_one = a + 1.0;
        let a_minus_one = a - 1.0;
        let b0 = a * (a_plus_one + a_minus_one * k + k2);
        let b1 = -2.0 * a * (a_minus_one + a_plus_one * k);
        let b2 = a * (a_plus_one + a_minus_one * k - k2);
        let a0 = a_plus_one - a_minus_one * k + k2;
        let a1 = 2.0 * (a_minus_one - a_plus_one * k);
        let a2 = a_plus_one - a_minus_one * k - k2;
        self.set_coefficient(b0, b1, b2, a0, a1, a2);
    }

    fn peaking(&mut self, frequency: f64, q: f64, db_gain: f64) {
        let frequency = frequency.clamp(0.0, 1.0);
        let q = q.max(0.0);
        let a = 10.0f64.powf(db_gain / 40.0);
        if frequency <= 0.0 || frequency >= 1.0 {
            self.set_coefficient(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            self.set_coefficient(a * a, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        let w0 = std::f64::consts::PI * frequency;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        self.set_coefficient(
            1.0 + alpha * a,
            -2.0 * k,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * k,
            1.0 - alpha / a,
        );
    }

    fn notch(&mut self, frequency: f64, q: f64) {
        let frequency = frequency.clamp(0.0, 1.0);
        let q = q.max(0.0);
        if frequency <= 0.0 || frequency >= 1.0 {
            self.set_coefficient(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            self.set_coefficient(0.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        let w0 = std::f64::consts::PI * frequency;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        self.set_coefficient(1.0, -2.0 * k, 1.0, 1.0 + alpha, -2.0 * k, 1.0 - alpha);
    }

    fn allpass(&mut self, frequency: f64, q: f64) {
        let frequency = frequency.clamp(0.0, 1.0);
        let q = q.max(0.0);
        if frequency <= 0.0 || frequency >= 1.0 {
            self.set_coefficient(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        if q <= 0.0 {
            self.set_coefficient(-1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            return;
        }
        let w0 = std::f64::consts::PI * frequency;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        self.set_coefficient(
            1.0 - alpha,
            -2.0 * k,
            1.0 + alpha,
            1.0 + alpha,
            -2.0 * k,
            1.0 - alpha,
        );
    }

    /// [`Biquad::run`] with the output buffer as its own input (each sample is
    /// read before it is written, so this is the same arithmetic).
    pub fn run_in_place(&mut self, buf: &mut [f32]) {
        if self.ty == BqType::None {
            return;
        }
        let (b0, b1, b2, a1, a2) = (self.b0, self.b1, self.b2, self.a1, self.a2);
        let (mut x1, mut x2) = (self.x1, self.x2);
        for v in buf.iter_mut() {
            let x = *v;
            let y = b0 * x + x1;
            x1 = b1 * x - a1 * y + x2;
            x2 = b2 * x - a2 * y;
            *v = y;
        }
        let f = |v: f32| if v.is_normal() { v } else { 0.0 };
        self.x1 = f(x1);
        self.x2 = f(x2);
    }

    /// `biquad_run_c`: transposed direct form II in f32, denormal-flushed state.
    pub fn run(&mut self, out: &mut [f32], input: &[f32]) {
        if self.ty == BqType::None {
            out.copy_from_slice(input);
            return;
        }
        let (b0, b1, b2, a1, a2) = (self.b0, self.b1, self.b2, self.a1, self.a2);
        let (mut x1, mut x2) = (self.x1, self.x2);
        for (o, &x) in out.iter_mut().zip(input) {
            let y = b0 * x + x1;
            x1 = b1 * x - a1 * y + x2;
            x2 = b2 * x - a2 * y;
            *o = y;
        }
        let f = |v: f32| if v.is_normal() { v } else { 0.0 };
        self.x1 = f(x1);
        self.x2 = f(x2);
    }
}

/// Port storage shared by the builtins: a pointer per port, as in `struct builtin`.
struct Ports {
    info: Vec<PortInfo>,
    ptr: Vec<*mut f32>,
}

// SAFETY: the pointers are owned by the graph that owns this node and are only
// dereferenced from `run`, on the thread that runs the graph.
unsafe impl Send for Ports {}

impl Ports {
    fn new(info: Vec<PortInfo>) -> Self {
        let n = info.len();
        Self {
            info,
            ptr: vec![ptr::null_mut(); n],
        }
    }
    fn ctl(&self, i: usize) -> f32 {
        let p = self.ptr[i];
        if p.is_null() {
            self.info[i].def
        } else {
            // SAFETY: a connected control port points at one live f32.
            unsafe { *p }
        }
    }
    /// # Safety
    /// The port must be connected to at least `n` samples.
    unsafe fn audio_in(&self, i: usize, n: usize) -> Option<&[f32]> {
        let p = self.ptr[i];
        // SAFETY: per the contract above.
        (!p.is_null()).then(|| unsafe { std::slice::from_raw_parts(p, n) })
    }
    /// # Safety
    /// The port must be connected to at least `n` samples, not aliased by an input.
    #[allow(clippy::mut_from_ref)]
    unsafe fn audio_out(&self, i: usize, n: usize) -> Option<&mut [f32]> {
        let p = self.ptr[i];
        // SAFETY: per the contract above.
        (!p.is_null()).then(|| unsafe { std::slice::from_raw_parts_mut(p, n) })
    }
}

fn out(name: &str) -> PortInfo {
    PortInfo::audio(name, Dir::Out)
}
fn inp(name: &str) -> PortInfo {
    PortInfo::audio(name, Dir::In)
}
fn ctl(name: &str, def: f32, min: f32, max: f32) -> PortInfo {
    PortInfo::control(name, Dir::In, def, min, max)
}

/// `copy`.
pub struct Copy(Ports);
impl Copy {
    pub fn new() -> Self {
        Self(Ports::new(vec![out("Out"), inp("In")]))
    }
}
impl Plugin for Copy {
    fn ports(&self) -> &[PortInfo] {
        &self.0.info
    }
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32) {
        self.0.ptr[port] = data;
    }
    fn run(&mut self, n: usize) {
        // SAFETY: the graph connects every audio port to `n` samples.
        unsafe {
            if let (Some(o), Some(i)) = (self.0.audio_out(0, n), self.0.audio_in(1, n)) {
                o.copy_from_slice(i);
            }
        }
    }
}

/// `mixer`: up to 8 inputs with a gain each.
pub struct Mixer(Ports);
impl Mixer {
    pub fn new() -> Self {
        let mut p = vec![out("Out")];
        for i in 1..=8 {
            p.push(inp(&format!("In {i}")));
        }
        for i in 1..=8 {
            p.push(ctl(&format!("Gain {i}"), 1.0, -10.0, 10.0));
        }
        Self(Ports::new(p))
    }
}
impl Plugin for Mixer {
    fn ports(&self) -> &[PortInfo] {
        &self.0.info
    }
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32) {
        self.0.ptr[port] = data;
    }
    fn run(&mut self, n: usize) {
        // SAFETY: the graph connects every audio port to `n` samples.
        let Some(o) = (unsafe { self.0.audio_out(0, n) }) else {
            return;
        };
        o.fill(0.0);
        for i in 0..8 {
            let gain = self.0.ctl(9 + i);
            // SAFETY: as above.
            let Some(src) = (unsafe { self.0.audio_in(1 + i, n) }) else {
                continue;
            };
            if gain == 0.0 {
                continue;
            }
            for (d, s) in o.iter_mut().zip(src) {
                *d += s * gain;
            }
        }
    }
}

/// `linear`: out = in * Mult + Add.
pub struct Linear(Ports);
impl Linear {
    pub fn new() -> Self {
        Self(Ports::new(vec![
            out("Out"),
            inp("In"),
            PortInfo::control("Notify", Dir::Out, 0.0, 0.0, 0.0),
            ctl("Control", 0.0, 0.0, 0.0),
            ctl("Mult", 1.0, -10.0, 10.0),
            ctl("Add", 0.0, -10.0, 10.0),
        ]))
    }
}
impl Plugin for Linear {
    fn ports(&self) -> &[PortInfo] {
        &self.0.info
    }
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32) {
        self.0.ptr[port] = data;
    }
    fn run(&mut self, n: usize) {
        let (mult, add) = (self.0.ctl(4), self.0.ctl(5));
        // SAFETY: the graph connects every audio port to `n` samples.
        unsafe {
            if let (Some(o), Some(i)) = (self.0.audio_out(0, n), self.0.audio_in(1, n)) {
                for (d, s) in o.iter_mut().zip(i) {
                    *d = s * mult + add;
                }
            }
        }
    }
}

/// `clamp`.
pub struct Clamp(Ports);
impl Clamp {
    pub fn new() -> Self {
        Self(Ports::new(vec![
            out("Out"),
            inp("In"),
            PortInfo::control("Notify", Dir::Out, 0.0, 0.0, 0.0),
            ctl("Control", 0.0, 0.0, 0.0),
            ctl("Min", 0.0, -100.0, 100.0),
            ctl("Max", 1.0, -100.0, 100.0),
        ]))
    }
}
impl Plugin for Clamp {
    fn ports(&self) -> &[PortInfo] {
        &self.0.info
    }
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32) {
        self.0.ptr[port] = data;
    }
    fn run(&mut self, n: usize) {
        let (min, max) = (self.0.ctl(4), self.0.ctl(5));
        // SAFETY: the graph connects every audio port to `n` samples.
        unsafe {
            if let (Some(o), Some(i)) = (self.0.audio_out(0, n), self.0.audio_in(1, n)) {
                for (d, s) in o.iter_mut().zip(i) {
                    // SPA_CLAMPF: fminf(fmaxf(v, min), max).
                    *d = s.max(min).min(max);
                }
            }
        }
    }
}

/// `bq_*`: one biquad whose Freq/Q/Gain are live controls.
pub struct Bq {
    p: Ports,
    ty: BqType,
    rate: u32,
    bq: Biquad,
    freq: f32,
    q: f32,
    gain: f32,
}
impl Bq {
    pub fn new(ty: BqType, rate: u32) -> Self {
        Self {
            p: Ports::new(vec![
                out("Out"),
                inp("In"),
                ctl("Freq", 0.0, 0.0, 1.0).rate_scaled(),
                ctl("Q", 0.0, 0.0, 10.0),
                ctl("Gain", 0.0, -120.0, 20.0),
                ctl("b0", 1.0, -10.0, 10.0),
                ctl("b1", 0.0, -10.0, 10.0),
                ctl("b2", 0.0, -10.0, 10.0),
                ctl("a0", 1.0, -10.0, 10.0),
                ctl("a1", 0.0, -10.0, 10.0),
                ctl("a2", 0.0, -10.0, 10.0),
            ]),
            ty,
            rate,
            bq: Biquad::default(),
            freq: f32::NAN,
            q: f32::NAN,
            gain: f32::NAN,
        }
    }
    fn update(&mut self) {
        let (freq, q, gain) = (self.p.ctl(2), self.p.ctl(3), self.p.ctl(4));
        self.freq = freq;
        self.q = q;
        self.gain = gain;
        self.bq.set(
            self.ty,
            f64::from(freq * 2.0 / self.rate as f32),
            f64::from(q),
            f64::from(gain),
        );
    }
}
impl Plugin for Bq {
    fn ports(&self) -> &[PortInfo] {
        &self.p.info
    }
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32) {
        self.p.ptr[port] = data;
    }
    fn activate(&mut self) {
        self.update();
    }
    fn run(&mut self, n: usize) {
        let (freq, q, gain) = (self.p.ctl(2), self.p.ctl(3), self.p.ctl(4));
        if self.freq != freq || self.q != q || self.gain != gain {
            self.update();
        }
        // SAFETY: the graph connects every audio port to `n` samples.
        unsafe {
            if let (Some(o), Some(i)) = (self.p.audio_out(0, n), self.p.audio_in(1, n)) {
                self.bq.run(o, i);
            }
        }
    }
}

const PARAM_EQ_MAX: usize = 64;

/// `param_eq`: up to 64 biquads per channel from a `config.filters` list,
/// 8 channels ("In 1".."In 8" → "Out 1".."Out 8").
pub struct ParamEq {
    p: Ports,
    bq: Vec<Vec<Biquad>>,
}
impl ParamEq {
    pub fn new(config: Option<&Value>, rate: u32) -> Result<Self, String> {
        let mut info = Vec::new();
        for i in 1..=8 {
            info.push(inp(&format!("In {i}")));
        }
        for i in 1..=8 {
            info.push(out(&format!("Out {i}")));
        }
        let config = config.ok_or("param_eq: requires a config section")?;
        let mut chans: Vec<Option<Vec<Biquad>>> = vec![None; 8];
        let mut first: Option<Vec<Biquad>> = None;
        for (key, val) in config.as_object().ok_or("param_eq: config must be an object")? {
            let idx = if key == "filters" {
                1
            } else if let Some(n) = key.strip_prefix("filters") {
                n.parse::<usize>().map_err(|_| format!("param_eq: bad key {key}"))?
            } else {
                continue; // filename/ignored keys: not used by BigLinux
            };
            let list = parse_filters(val, rate)?;
            if first.is_none() {
                first = Some(list.clone());
            }
            chans[idx.clamp(1, 8) - 1] = Some(list);
        }
        // Channels without their own list copy channel 1's, as upstream does.
        let base = chans[0].clone().or(first).unwrap_or_default();
        let bq = chans.into_iter().map(|c| c.unwrap_or_else(|| base.clone())).collect();
        Ok(Self {
            p: Ports::new(info),
            bq,
        })
    }
}

fn parse_filters(v: &Value, rate: u32) -> Result<Vec<Biquad>, String> {
    let mut out = Vec::new();
    for f in v.as_array().ok_or("param_eq: filters require an array")? {
        let mut ty = BqType::None;
        let (mut freq, mut gain, mut q) = (0.0f32, 0.0f32, 1.0f32);
        for (k, val) in f.as_object().ok_or("param_eq: filter must be an object")? {
            match k.as_str() {
                "type" => ty = BqType::from_name(val.as_str().unwrap_or("")),
                "freq" => freq = val.as_f32().ok_or("param_eq: freq requires a number")?,
                "q" => q = val.as_f32().ok_or("param_eq: q requires a number")?,
                "gain" => gain = val.as_f32().ok_or("param_eq: gain requires a float")?,
                _ => {}
            }
        }
        if out.len() >= PARAM_EQ_MAX {
            break;
        }
        let mut bq = Biquad::default();
        bq.set(
            ty,
            f64::from(freq * 2.0 / rate as f32),
            f64::from(q),
            f64::from(gain),
        );
        out.push(bq);
    }
    Ok(out)
}

impl Plugin for ParamEq {
    fn ports(&self) -> &[PortInfo] {
        &self.p.info
    }
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32) {
        self.p.ptr[port] = data;
    }
    fn run(&mut self, n: usize) {
        for ch in 0..8 {
            // SAFETY: the graph connects every audio port to `n` samples.
            let (i, o) = unsafe { (self.p.audio_in(ch, n), self.p.audio_out(8 + ch, n)) };
            let (Some(i), Some(o)) = (i, o) else {
                continue;
            };
            let chain = &mut self.bq[ch];
            if chain.is_empty() {
                o.copy_from_slice(i);
                continue;
            }
            chain[0].run(o, i);
            for bq in &mut chain[1..] {
                // In place, as dsp_biquad_run does for the later stages.
                bq.run_in_place(o);
            }
        }
    }
}

/// A builtin by label, or `None` if PipeWire has it but this port does not.
pub fn make(label: &str, config: Option<&Value>, rate: u32) -> Option<Result<Box<dyn Plugin>, String>> {
    let p: Box<dyn Plugin> = match label {
        "copy" => Box::new(Copy::new()),
        "mixer" => Box::new(Mixer::new()),
        "linear" => Box::new(Linear::new()),
        "clamp" => Box::new(Clamp::new()),
        "param_eq" => {
            return Some(ParamEq::new(config, rate).map(|p| Box::new(p) as Box<dyn Plugin>));
        }
        l if l.starts_with("bq_") => Box::new(Bq::new(BqType::from_name(l), rate)),
        _ => return None,
    };
    Some(Ok(p))
}
