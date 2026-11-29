//! Sample-rate conversion around the 48 kHz graphs. On Linux PipeWire
//! resamples every stream to the graph rate; Windows devices run at their own
//! rate (often 44.1 kHz), so the app does it.

use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

/// Streams `channels` planar channels from `from` Hz to `to` Hz. Input of any
/// length is buffered into fixed chunks; output is appended to `out`.
pub struct Stream {
    inner: Option<SincFixedIn<f32>>,
    channels: usize,
    pending: Vec<Vec<f32>>,
    buf_out: Vec<Vec<f32>>,
}

impl Stream {
    pub fn new(from: u32, to: u32, channels: usize) -> Self {
        let inner = (from != to).then(|| {
            let params = SincInterpolationParameters {
                sinc_len: 128,
                f_cutoff: 0.925,
                interpolation: SincInterpolationType::Linear,
                oversampling_factor: 128,
                window: WindowFunction::BlackmanHarris2,
            };
            let chunk = (from as usize / 100).max(1); // 10 ms
            SincFixedIn::<f32>::new(f64::from(to) / f64::from(from), 1.0, params, chunk, channels)
                .expect("valid resampler parameters")
        });
        let buf_out = inner.as_ref().map_or_else(Vec::new, |r| r.output_buffer_allocate(true));
        Self {
            inner,
            channels,
            pending: vec![Vec::new(); channels],
            buf_out,
        }
    }

    /// Feeds planar input and appends the converted samples to `out`.
    pub fn process(&mut self, input: &[&[f32]], out: &mut [Vec<f32>]) {
        let Some(r) = self.inner.as_mut() else {
            for (o, i) in out.iter_mut().zip(input) {
                o.extend_from_slice(i);
            }
            return;
        };
        for (p, i) in self.pending.iter_mut().zip(input) {
            p.extend_from_slice(i);
        }
        loop {
            let need = r.input_frames_next();
            if self.pending[0].len() < need {
                break;
            }
            let ins: Vec<&[f32]> = self.pending.iter().map(|p| &p[..need]).collect();
            let Ok((_, produced)) = r.process_into_buffer(&ins, &mut self.buf_out, None) else {
                break;
            };
            for (o, b) in out.iter_mut().zip(&self.buf_out) {
                o.extend_from_slice(&b[..produced]);
            }
            for p in &mut self.pending {
                p.drain(..need);
            }
        }
        let _ = self.channels;
    }
}

/// Interleaved device frames to mono (the mic chain is mono, as on Linux).
pub fn downmix(interleaved: &[f32], channels: usize, out: &mut Vec<f32>) {
    let ch = channels.max(1);
    let k = 1.0 / ch as f32;
    out.extend(interleaved.chunks_exact(ch).map(|f| f.iter().sum::<f32>() * k));
}

pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resamples_44k1_to_48k_keeping_length() {
        let mut s = Stream::new(44_100, 48_000, 1);
        let x: Vec<f32> = (0..44_100).map(|i| (i as f32 * 0.05).sin()).collect();
        let mut out = vec![Vec::new()];
        for c in x.chunks(441) {
            s.process(&[c], &mut out);
        }
        let n = out[0].len() as i64;
        assert!((n - 48_000).abs() < 600, "{n}");
    }
}
