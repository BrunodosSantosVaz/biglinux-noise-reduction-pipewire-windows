//! The echo reference inside the Windows audio engine.
//!
//! The APO on the speakers (an endpoint effect, so it sees the final mix)
//! pushes what is about to be played; the APO on the microphone pulls it for
//! the echo canceller, as `module-echo-cancel` takes the playback monitor on
//! Linux. Both are loaded by `audiodg.exe`, so a plain in-process queue is
//! the shared memory. Mono, 48 kHz.
//!
//! shortcut: no delay estimation. The reference runs ahead of the echo by the
//! speakers' path delay, like the playback monitor does on Linux, and the
//! model tolerates it; the queue is only capped so it cannot drift further.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// The most the reference may run ahead of the microphone.
const MAX_LEAD: usize = crate::chain::RATE as usize / 10;

static QUEUE: OnceLock<Mutex<VecDeque<f32>>> = OnceLock::new();
static LAST_PUSH_MS: AtomicU64 = AtomicU64::new(0);

fn queue() -> &'static Mutex<VecDeque<f32>> {
    QUEUE.get_or_init(|| Mutex::new(VecDeque::with_capacity(crate::chain::RATE as usize)))
}

/// Allocates the queue now, off the audio thread.
pub fn init() {
    queue();
}

/// Speaker side. Never blocks: a busy queue drops this block.
pub fn push(x: &[f32]) {
    let Some(mut q) = QUEUE.get().and_then(|q| q.try_lock().ok()) else { return };
    let cap = crate::chain::RATE as usize;
    for &v in x {
        if q.len() == cap {
            q.pop_front();
        }
        q.push_back(v);
    }
    LAST_PUSH_MS.store(crate::shared::now_ms(), Ordering::Relaxed);
}

/// Microphone side: fills `out` with the oldest samples, zeros where the
/// speakers had nothing. Never blocks.
pub fn pull(out: &mut [f32]) {
    out.fill(0.0);
    let Some(mut q) = QUEUE.get().and_then(|q| q.try_lock().ok()) else { return };
    let keep = MAX_LEAD + out.len();
    while q.len() > keep {
        q.pop_front();
    }
    for o in out.iter_mut() {
        match q.pop_front() {
            Some(v) => *o = v,
            None => break,
        }
    }
}

/// The speakers' APO pushed sound in the last `ms` milliseconds.
pub fn alive_within(ms: u64) -> bool {
    crate::shared::now_ms().saturating_sub(LAST_PUSH_MS.load(Ordering::Relaxed)) <= ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pull_gives_oldest_first_then_zeros_and_caps_the_lead() {
        init();
        pull(&mut [0.0; 100_000]); // drain whatever other tests left
        push(&[1.0, 2.0, 3.0]);
        let mut o = [9.0; 5];
        pull(&mut o);
        assert_eq!(o, [1.0, 2.0, 3.0, 0.0, 0.0]);
        // 1 s of reference, then a 10 ms pull: it keeps only 100 ms + 10 ms.
        push(&vec![0.5; 48_000]);
        pull(&mut [0.0; 480]);
        let left = QUEUE.get().unwrap().lock().unwrap().len();
        assert!(left <= MAX_LEAD, "{left}");
        assert!(alive_within(1_000));
    }
}
