//! Echo cancellation as BigLinux runs it, without PipeWire.
//!
//! The split-band canceller is the original `engine.rs` of `spa-aec-gtcrn`,
//! compiled unchanged. On Linux `module-echo-cancel` hands it the microphone
//! and the playback monitor in blocks; here the Windows app hands it the
//! microphone and a WASAPI loopback capture of the speakers the same way.

#[path = "../../../vendor/speech-enhancement-native/gtcrn-aec/spa-aec-gtcrn/src/engine.rs"]
mod engine;

pub use gtcrn_aec::Model;

/// The block `module-echo-cancel` runs the GTCRN plugin at (768 frames at 48 kHz,
/// `AEC_QUANTUM` in the original pipeline).
pub const BLOCK: usize = engine::MAX_CHUNK;

/// The model file the BigLinux package installs, by file name.
pub const MODEL_FILE: &str = "localvqe-pi-aec-v1-49k-f32.gguf";

pub struct EchoCanceller {
    eng: engine::Engine,
}

impl EchoCanceller {
    pub fn load(model_path: &str) -> Result<Self, String> {
        let model = Model::load(model_path).map_err(|e| format!("{model_path}: {e}"))?;
        Ok(Self {
            eng: engine::Engine::new(model)?,
        })
    }

    /// Cancels the echo of `reference` (what the speakers played) in `mic`, at
    /// 48 kHz mono. Any length; it is fed to the engine in blocks of at most
    /// [`BLOCK`], as the engine requires.
    pub fn process(&mut self, mic: &[f32], reference: &[f32], out: &mut [f32]) {
        assert!(mic.len() == reference.len() && out.len() == mic.len());
        for ((m, r), o) in mic.chunks(BLOCK).zip(reference.chunks(BLOCK)).zip(out.chunks_mut(BLOCK)) {
            self.eng.run(m, r, o);
        }
    }
}
