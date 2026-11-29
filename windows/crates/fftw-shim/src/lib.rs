//! `fftwf_plan_r2r_1d` / `fftwf_execute` / `fftwf_destroy_plan` for the SWH
//! `pitch_scale` plugin, so its original C compiles for Windows without
//! FFTW. Semantics follow FFTW 3: unnormalised, halfcomplex layout
//! `r0, r1, …, r(n/2), i((n+1)/2-1), …, i1`, plans bound to their arrays.

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::ffi::c_int;
use std::sync::Arc;

pub const FFTW_R2HC: c_int = 0;
pub const FFTW_HC2R: c_int = 1;

enum Dir {
    Forward(Arc<dyn RealToComplex<f32>>),
    Inverse(Arc<dyn ComplexToReal<f32>>),
}

pub struct Plan {
    n: usize,
    input: *mut f32,
    output: *mut f32,
    dir: Dir,
    real: Vec<f32>,
    spec: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

/// # Safety
/// `input` and `output` must hold `n` floats for as long as the plan is executed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fftwf_plan_r2r_1d(
    n: c_int,
    input: *mut f32,
    output: *mut f32,
    kind: c_int,
    _flags: u32,
) -> *mut Plan {
    if n <= 0 || input.is_null() || output.is_null() {
        return std::ptr::null_mut();
    }
    let n = n as usize;
    let mut planner = RealFftPlanner::<f32>::new();
    let (dir, scratch) = match kind {
        FFTW_R2HC => {
            let f = planner.plan_fft_forward(n);
            let s = f.make_scratch_vec();
            (Dir::Forward(f), s)
        }
        FFTW_HC2R => {
            let f = planner.plan_fft_inverse(n);
            let s = f.make_scratch_vec();
            (Dir::Inverse(f), s)
        }
        _ => return std::ptr::null_mut(),
    };
    Box::into_raw(Box::new(Plan {
        n,
        input,
        output,
        dir,
        real: vec![0.0; n],
        spec: vec![Complex32::new(0.0, 0.0); n / 2 + 1],
        scratch,
    }))
}

/// # Safety
/// `plan` comes from `fftwf_plan_r2r_1d` and its arrays are still valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fftwf_execute(plan: *mut Plan) {
    // SAFETY: per the contract above.
    let Some(p) = (unsafe { plan.as_mut() }) else {
        return;
    };
    let n = p.n;
    // SAFETY: the plan's arrays hold `n` floats; FFTW allows in == out, so
    // the input is copied out before the output is written.
    let input = unsafe { std::slice::from_raw_parts(p.input, n) };
    match &p.dir {
        Dir::Forward(f) => {
            p.real.copy_from_slice(input);
            let _ = f.process_with_scratch(&mut p.real, &mut p.spec, &mut p.scratch);
            // SAFETY: as above.
            let out = unsafe { std::slice::from_raw_parts_mut(p.output, n) };
            out[0] = p.spec[0].re;
            for k in 1..=n / 2 {
                out[k] = p.spec[k].re;
            }
            for k in 1..(n + 1) / 2 {
                out[n - k] = p.spec[k].im;
            }
        }
        Dir::Inverse(f) => {
            p.spec[0] = Complex32::new(input[0], 0.0);
            for k in 1..=n / 2 {
                let im = if k < (n + 1) / 2 { input[n - k] } else { 0.0 };
                p.spec[k] = Complex32::new(input[k], im);
            }
            let _ = f.process_with_scratch(&mut p.spec, &mut p.real, &mut p.scratch);
            // SAFETY: as above.
            let out = unsafe { std::slice::from_raw_parts_mut(p.output, n) };
            out.copy_from_slice(&p.real);
        }
    }
}

/// # Safety
/// `plan` comes from `fftwf_plan_r2r_1d` and is destroyed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fftwf_destroy_plan(plan: *mut Plan) {
    if !plan.is_null() {
        // SAFETY: per the contract above.
        drop(unsafe { Box::from_raw(plan) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Direct DFT in FFTW's halfcomplex layout, the reference.
    fn r2hc(x: &[f32]) -> Vec<f32> {
        let n = x.len();
        let mut out = vec![0.0f32; n];
        for k in 0..=n / 2 {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (t, &v) in x.iter().enumerate() {
                let a = -2.0 * std::f64::consts::PI * (k * t) as f64 / n as f64;
                re += f64::from(v) * a.cos();
                im += f64::from(v) * a.sin();
            }
            out[k] = re as f32;
            if k > 0 && k < (n + 1) / 2 {
                out[n - k] = im as f32;
            }
        }
        out
    }

    #[test]
    fn matches_fftw_layout_and_round_trips() {
        for n in [8usize, 9, 2048] {
            let mut a: Vec<f32> = (0..n).map(|i| ((i * 37 % 11) as f32 - 5.0) / 7.0).collect();
            let mut b = vec![0.0f32; n];
            let want = r2hc(&a);
            unsafe {
                let f = fftwf_plan_r2r_1d(n as c_int, a.as_mut_ptr(), b.as_mut_ptr(), FFTW_R2HC, 0);
                fftwf_execute(f);
                for (g, w) in b.iter().zip(&want) {
                    assert!((g - w).abs() < 1e-2 * (1.0 + w.abs()), "n={n}: {g} vs {w}");
                }
                let orig = a.clone();
                let i = fftwf_plan_r2r_1d(n as c_int, b.as_mut_ptr(), a.as_mut_ptr(), FFTW_HC2R, 0);
                fftwf_execute(i);
                for (g, w) in a.iter().zip(&orig) {
                    assert!((g / n as f32 - w).abs() < 1e-4, "round trip n={n}");
                }
                fftwf_destroy_plan(f);
                fftwf_destroy_plan(i);
            }
        }
    }
}
