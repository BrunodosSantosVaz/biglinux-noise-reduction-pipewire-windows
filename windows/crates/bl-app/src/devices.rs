//! Audio devices of the Windows app and the choices saved beside the
//! original `settings.json` (`windows-devices.json`). On Linux the same code
//! runs on ALSA, which is how the app is developed and tested there.

use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How the filtered voice reaches the other applications.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Windows runs the filter on the real microphone (the APO): every
    /// application keeps using the microphone it already uses.
    #[default]
    Apo,
    /// The app filters and plays the voice into a virtual cable (VB-CABLE).
    Cable,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceChoice {
    pub mode: Mode,
    /// The real microphone. `None` = Windows default input.
    pub mic: Option<String>,
    /// Where the filtered microphone is played: the virtual cable's input.
    pub virtual_out: Option<String>,
    /// Speakers whose sound the echo canceller removes. `None` = default output.
    pub speakers: Option<String>,
    /// System-audio filter: the render device captured in loopback (a second
    /// virtual cable set as Windows' playback device)…
    pub system_capture: Option<String>,
    /// …and the real speakers the filtered sound is played on.
    pub system_play: Option<String>,
    /// The part of the microphone volume the hardware cannot do, in dB
    /// (see `bl_live::agc`); the rest is Windows' own capture volume.
    pub digital_db: f32,
}

pub fn file() -> PathBuf {
    bl_core::config::config_dir().join("windows-devices.json")
}

impl DeviceChoice {
    pub fn load() -> Self {
        std::fs::read(file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::create_dir_all(bl_core::config::config_dir());
            let _ = std::fs::write(file(), json);
        }
    }
}

pub fn inputs() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub fn outputs() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub fn find_input(name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    match name {
        Some(n) => host.input_devices().ok()?.find(|d| d.name().is_ok_and(|x| x == n)),
        None => host.default_input_device(),
    }
}

pub fn find_output(name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    match name {
        Some(n) => host.output_devices().ok()?.find(|d| d.name().is_ok_and(|x| x == n)),
        None => host.default_output_device(),
    }
}

/// A virtual cable's playback side, by the names VB-Audio and others use.
pub fn is_virtual_cable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("cable input") || n.contains("vb-audio") || n.contains("virtual")
}

/// The original automatic-echo rule (`microphone_can_hear_it` in
/// services/echo.rs): speakers can be heard by the microphone, headphones and
/// headsets cannot. Windows names the endpoint after its form factor.
pub fn microphone_can_hear_it(output_name: &str) -> bool {
    let n = output_name.to_ascii_lowercase();
    !(n.contains("headphone") || n.contains("headset") || n.contains("fone") || n.contains("auricular"))
}
