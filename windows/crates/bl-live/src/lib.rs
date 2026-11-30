//! What the Windows app and the APO share.
//!
//! - [`chain`]: the original's rule for which microphone graph runs, and the
//!   [`chain::Processor`] that runs a 48 kHz graph on a device stream of any
//!   rate and channel count (what PipeWire's adapters do on Linux).
//! - [`shared`]: the files the app and the APO exchange in `ProgramData`
//!   (settings in, status out). The APO runs inside the Windows audio
//!   service, which cannot read the user's profile.
//! - [`fx`] (Windows): turning the APO on and off for a microphone, keeping
//!   the endpoint's original effects to put them back.

pub mod agc;
pub mod chain;
pub mod dsp;
pub mod echoref;
pub mod shared;

#[cfg(windows)]
pub mod fx;
#[cfg(windows)]
pub mod reg;
