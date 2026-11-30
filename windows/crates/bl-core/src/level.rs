//! The Windows driver of the original level controller (`src/agc/`).
//!
//! The original runs the controller against PipeWire: `wpctl` reads and writes
//! the capture volume and an analyzer meters the microphone. Here the same
//! controller (`SourceController`, unchanged) is fed by whatever meters the
//! microphone and writes through an [`Actuator`]. Volumes are the original's
//! `wpctl` fractions, 0..=3 (100 % = 1.0), so ranges and calibrations mean the
//! same thing as on Linux.
//!
//! Two jobs, as in the original: [`Follower`] keeps the level inside the
//! range somebody drew ("Follow my voice"); [`Pass`] is the calibration
//! ("Adjust volume") that moves the volume until the voice reaches
//! `CALIBRATION_TARGET_DBFS`.

use super::control::{SourceController, volume_changed};
use crate::config::CALIBRATION_TARGET_DBFS;
use std::time::{Duration, Instant};

/// The microphone's volume knob and mute, as the original's `wpctl` shows them.
pub trait Actuator {
    /// Volume fraction (0..=3) and mute.
    fn read(&self) -> Result<(f32, bool), String>;
    fn write(&self, volume: f32) -> Result<(), String>;
}

const WRITE_INTERVAL: Duration = Duration::from_millis(200);
const SOURCE_POLL: Duration = Duration::from_secs(1);
/// A pass ends early once the volume has stopped moving for this long.
const SETTLED_FOR: Duration = Duration::from_millis(1500);
/// However settled it looks, a pass listens at least this long.
const MIN_LISTEN: Duration = Duration::from_secs(5);
/// Voiced audio a pass needs before it believes somebody spoke to it.
const HEARD_SPEECH_S: f64 = 0.5;
/// A pass still climbing when its time runs out gets this much longer.
const PASS_GRACE: Duration = Duration::from_secs(12);

/// The original's noise rule: a denoiser downstream means the raw floor never
/// reaches a listener, so it must not veto a boost.
pub fn noise_ceiling(metered_filtered: bool, noise_reduction_on: bool) -> Option<f64> {
    (!metered_filtered || !noise_reduction_on).then(|| f64::from(CALIBRATION_TARGET_DBFS) - crate::gain_policy::NOISE_MARGIN_DB)
}

/// Writes `requested` and acknowledges it only after a real readback.
fn write_owned(a: &dyn Actuator, c: &mut SourceController, requested: f32) -> Result<bool, String> {
    let (actual, muted) = a.read()?;
    if muted || actual == 0.0 {
        c.interrupt();
        return Ok(false);
    }
    if volume_changed(actual, c.applied_volume()) {
        c.external_volume_change(actual)?;
        return Ok(false);
    }
    a.write(requested)?;
    let (actual, muted) = a.read()?;
    if muted {
        return Err("source muted during write".into());
    }
    c.acknowledge_volume(requested, actual)?;
    Ok(true)
}

/// "Follow my voice": moves the volume only inside the drawn range.
pub struct Follower {
    c: SourceController,
    muted: bool,
    last_write: Option<Instant>,
    last_poll: Instant,
    enforce: bool,
}

impl Follower {
    pub fn new(a: &dyn Actuator, window: (f32, f32), noise_ceiling: Option<f64>) -> Result<Self, String> {
        let (volume, muted) = a.read()?;
        let mut c = SourceController::new(volume, f64::from(CALIBRATION_TARGET_DBFS), noise_ceiling)?;
        if !c.set_window(window.0, window.1) {
            return Err("range contains no writable nonzero volume".into());
        }
        Ok(Self { c, muted, last_write: None, last_poll: Instant::now(), enforce: true })
    }

    pub fn window(&self) -> Option<(f32, f32)> {
        self.c.window()
    }

    /// The range was redrawn: adopt it and pull the volume into it once.
    pub fn set_window(&mut self, low: f32, high: f32) -> bool {
        let old = self.c.window();
        let ok = self.c.set_window(low, high);
        self.enforce |= ok && self.c.window() != old;
        ok
    }

    pub fn set_noise_ceiling(&mut self, n: Option<f64>) {
        self.c.set_noise_ceiling(n);
    }

    /// Pause (nobody is using the microphone, or a calibration owns it).
    pub fn interrupt(&mut self) {
        self.c.interrupt();
    }

    /// One metering hop: `peak_db` is the microphone's peak since the last call.
    pub fn step(&mut self, a: &dyn Actuator, peak_db: f64, dt: f64, now: Instant) -> Result<(), String> {
        if now.duration_since(self.last_poll) >= SOURCE_POLL {
            self.last_poll = now;
            match a.read() {
                Ok((actual, muted)) => {
                    if muted != self.muted {
                        self.c.interrupt();
                    }
                    self.muted = muted;
                    if volume_changed(actual, self.c.applied_volume()) {
                        self.c.external_volume_change(actual)?;
                    }
                }
                Err(_) => self.c.interrupt(),
            }
        }
        if self.enforce {
            self.enforce = false;
            self.pull_into_window(a);
        }
        let step = self.c.observe(peak_db, dt.min(0.1), self.muted, true)?;
        let Some(requested) = step.requested_volume else { return Ok(()) };
        if self.last_write.is_some_and(|t| now.duration_since(t) < WRITE_INTERVAL) {
            return Ok(());
        }
        self.last_write = Some(now);
        if let Err(e) = write_owned(a, &mut self.c, requested) {
            // The actuator's fault, not the policy's: keep metering, stop moving.
            self.c.actuator_fault();
            log::warn!("level: actuator fault: {e}");
        }
        Ok(())
    }

    /// A volume left outside the drawn range goes back inside, once per range.
    fn pull_into_window(&mut self, a: &dyn Actuator) {
        let Some((low, high)) = self.c.window() else { return };
        let Ok((actual, muted)) = a.read() else { return };
        if muted || actual <= 0.0 || volume_changed(actual, self.c.applied_volume()) || (low..=high).contains(&actual) {
            return;
        }
        if write_owned(a, &mut self.c, actual.clamp(low, high)).is_err() {
            self.c.actuator_fault();
        }
    }
}

/// What a calibration pass found.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The volume it settled on (the entry volume when nobody spoke).
    pub volume: f32,
    pub speech_dbfs: Option<f64>,
    pub noise_dbfs: f64,
    /// False when the person never spoke: the one outcome a caller must not save.
    pub heard_speech: bool,
    /// The pass put the microphone back where it found it.
    pub volume_restored: bool,
}

/// "Adjust volume": a few seconds of deliberate speech.
pub struct Pass {
    c: SourceController,
    entry: f32,
    started: Instant,
    deadline: Instant,
    hard_deadline: Instant,
    voiced_s: f64,
    speech_dbfs: Option<f64>,
    noise_dbfs: f64,
    attempted_write: bool,
    expected: Option<f32>,
    last_write: Option<Instant>,
    last_poll: Instant,
    settled_since: Option<Instant>,
}

impl Pass {
    pub fn new(a: &dyn Actuator, seconds: f64, noise_ceiling: Option<f64>, now: Instant) -> Result<Self, String> {
        let (entry, muted) = a.read()?;
        if muted || entry == 0.0 {
            return Err("the microphone is muted or at zero volume".into());
        }
        let c = SourceController::for_calibration(entry, f64::from(CALIBRATION_TARGET_DBFS), noise_ceiling)?;
        let deadline = now + Duration::from_secs_f64(seconds);
        Ok(Self {
            c,
            entry,
            started: now,
            deadline,
            hard_deadline: deadline + PASS_GRACE,
            voiced_s: 0.0,
            speech_dbfs: None,
            noise_dbfs: -120.0,
            attempted_write: false,
            expected: Some(entry),
            last_write: None,
            last_poll: now,
            settled_since: None,
        })
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        now.duration_since(self.started)
    }

    /// One metering hop. `Ok(None)` while listening; the outcome when done.
    /// Every error leaves the volume where the pass found it, when it can.
    pub fn step(&mut self, a: &dyn Actuator, peak_db: f64, dt: f64, now: Instant) -> Result<Option<Outcome>, String> {
        match self.listen(a, peak_db, dt, now) {
            Ok(false) => Ok(None),
            Ok(true) => self.finish(a).map(Some),
            Err(e) => {
                let restored = self.restore(a);
                Err(match restored {
                    Ok(true) => format!("{e}; initial volume restored"),
                    Ok(false) => e,
                    Err(r) => format!("{e}; initial volume NOT restored: {r}"),
                })
            }
        }
    }

    /// Stops and puts the microphone back (the Cancel button).
    pub fn cancel(&mut self, a: &dyn Actuator) -> Result<bool, String> {
        self.restore(a)
    }

    /// Returns true when the pass is over.
    fn listen(&mut self, a: &dyn Actuator, peak_db: f64, dt: f64, now: Instant) -> Result<bool, String> {
        if now >= self.hard_deadline || (now >= self.deadline && self.voiced_s < HEARD_SPEECH_S) {
            return Ok(true);
        }
        if now.duration_since(self.last_poll) >= SOURCE_POLL {
            self.last_poll = now;
            self.confirm_unmoved(a)?;
        }
        let step = self.c.observe(peak_db, dt.min(0.1), false, true)?;
        self.noise_dbfs = step.features.noise_dbfs;
        let trusted = step.features.speech_probability >= 0.8
            && step.features.snr_db >= 10.0
            && matches!(step.decision.state, "tracking_speech" | "peak_safety");
        if trusted {
            self.voiced_s += dt.min(0.1);
            self.speech_dbfs = Some(step.features.speech_dbfs);
        }
        let wrote = self.apply(a, step.requested_volume, now)?;
        if wrote || !trusted || step.requested_volume.is_some() {
            self.settled_since = None;
        } else {
            self.settled_since.get_or_insert(now);
        }
        Ok(self.voiced_s >= HEARD_SPEECH_S
            && now.duration_since(self.started) >= MIN_LISTEN
            && self.settled_since.is_some_and(|at| now.duration_since(at) >= SETTLED_FOR))
    }

    fn confirm_unmoved(&mut self, a: &dyn Actuator) -> Result<(), String> {
        let (actual, muted) = a.read()?;
        if muted || self.expected.is_none_or(|v| volume_changed(actual, v)) {
            self.expected = None;
            return Err("microphone volume or mute changed outside calibration".into());
        }
        Ok(())
    }

    fn apply(&mut self, a: &dyn Actuator, requested: Option<f32>, now: Instant) -> Result<bool, String> {
        let Some(requested) = requested else { return Ok(false) };
        if self.last_write.is_some_and(|t| now.duration_since(t) < WRITE_INTERVAL) {
            return Ok(false);
        }
        // A write that errors or times out is never assumed not to have happened.
        self.attempted_write = true;
        self.expected = None;
        if !write_owned(a, &mut self.c, requested)? {
            return Err("external volume/mute change interrupted calibration".into());
        }
        self.expected = Some(self.c.applied_volume());
        self.last_write = Some(now);
        Ok(true)
    }

    fn finish(&mut self, a: &dyn Actuator) -> Result<Outcome, String> {
        // A late external change is not a calibration result.
        let (actual, muted) = a.read()?;
        if muted || self.expected.is_none_or(|v| volume_changed(actual, v)) {
            self.expected = None;
            return Err("microphone changed before calibration completed".into());
        }
        let heard_speech = self.voiced_s >= HEARD_SPEECH_S;
        let volume_restored = if !heard_speech && self.attempted_write { self.restore(a)? } else { false };
        Ok(Outcome {
            volume: if heard_speech { self.c.applied_volume() } else { self.entry },
            speech_dbfs: self.speech_dbfs,
            noise_dbfs: self.noise_dbfs,
            heard_speech,
            volume_restored,
        })
    }

    fn restore(&mut self, a: &dyn Actuator) -> Result<bool, String> {
        if !self.attempted_write {
            return Ok(false);
        }
        let expected = self.expected.ok_or("last applied volume is unknown; preserving external ownership")?;
        let (actual, muted) = a.read()?;
        if muted || volume_changed(actual, expected) {
            return Err("volume/mute changed outside calibration".into());
        }
        if !volume_changed(actual, self.entry) {
            return Ok(false);
        }
        a.write(self.entry)?;
        let (actual, muted) = a.read()?;
        if muted || volume_changed(actual, self.entry) {
            return Err("restoration readback did not confirm initial volume".into());
        }
        self.attempted_write = false;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A microphone: voice arrives `voice_db` under full scale at 100 %, and
    /// the knob adds `60·log10(volume)` dB, as `wpctl` does.
    struct Mic {
        volume: Cell<f32>,
    }
    impl Actuator for Mic {
        fn read(&self) -> Result<(f32, bool), String> {
            Ok((self.volume.get(), false))
        }
        fn write(&self, v: f32) -> Result<(), String> {
            self.volume.set((v * 100.0).round() / 100.0);
            Ok(())
        }
    }
    /// Two seconds of room noise, then speech whose level breathes by a few dB
    /// from syllable to syllable (what the extractor needs to believe it).
    fn peak(mic: &Mic, voice_db: f64, i: usize) -> f64 {
        let gain = 60.0 * f64::from(mic.volume.get()).log10();
        if i < 40 {
            return -95.0 + gain;
        }
        voice_db + [-6.0, -3.0, 0.0, -3.0][((i - 40) / 3) % 4] + gain
    }

    #[test]
    fn a_pass_lifts_a_weak_microphone_toward_the_target() {
        let mic = Mic { volume: Cell::new(0.5) };
        let t0 = Instant::now();
        let mut pass = Pass::new(&mic, 8.0, None, t0).unwrap();
        let mut out = None;
        for i in 0..600 {
            let now = t0 + Duration::from_millis(50 * i as u64);
            // Voice at -34 dBFS at 100 %: -12 needs +22 dB, so 233 %.
            if let Some(o) = pass.step(&mic, peak(&mic, -34.0, i), 0.05, now).unwrap() {
                out = Some(o);
                break;
            }
        }
        let o = out.expect("the pass ends");
        assert!(o.heard_speech);
        assert!(o.volume > 1.5, "{o:?}");
    }

    #[test]
    fn a_pass_that_hears_nobody_restores_the_volume() {
        let mic = Mic { volume: Cell::new(0.8) };
        let t0 = Instant::now();
        let mut pass = Pass::new(&mic, 6.0, None, t0).unwrap();
        for i in 0..400 {
            let now = t0 + Duration::from_millis(50 * i as u64);
            if let Some(o) = pass.step(&mic, -90.0, 0.05, now).unwrap() {
                assert!(!o.heard_speech);
                assert_eq!(mic.volume.get(), 0.8);
                return;
            }
        }
        panic!("the pass never ended");
    }

    #[test]
    fn the_follower_never_leaves_its_range() {
        let mic = Mic { volume: Cell::new(1.0) };
        let mut f = Follower::new(&mic, (0.9, 1.1), None).unwrap();
        let t0 = Instant::now();
        // A quiet voice that would want +20 dB.
        for i in 0..1200 {
            let now = t0 + Duration::from_millis(50 * i as u64);
            f.step(&mic, peak(&mic, -40.0, i), 0.05, now).unwrap();
            let v = mic.volume.get();
            assert!((0.9..=1.1).contains(&v), "{v} at {i}");
        }
        assert!(mic.volume.get() > 1.05, "it should have gone to the top: {}", mic.volume.get());
    }
}
