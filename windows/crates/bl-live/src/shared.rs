//! The files the app and the APO exchange. The APO runs inside the Windows
//! audio service (`audiodg.exe`, as LOCAL SERVICE), which cannot read the
//! user's profile where the original keeps `settings.json`; the app mirrors
//! the effective settings into `%ProgramData%\FiltrarRuidos`, and each APO
//! instance reports there whether it is processing sound.

use bl_core::config::AppSettings;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// `%ProgramData%\FiltrarRuidos` (`BL_APO_DIR` overrides it, for tests).
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("BL_APO_DIR") {
        return d.into();
    }
    let base = std::env::var_os("ProgramData")
        .or_else(|| std::env::var_os("PROGRAMDATA"))
        .map_or_else(|| std::env::temp_dir(), PathBuf::from);
    base.join("FiltrarRuidos")
}

pub fn settings_file() -> PathBuf {
    dir().join("settings.json")
}

/// Writes the settings the APO runs (see [`crate::chain::apo_settings`]).
pub fn write_settings(s: &AppSettings) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(s).map_err(io::Error::other)?;
    write_atomic(&settings_file(), &bytes)
}

/// What the APO runs besides the original's settings: the Windows-only
/// extras (automatic volume, echo cancellation).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extras {
    /// The part of the microphone volume the hardware cannot do (dB).
    pub digital_db: f32,
    /// Cancel the echo of the speakers (needs the APO on them too).
    pub echo: bool,
}

pub fn extras_file() -> PathBuf {
    dir().join("extras.json")
}

pub fn write_extras(e: &Extras) -> io::Result<()> {
    write_atomic(&extras_file(), &serde_json::to_vec(e).map_err(io::Error::other)?)
}

pub fn read_extras() -> Extras {
    std::fs::read(extras_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn read_settings() -> Option<AppSettings> {
    let bytes = std::fs::read(settings_file()).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The endpoint part of an MMDevice id: `{0.0.1.00000000}.{guid}` → `guid`,
/// which is also the endpoint's registry key name.
pub fn endpoint_key(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    let key: String = last
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect::<String>()
        .to_ascii_lowercase();
    if key.is_empty() { "unknown".into() } else { key }
}

/// What an APO instance reports, about twice a second while it runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApoStatus {
    pub version: String,
    pub pid: u32,
    pub endpoint: String,
    pub rate: u32,
    pub channels: u32,
    pub model: String,
    pub frames: u64,
    /// Last time sound went through (Unix ms).
    pub last_audio_ms: u64,
    /// Last time this file was written (Unix ms).
    pub written_ms: u64,
    pub input_db: f32,
    pub output_db: f32,
    /// The echo canceller runs on this microphone, and the reference from the
    /// speakers' APO is arriving.
    pub echo: bool,
    pub echo_ref: bool,
    pub error: Option<String>,
}

pub fn status_file(endpoint_key: &str) -> PathBuf {
    dir().join(format!("status-{endpoint_key}.json"))
}

pub fn write_status(st: &ApoStatus) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(st).map_err(io::Error::other)?;
    write_atomic(&status_file(&st.endpoint), &bytes)
}

pub fn read_status(endpoint_key: &str) -> Option<ApoStatus> {
    let bytes = std::fs::read(status_file(endpoint_key)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

impl ApoStatus {
    /// Sound went through the APO in the last `ms` milliseconds.
    pub fn processing_within(&self, ms: u64) -> bool {
        now_ms().saturating_sub(self.last_audio_ms) <= ms
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn to_db(peak: f32) -> f32 {
    20.0 * peak.max(1e-6).log10()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// One scratch `BL_APO_DIR` for every test of this crate.
#[cfg(test)]
pub(crate) fn test_dir() -> PathBuf {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let d = std::env::temp_dir().join(format!("bl-live-test-{}", std::process::id()));
    // SAFETY: set once, before any test reads it.
    ONCE.call_once(|| unsafe { std::env::set_var("BL_APO_DIR", &d) });
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_keys() {
        assert_eq!(
            endpoint_key("{0.0.1.00000000}.{A1B2C3D4-0000-1111-2222-333344445555}"),
            "a1b2c3d4-0000-1111-2222-333344445555"
        );
        assert_eq!(endpoint_key(""), "unknown");
    }

    #[test]
    fn settings_and_status_round_trip() {
        test_dir();
        let mut s = AppSettings::default();
        s.noise_reduction.strength = 0.42;
        write_settings(&s).unwrap();
        assert_eq!(read_settings().unwrap(), s);
        let st = ApoStatus { endpoint: "abc".into(), frames: 7, last_audio_ms: now_ms(), ..Default::default() };
        write_status(&st).unwrap();
        let back = read_status("abc").unwrap();
        assert_eq!(back, st);
        assert!(back.processing_within(5_000));
    }
}
