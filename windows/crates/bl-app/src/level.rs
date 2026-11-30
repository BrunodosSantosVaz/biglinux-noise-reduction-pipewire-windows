//! The microphone volume, as in the original: a knob from 0 to 300 %, a
//! calibration ("Adjust volume") and "Follow my voice" inside a range.
//!
//! The controller is the original's (`bl_core::level`). This file is the
//! Windows side: a thread that meters the microphone, and the actuator, which
//! is Windows' capture volume for what the hardware can do and a digital gain
//! (in the APO or the cable path) for the rest.

use bl_core::level::{Actuator, Follower, Outcome, Pass};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::engine::Meters;

/// What the thread is told.
pub enum Cmd {
    /// The microphone, the range to follow and whether the noise reduction runs.
    Setup { endpoint: Option<String>, window: Option<(f32, f32)>, noise_reduction: bool },
    /// The knob, as a fraction (1.0 = 100 %).
    SetVolume(f32),
    Calibrate,
    Cancel,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// A microphone whose volume can be driven.
    pub available: bool,
    pub volume: Option<f32>,
    /// Seconds into a calibration, and how long it listens at least.
    pub calibrating: Option<f32>,
    /// The last calibration: what it found, or why it could not.
    pub result: Option<Result<Outcome, String>>,
}

/// What the app and the thread share.
pub struct Level {
    tx: mpsc::Sender<Cmd>,
    pub state: Arc<Mutex<State>>,
    digital: Arc<AtomicU32>,
}

/// The seconds a calibration listens, as the original's page.
pub const CALIBRATION_SECS: f64 = 8.0;

impl Level {
    pub fn start(meters: Arc<Meters>, digital_db: f32) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(State::default()));
        let digital = Arc::new(AtomicU32::new(digital_db.to_bits()));
        let (s, d) = (state.clone(), digital.clone());
        std::thread::Builder::new()
            .name("filtrar-ruidos-level".into())
            .spawn(move || run(rx, meters, s, d))
            .expect("spawn level thread");
        Self { tx, state, digital }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// The digital gain the controller wants (dB).
    pub fn digital_db(&self) -> f32 {
        f32::from_bits(self.digital.load(Ordering::Relaxed))
    }
}

fn run(rx: mpsc::Receiver<Cmd>, meters: Arc<Meters>, state: Arc<Mutex<State>>, digital: Arc<AtomicU32>) {
    let mut endpoint: Option<String> = None;
    let mut window: Option<(f32, f32)> = None;
    let mut nr = true;
    let mut act: Option<Box<dyn Actuator>> = None;
    let mut follower: Option<Follower> = None;
    let mut pass: Option<Pass> = None;
    let mut last = Instant::now();
    let mut last_poll = Instant::now() - Duration::from_secs(5);
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f64();
        last = now;
        let mut rebuild = false;
        while let Ok(c) = rx.try_recv() {
            match c {
                Cmd::Setup { endpoint: e, window: w, noise_reduction } => {
                    rebuild |= e != endpoint;
                    if w != window {
                        match (follower.as_mut(), w) {
                            (Some(f), Some((lo, hi))) => rebuild |= !f.set_window(lo, hi),
                            _ => rebuild = true,
                        }
                    }
                    if noise_reduction != nr {
                        if let Some(f) = follower.as_mut() {
                            f.set_noise_ceiling(bl_core::level::noise_ceiling(true, noise_reduction));
                        }
                    }
                    (endpoint, window, nr) = (e, w, noise_reduction);
                }
                Cmd::SetVolume(v) => {
                    if let Some(a) = act.as_deref() {
                        let _ = a.write(v);
                    }
                }
                Cmd::Calibrate => {
                    if let (Some(a), None) = (act.as_deref(), pass.as_ref()) {
                        let ceiling = bl_core::level::noise_ceiling(true, nr);
                        match Pass::new(a, CALIBRATION_SECS, ceiling, now) {
                            Ok(p) => {
                                pass = Some(p);
                                follower = None;
                                if let Ok(mut s) = state.lock() {
                                    s.result = None;
                                }
                            }
                            Err(e) => set_result(&state, Err(e)),
                        }
                    }
                }
                Cmd::Cancel => {
                    if let (Some(a), Some(mut p)) = (act.as_deref(), pass.take()) {
                        let _ = p.cancel(a);
                        set_result(&state, Err("cancelled".into()));
                    }
                }
            }
        }
        if rebuild || act.is_none() && endpoint.is_some() && now.duration_since(last_poll) > Duration::from_secs(3) {
            last_poll = now;
            follower = None;
            act = endpoint.as_deref().and_then(|id| open(id, digital.clone()));
        }
        let peak = f64::from(20.0 * meters.level_peak().max(1e-5).log10());
        let Some(a) = act.as_deref() else {
            if let Ok(mut s) = state.lock() {
                s.available = false;
                s.volume = None;
            }
            continue;
        };
        if let Some(p) = pass.as_mut() {
            let secs = p.elapsed(now).as_secs_f32();
            if let Ok(mut s) = state.lock() {
                s.calibrating = Some(secs);
            }
            match p.step(a, peak, dt, now) {
                Ok(None) => {}
                Ok(Some(o)) => {
                    pass = None;
                    set_result(&state, Ok(o));
                }
                Err(e) => {
                    pass = None;
                    set_result(&state, Err(e));
                }
            }
            continue;
        }
        if let Ok(mut s) = state.lock() {
            s.calibrating = None;
            s.available = true;
        }
        if follower.is_none()
            && let Some((lo, hi)) = window
        {
            follower = Follower::new(a, (lo, hi), bl_core::level::noise_ceiling(true, nr)).ok();
        }
        if window.is_none() {
            follower = None;
        }
        if let Some(f) = follower.as_mut()
            && let Err(e) = f.step(a, peak, dt, now)
        {
            log::warn!("level: {e}");
            follower = None;
        }
        if now.duration_since(last_poll) >= Duration::from_millis(500) {
            last_poll = now;
            if let Ok((v, _)) = a.read()
                && let Ok(mut s) = state.lock()
            {
                s.volume = Some(v);
            }
        }
    }
}

fn set_result(state: &Mutex<State>, r: Result<Outcome, String>) {
    if let Ok(mut s) = state.lock() {
        s.calibrating = None;
        s.result = Some(r);
    }
}

#[cfg(windows)]
fn open(id: &str, digital: Arc<AtomicU32>) -> Option<Box<dyn Actuator>> {
    win::EndpointVolume::open(id, digital).map(|v| Box::new(v) as Box<dyn Actuator>)
}

#[cfg(not(windows))]
fn open(_id: &str, _digital: Arc<AtomicU32>) -> Option<Box<dyn Actuator>> {
    None
}

/// The wpctl scale: 100 % = 0 dB, and 60·log10 of the fraction, as the original.
fn frac_to_db(v: f32) -> f32 {
    60.0 * v.max(1e-4).log10()
}

fn db_to_frac(db: f32) -> f32 {
    10f32.powf(db / 60.0).clamp(0.0, 3.0)
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::cell::Cell;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::core::PCWSTR;

    /// Windows' capture volume (dB, in the hardware's own range) plus the
    /// digital gain that makes up what the hardware cannot.
    pub struct EndpointVolume {
        vol: IAudioEndpointVolume,
        min_db: f32,
        max_db: f32,
        digital: Arc<AtomicU32>,
        // Written by this thread only.
        last_digital: Cell<f32>,
    }

    impl EndpointVolume {
        pub fn open(id: &str, digital: Arc<AtomicU32>) -> Option<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
                let dev = en.GetDevice(PCWSTR(wide.as_ptr())).ok()?;
                let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
                let (mut lo, mut hi, mut inc) = (0.0f32, 0.0f32, 0.0f32);
                vol.GetVolumeRange(&mut lo, &mut hi, &mut inc).ok()?;
                let d = f32::from_bits(digital.load(Ordering::Relaxed));
                Some(Self { vol, min_db: lo, max_db: hi, digital, last_digital: Cell::new(d) })
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// On a real Windows machine: the default microphone's volume reads
        /// back on the original's scale, and writing the same value keeps it.
        /// The hardware level is put back exactly as it was.
        #[test]
        fn reads_and_rewrites_the_default_microphone() {
            let Some(ep) = crate::apo::health(None, Instant::now()).0 else {
                eprintln!("no microphone on this machine: skipped");
                return;
            };
            let digital = Arc::new(AtomicU32::new(0f32.to_bits()));
            let v = EndpointVolume::open(&ep.id, digital).expect("open the endpoint volume");
            let before = unsafe { v.vol.GetMasterVolumeLevel().unwrap() };
            let (frac, muted) = v.read().unwrap();
            eprintln!("{}: hardware {before} dB in {}..{} dB, {:.0}% muted={muted}", ep.name, v.min_db, v.max_db, frac * 100.0);
            assert!((0.0..=3.0).contains(&frac));
            v.write(frac).unwrap();
            let (again, _) = v.read().unwrap();
            assert!((again - frac).abs() <= 0.02, "{frac} -> {again}");
            unsafe { v.vol.SetMasterVolumeLevel(before, std::ptr::null()).unwrap() };
            let after = unsafe { v.vol.GetMasterVolumeLevel().unwrap() };
            assert!((after - before).abs() < 0.01);
        }
    }

    #[cfg(test)]
    mod live {
        use super::*;

        /// The whole chain on the real microphone: the original's calibration
        /// pass, run by the level thread against a simulated weak voice, moves
        /// Windows' capture volume and the digital gain; then everything is put
        /// back. Takes about 15 seconds.
        /// The simulated voice: room noise first, then speech, as the hardware
        /// and the digital gain currently have it.
        fn feed(meters: &Meters, probe: &EndpointVolume, lvl: &Level, i: usize) {
            let hw = unsafe { probe.vol.GetMasterVolumeLevel().unwrap() };
            let total_db = hw + lvl.digital_db();
            let level_db = if i < 40 { -95.0 } else { -34.0 + [-6.0, -3.0, 0.0, -3.0][((i - 40) / 3) % 4] } + total_db;
            meters.feed_level(10f32.powf(level_db / 20.0));
        }

        fn run(window: Option<(f32, f32)>, follow_secs: usize) -> Result<Outcome, String> {
            let Some(ep) = crate::apo::health(None, Instant::now()).0 else {
                eprintln!("no microphone on this machine: skipped");
                return Err("skipped".into());
            };
            let probe = EndpointVolume::open(&ep.id, Arc::new(AtomicU32::new(0f32.to_bits()))).unwrap();
            let hw0 = unsafe { probe.vol.GetMasterVolumeLevel().unwrap() };
            let meters = Arc::new(Meters::default());
            let lvl = Level::start(meters.clone(), 0.0);
            lvl.send(Cmd::Setup { endpoint: Some(ep.id.clone()), window, noise_reduction: true });
            let mut i = 0usize;
            // Follow my voice runs for a while before the calibration starts.
            for _ in 0..follow_secs * 20 {
                std::thread::sleep(Duration::from_millis(50));
                i += 1;
                feed(&meters, &probe, &lvl, i);
            }
            assert!(lvl.state().available, "the level thread could not open the microphone");
            lvl.send(Cmd::Calibrate);
            i = 0;
            let t0 = Instant::now();
            let result = loop {
                std::thread::sleep(Duration::from_millis(50));
                i += 1;
                feed(&meters, &probe, &lvl, i);
                if let Some(r) = lvl.state().result {
                    break r;
                }
                assert!(t0.elapsed() < Duration::from_secs(40), "the calibration never ended");
            };
            let digital = lvl.digital_db();
            unsafe { probe.vol.SetMasterVolumeLevel(hw0, std::ptr::null()).unwrap() };
            eprintln!("window {window:?}: {result:?}; digital {digital} dB; hardware was {hw0} dB");
            result
        }

        /// The calibration on the real microphone moves the capture volume and
        /// the digital gain, and everything is put back afterwards.
        #[test]
        fn calibration_drives_the_real_microphone_and_puts_it_back() {
            let Ok(o) = run(None, 1) else { return };
            assert!(o.heard_speech && o.volume > 1.5, "{o:?}");
        }

        /// The same while "Follow my voice" runs with limits (the user's report).
        #[test]
        fn calibration_works_while_following_the_voice() {
            let Ok(o) = run(Some((0.85, 1.15)), 8) else { return };
            assert!(o.heard_speech, "{o:?}");
        }
    }

    impl Actuator for EndpointVolume {
        fn read(&self) -> Result<(f32, bool), String> {
            unsafe {
                let hw = self.vol.GetMasterVolumeLevel().map_err(|e| e.to_string())?;
                let muted = self.vol.GetMute().map_err(|e| e.to_string())?.as_bool();
                let total = hw + f32::from_bits(self.digital.load(Ordering::Relaxed));
                // Two decimals, as `wpctl get-volume` prints.
                Ok(((db_to_frac(total) * 100.0).round() / 100.0, muted))
            }
        }

        fn write(&self, v: f32) -> Result<(), String> {
            let want = frac_to_db(v);
            let hw = want.clamp(self.min_db, self.max_db);
            unsafe {
                self.vol.SetMasterVolumeLevel(hw, std::ptr::null()).map_err(|e| e.to_string())?;
                // What the hardware really took (it moves in steps): the
                // digital gain covers the difference.
                let got = self.vol.GetMasterVolumeLevel().map_err(|e| e.to_string())?;
                let digital = (want - got).clamp(-60.0, 60.0);
                self.last_digital.set(digital);
                self.digital.store(digital.to_bits(), Ordering::Relaxed);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_the_originals() {
        assert!((frac_to_db(1.0)).abs() < 1e-6);
        assert!((frac_to_db(3.0) - 28.627).abs() < 0.01);
        assert!((db_to_frac(28.627) - 3.0).abs() < 0.01);
        assert_eq!(db_to_frac(100.0), 3.0);
    }
}
