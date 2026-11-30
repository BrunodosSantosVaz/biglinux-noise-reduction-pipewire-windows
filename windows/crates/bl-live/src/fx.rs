//! Turning the APO on and off for one microphone.
//!
//! Windows reads a capture endpoint's effects from
//! `HKLM\…\MMDevices\Audio\Capture\{endpoint}\FxProperties`: the stream
//! effect (SFX) CLSID, the newer composite list, and the processing modes the
//! SFX supports. Turning the filter on writes our CLSID there, keeping the
//! driver's own effect in the composite chain ahead of ours; the values found
//! before are saved in `%ProgramData%\FiltrarRuidos\backup-{endpoint}.json`
//! and put back, as they were, when the filter is turned off.

use crate::reg::{self, Key, REG_MULTI_SZ, REG_SZ};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use windows_sys::Win32::System::Registry::HKEY;

/// The APO's COM class.
pub const CLSID: &str = "{5D482C31-FCDD-426F-80AD-2496ABD91BE3}";

/// PKEY_FX_EndpointEffectClsid: on a speaker the filter is an endpoint effect
/// (EFX), which sees the final mix once, not one stream per application.
pub const EFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7";
/// PKEY_CompositeFX_EndpointEffectClsid
pub const COMPOSITE_EFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},15";
/// PKEY_EFX_ProcessingModes_Supported_For_Streaming
pub const EFX_MODES: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b},7";
/// PKEY_FX_StreamEffectClsid
pub const SFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5";
/// PKEY_CompositeFX_StreamEffectClsid
pub const COMPOSITE_SFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},13";
/// PKEY_SFX_ProcessingModes_Supported_For_Streaming
pub const SFX_MODES: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b},5";
/// AUDIO_SIGNALPROCESSINGMODE_DEFAULT
pub const MODE_DEFAULT: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";
/// PKEY_AudioEndpoint_Disable_SysFx ("Disable all enhancements")
pub const DISABLE_SYSFX: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";

/// Where the capture endpoints live (tests use a scratch key under HKCU).
#[derive(Clone, Copy)]
pub struct Place {
    pub root: HKEY,
    pub base: &'static str,
    /// A playback endpoint (the speakers' echo-reference tap).
    pub render: bool,
}

// SAFETY: predefined root keys are process-wide constants.
unsafe impl Send for Place {}
unsafe impl Sync for Place {}

impl Place {
    pub const SYSTEM: Place = Place {
        root: reg::HKEY_LOCAL_MACHINE,
        base: r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture",
        render: false,
    };
    pub const SYSTEM_RENDER: Place = Place {
        root: reg::HKEY_LOCAL_MACHINE,
        base: r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render",
        render: true,
    };
    /// The (effect, composite list, supported modes) value names of this flow.
    fn names(&self) -> [&'static str; 3] {
        if self.render { [EFX, COMPOSITE_EFX, EFX_MODES] } else { [SFX, COMPOSITE_SFX, SFX_MODES] }
    }
    fn fx(&self, key: &str) -> String {
        format!(r"{}\{{{key}}}\FxProperties", self.base)
    }
    fn props(&self, key: &str) -> String {
        format!(r"{}\{{{key}}}\Properties", self.base)
    }
    fn privileged(&self) -> bool {
        self.root == reg::HKEY_LOCAL_MACHINE
    }
}

/// The filter's state on one endpoint, read without special rights.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    /// Our APO is the endpoint's stream effect.
    pub ours: bool,
    /// "Disable all enhancements" is ticked: Windows skips every effect.
    pub enhancements_off: bool,
}

pub fn state(place: Place, key: &str) -> State {
    let [sfx, composite, _] = place.names();
    let ours = Key::open(place.root, &place.fx(key)).ok().flatten().is_some_and(|k| {
        k.get_string(sfx).is_some_and(|v| v.eq_ignore_ascii_case(CLSID))
            || k.get_multi(composite)
                .is_some_and(|l| l.iter().any(|v| v.eq_ignore_ascii_case(CLSID)))
    });
    let enhancements_off = Key::open(place.root, &place.props(key))
        .ok()
        .flatten()
        .and_then(|k| k.get_dword(DISABLE_SYSFX))
        .is_some_and(|v| v != 0);
    State { ours, enhancements_off }
}

/// The APO DLL is registered with COM and the audio engine.
pub fn registered() -> bool {
    Key::open(reg::HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\Classes\CLSID\{CLSID}\InprocServer32"))
        .ok()
        .flatten()
        .is_some()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    ty: u32,
    data: Vec<u8>,
}

/// The endpoint's values before the filter was turned on (`None` = absent).
#[derive(Debug, Default, Serialize, Deserialize)]
struct Backup {
    fx: BTreeMap<String, Option<Saved>>,
    props: BTreeMap<String, Option<Saved>>,
}

fn backup_file(key: &str) -> PathBuf {
    crate::shared::dir().join(format!("backup-{key}.json"))
}

fn read_backup(key: &str) -> Option<Backup> {
    serde_json::from_slice(&std::fs::read(backup_file(key)).ok()?).ok()
}

fn save(k: &Key, name: &str) -> io::Result<Option<Saved>> {
    Ok(k.get(name)?.map(|(ty, data)| Saved { ty, data }))
}

/// Turns the filter on for endpoint `key` (needs administrator rights on the
/// real endpoints). The audio service must be restarted to load it.
pub fn enable(place: Place, key: &str) -> io::Result<()> {
    let [sfx_name, composite_name, modes_name] = place.names();
    let fx = Key::create(place.root, &place.fx(key), place.privileged())?;
    let props = Key::create(place.root, &place.props(key), place.privileged())?;
    // Keep the first backup: a second "on" must not save our own values.
    let backup = match read_backup(key) {
        Some(b) => b,
        None => {
            let mut b = Backup::default();
            for name in [sfx_name, composite_name, modes_name] {
                b.fx.insert(name.into(), save(&fx, name)?);
            }
            b.props.insert(DISABLE_SYSFX.into(), save(&props, DISABLE_SYSFX)?);
            let path = backup_file(key);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(&path, serde_json::to_vec_pretty(&b).map_err(io::Error::other)?)?;
            b
        }
    };
    let saved_str = |name: &str| -> Option<String> {
        match backup.fx.get(name)?.as_ref()? {
            Saved { ty, data } if *ty == REG_SZ => Some(reg::parse_sz(data)),
            _ => None,
        }
    };
    let saved_multi = |name: &str| -> Vec<String> {
        match backup.fx.get(name).and_then(Option::as_ref) {
            Some(Saved { ty, data }) if *ty == REG_MULTI_SZ => reg::parse_multi_sz(data),
            Some(Saved { ty, data }) if *ty == REG_SZ => vec![reg::parse_sz(data)],
            _ => Vec::new(),
        }
    };
    let ours = |v: &String| v.eq_ignore_ascii_case(CLSID);
    // The driver's effects first (on a microphone array they form the beam),
    // then ours.
    let mut chain: Vec<String> = saved_multi(composite_name).into_iter().filter(|v| !ours(v)).collect();
    if chain.is_empty() {
        chain.extend(saved_str(sfx_name).filter(|v| !ours(v) && !v.is_empty()));
    }
    chain.push(CLSID.into());
    fx.set_string(sfx_name, CLSID)?;
    fx.set(composite_name, REG_MULTI_SZ, &reg::multi_sz(&chain))?;
    let mut modes = saved_multi(modes_name);
    if !modes.iter().any(|m| m.eq_ignore_ascii_case(MODE_DEFAULT)) {
        modes.push(MODE_DEFAULT.into());
    }
    fx.set(modes_name, REG_MULTI_SZ, &reg::multi_sz(&modes))?;
    if props.get_dword(DISABLE_SYSFX).is_some_and(|v| v != 0) {
        props.set_dword(DISABLE_SYSFX, 0)?;
    }
    Ok(())
}

/// Turns the filter off for endpoint `key`, putting back what was there.
pub fn disable(place: Place, key: &str) -> io::Result<()> {
    let fx = Key::create(place.root, &place.fx(key), place.privileged())?;
    match read_backup(key) {
        Some(b) => {
            let props = Key::create(place.root, &place.props(key), place.privileged())?;
            for (k, map) in [(&fx, &b.fx), (&props, &b.props)] {
                for (name, v) in map {
                    match v {
                        Some(Saved { ty, data }) => k.set(name, *ty, data)?,
                        None => k.delete_value(name)?,
                    }
                }
            }
            std::fs::remove_file(backup_file(key))?;
        }
        None => {
            // No backup (removed by hand): take ours out, leave the rest.
            let [sfx_name, composite_name, _] = place.names();
            if fx.get_string(sfx_name).is_some_and(|v| v.eq_ignore_ascii_case(CLSID)) {
                fx.delete_value(sfx_name)?;
            }
            if let Some(l) = fx.get_multi(composite_name) {
                let rest: Vec<String> = l.into_iter().filter(|v| !v.eq_ignore_ascii_case(CLSID)).collect();
                if rest.is_empty() {
                    fx.delete_value(composite_name)?;
                } else {
                    fx.set(composite_name, REG_MULTI_SZ, &reg::multi_sz(&rest))?;
                }
            }
        }
    }
    Ok(())
}

/// Turns the filter off for `key` on whichever flow has that endpoint (the
/// uninstaller knows only the backups' names).
pub fn disable_anywhere(key: &str) -> io::Result<()> {
    let capture = Place::SYSTEM;
    let exists = Key::open(capture.root, &capture.fx(key)).ok().flatten().is_some();
    disable(if exists { capture } else { Place::SYSTEM_RENDER }, key)
}

/// Endpoints the filter is on, by their backups.
pub fn enabled_endpoints() -> Vec<String> {
    std::fs::read_dir(crate::shared::dir())
        .map(|it| {
            it.filter_map(Result::ok)
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.strip_prefix("backup-")?.strip_suffix(".json").map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Restarts the Windows audio service so endpoints reload their effects.
pub fn restart_audio_service() -> io::Result<()> {
    let st = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "Restart-Service -Name Audiosrv -Force"])
        .status()?;
    if st.success() { Ok(()) } else { Err(io::Error::other(format!("Restart-Service: {st}"))) }
}

#[cfg(test)]
mod tests {
    // Runs on Windows only (the CI's real Windows machine), on a scratch copy
    // of the endpoint layout under HKCU.
    use super::*;

    const BASE: &str = r"Software\FiltrarRuidosTest\Capture";

    fn place() -> Place {
        Place { root: reg::HKEY_CURRENT_USER, base: BASE, render: false }
    }

    #[test]
    fn enable_then_disable_restores_the_endpoint() {
        crate::shared::test_dir();
        let _ = reg::delete_tree(reg::HKEY_CURRENT_USER, r"Software\FiltrarRuidosTest");
        let key = "11111111-2222-3333-4444-555555555555";
        let p = place();
        let vendor = "{AAAAAAAA-0000-0000-0000-000000000001}".to_string();
        {
            let fx = Key::create(p.root, &p.fx(key), false).unwrap();
            fx.set_string(SFX, &vendor).unwrap();
            fx.set_string("other", "kept").unwrap();
            let props = Key::create(p.root, &p.props(key), false).unwrap();
            props.set_dword(DISABLE_SYSFX, 1).unwrap();
        }
        assert_eq!(state(p, key), State { ours: false, enhancements_off: true });

        enable(p, key).unwrap();
        enable(p, key).unwrap(); // twice keeps the first backup
        assert_eq!(state(p, key), State { ours: true, enhancements_off: false });
        let fx = Key::open(p.root, &p.fx(key)).unwrap().unwrap();
        assert_eq!(fx.get_multi(COMPOSITE_SFX).unwrap(), vec![vendor.clone(), CLSID.to_string()]);
        assert_eq!(fx.get_multi(SFX_MODES).unwrap(), vec![MODE_DEFAULT.to_string()]);
        assert_eq!(enabled_endpoints(), vec![key.to_string()]);

        disable(p, key).unwrap();
        assert_eq!(state(p, key), State { ours: false, enhancements_off: true });
        let fx = Key::open(p.root, &p.fx(key)).unwrap().unwrap();
        assert_eq!(fx.get_string(SFX).unwrap(), vendor);
        assert!(fx.get(COMPOSITE_SFX).unwrap().is_none());
        assert!(fx.get(SFX_MODES).unwrap().is_none());
        assert_eq!(fx.get_string("other").unwrap(), "kept");
        assert!(enabled_endpoints().is_empty());

        let _ = reg::delete_tree(reg::HKEY_CURRENT_USER, r"Software\FiltrarRuidosTest");
    }

    #[test]
    fn a_speaker_gets_the_endpoint_effect_not_the_stream_effect() {
        crate::shared::test_dir();
        let _ = reg::delete_tree(reg::HKEY_CURRENT_USER, r"Software\FiltrarRuidosTestOut");
        let p = Place { root: reg::HKEY_CURRENT_USER, base: r"Software\FiltrarRuidosTestOut\Render", render: true };
        let key = "66666666-2222-3333-4444-555555555555";
        enable(p, key).unwrap();
        assert!(state(p, key).ours);
        let fx = Key::open(p.root, &p.fx(key)).unwrap().unwrap();
        assert_eq!(fx.get_string(EFX).unwrap(), CLSID);
        assert!(fx.get(SFX).unwrap().is_none());
        disable(p, key).unwrap();
        assert!(!state(p, key).ours);
        let _ = reg::delete_tree(reg::HKEY_CURRENT_USER, r"Software\FiltrarRuidosTestOut");
    }
}
