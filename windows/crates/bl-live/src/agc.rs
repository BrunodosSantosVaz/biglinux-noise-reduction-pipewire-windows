//! The digital part of the microphone volume.
//!
//! The original's level controller (`bl_core::level`) moves PipeWire's capture
//! volume, 0..300 %. Windows' own capture volume is a hardware range of a few
//! tens of dB that does not reach 300 %, so what the hardware cannot do is made
//! up here, after the filter: a gain in dB, changed in small steps.

/// Largest change per call, so a jump never clicks.
const MAX_STEP_DB: f32 = 3.0;

pub struct Gain {
    target_db: f32,
    current_db: f32,
}

impl Gain {
    pub fn new() -> Self {
        Self { target_db: 0.0, current_db: 0.0 }
    }

    pub fn set(&mut self, db: f32) {
        self.target_db = if db.is_finite() { db.clamp(-60.0, 60.0) } else { 0.0 };
    }

    /// Applies the gain to a stereo pair in place.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let from = self.current_db;
        self.current_db += (self.target_db - from).clamp(-MAX_STEP_DB, MAX_STEP_DB);
        if n == 0 || (from == 0.0 && self.current_db == 0.0) {
            return;
        }
        let (g0, g1) = (10f32.powf(from / 20.0), 10f32.powf(self.current_db / 20.0));
        for i in 0..n {
            let g = g0 + (g1 - g0) * (i as f32 / n as f32);
            l[i] *= g;
            r[i] *= g;
        }
    }
}

impl Default for Gain {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(db: f32, blocks: usize) -> f32 {
        let mut g = Gain::new();
        g.set(db);
        let mut peak = 0.0;
        for _ in 0..blocks {
            let mut l = vec![0.1f32; 480];
            let mut r = l.clone();
            g.process(&mut l, &mut r);
            peak = l[479];
        }
        peak
    }

    #[test]
    fn zero_leaves_the_sound_alone() {
        assert_eq!(run(0.0, 10), 0.1);
    }

    #[test]
    fn reaches_the_target_in_steps() {
        let one = run(12.0, 1);
        assert!(one < 0.1 * 10f32.powf(3.5 / 20.0), "first block moves at most 3 dB: {one}");
        let done = run(12.0, 10);
        assert!((20.0 * (done / 0.1).log10() - 12.0).abs() < 0.05);
    }

    #[test]
    fn attenuates_too() {
        assert!((20.0 * (run(-6.0, 10) / 0.1).log10() + 6.0).abs() < 0.05);
    }
}
