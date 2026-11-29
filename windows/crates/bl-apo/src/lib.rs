//! Filtrar ruídos as a Windows **APO** (Audio Processing Object).
//!
//! On BigLinux the filter is a PipeWire *filter-chain* in the microphone's
//! path, so every application hears the clean voice without a virtual device.
//! The Windows equivalent is a stream effect (SFX) APO on the capture
//! endpoint: the audio engine (`audiodg.exe`) loads this DLL and passes every
//! capture buffer of the microphone through it. The APO runs the very graph
//! the original code builds, with `bl-chain`, as the app does.
//!
//! - [`com`]: the COM object the audio engine creates (by aggregation) and
//!   the DLL's COM exports and self-registration.
//! - [`runtime`]: the graph on the audio thread, the settings the app mirrors
//!   into `%ProgramData%\FiltrarRuidos`, and the status written back there.

#[cfg(windows)]
pub mod com;
#[cfg(windows)]
mod runtime;
