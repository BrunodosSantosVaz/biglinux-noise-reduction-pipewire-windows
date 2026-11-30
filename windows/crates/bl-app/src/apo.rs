//! The app's side of the APO: which Windows endpoint a microphone is, whether
//! the filter is on it and working, and the administrator steps (run as a
//! second, elevated copy of this executable) that turn it on and off.

// On Linux (where the app is developed) there is no APO: most of this is idle.
#![cfg_attr(not(windows), allow(dead_code))]

use bl_live::shared::{self, ApoStatus};
use std::time::{Duration, Instant};

/// A capture endpoint: Windows' id and the name cpal shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
}

impl Endpoint {
    pub fn key(&self) -> String {
        shared::endpoint_key(&self.id)
    }
}

/// Where the APO stands on the chosen microphone.
#[derive(Debug, Clone, PartialEq)]
pub enum Health {
    /// Not on Windows, or the microphone is not found.
    Unavailable,
    /// The installer did not register the APO.
    NotInstalled,
    /// Registered, not on this microphone yet.
    Off,
    /// On, but "Disable all enhancements" is ticked for the microphone.
    EnhancementsOff,
    /// On; waiting for the first sound to go through it.
    Starting,
    /// Sound goes through the filter.
    Working(ApoStatus),
    /// On, but Windows does not run it.
    NotLoaded,
}

/// Time Windows gets, after the filter is turned on, to show it works.
const GRACE: Duration = Duration::from_secs(12);

/// The APO's state for `mic` (`None` = the default microphone).
pub fn health(mic: Option<&str>, since: Instant) -> (Option<Endpoint>, Health) {
    health_of(mic, false, since)
}

/// The same for the default speakers, where the filter only taps the echo
/// reference (`render`).
pub fn speaker_health(since: Instant) -> (Option<Endpoint>, Health) {
    health_of(None, true, since)
}

fn health_of(name: Option<&str>, render: bool, since: Instant) -> (Option<Endpoint>, Health) {
    #[cfg(windows)]
    {
        use bl_live::fx;
        let Some(ep) = endpoint_flow(name, render) else {
            return (None, Health::Unavailable);
        };
        if !fx::registered() {
            return (Some(ep), Health::NotInstalled);
        }
        let place = if render { fx::Place::SYSTEM_RENDER } else { fx::Place::SYSTEM };
        let st = fx::state(place, &ep.key());
        let h = if !st.ours {
            Health::Off
        } else if st.enhancements_off {
            Health::EnhancementsOff
        } else {
            match shared::read_status(&ep.key()) {
                Some(s) if s.processing_within(3_000) => Health::Working(s),
                // Windows stops an idle filter (nothing plays, nothing records):
                // it is still loaded while the audio host that wrote this lives.
                Some(s) if pid_alive(s.pid) => Health::Working(s),
                _ if since.elapsed() < GRACE => Health::Starting,
                _ => Health::NotLoaded,
            }
        };
        (Some(ep), h)
    }
    #[cfg(not(windows))]
    {
        let _ = (name, render, since);
        (None, Health::Unavailable)
    }
}

/// Whether process `pid` exists (the audio host is protected: being refused
/// access still means it is there).
#[cfg(windows)]
fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0 && code == 259;
        CloseHandle(h);
        ok
    }
}

/// The endpoint cpal calls `name` (`None` = Windows' default microphone).
/// A capture endpoint, or (`render`) a playback one.
#[cfg(windows)]
fn endpoint_flow(name: Option<&str>, render: bool) -> Option<Endpoint> {
    let name = name.map(str::to_string);
    // COM on a thread of its own: the window's thread is already set up by
    // winit for a different apartment.
    std::thread::spawn(move || unsafe { endpoint_com(name.as_deref(), render) }).join().ok().flatten()
}

#[cfg(windows)]
unsafe fn endpoint_com(name: Option<&str>, render: bool) -> Option<Endpoint> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let describe = |d: &IMMDevice| -> Option<Endpoint> {
            let id = d.GetId().ok()?;
            let id_s = id.to_string().ok();
            CoTaskMemFree(Some(id.0 as *const _));
            let store = d.OpenPropertyStore(STGM_READ).ok()?;
            let name = store.GetValue(&PKEY_Device_FriendlyName).ok()?.to_string();
            Some(Endpoint { id: id_s?, name })
        };
        let flow = if render { eRender } else { eCapture };
        match name {
            None => describe(&en.GetDefaultAudioEndpoint(flow, eConsole).ok()?),
            Some(n) => {
                let all = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE).ok()?;
                (0..all.GetCount().ok()?)
                    .filter_map(|i| all.Item(i).ok())
                    .filter_map(|d| describe(&d))
                    .find(|e| e.name == n)
            }
        }
    }
}

/// Runs this executable elevated (Windows asks for administrator rights)
/// with `args`, and waits for it. Returns its exit code.
#[cfg(windows)]
pub fn run_elevated(args: &str) -> Result<u32, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file, params) = (w("runas"), w(&exe.to_string_lossy()), w(args));
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 {
            // 1223 = ERROR_CANCELLED: the user said no to the permission.
            return Err(if GetLastError() == 1223 { "cancelled".into() } else { format!("error {}", GetLastError()) });
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

/// The elevated steps, as command-line switches of this executable (the app
/// starts them through [`run_elevated`]; the installer calls them directly).
/// Returns the exit code when `args` asked for one of them.
pub fn cli(args: &[String]) -> Option<i32> {
    let cmd = args.get(1)?.as_str();
    if !cmd.starts_with("--apo-") {
        return None;
    }
    #[cfg(windows)]
    {
        let r = run_cli(cmd, args.get(2).map(String::as_str));
        if let Err(e) = &r {
            let _ = std::fs::write(shared::dir().join("last-error.txt"), format!("{cmd}: {e}"));
        }
        Some(if r.is_ok() { 0 } else { 1 })
    }
    #[cfg(not(windows))]
    {
        eprintln!("{cmd}: Windows only");
        Some(2)
    }
}

#[cfg(windows)]
fn run_cli(cmd: &str, arg: Option<&str>) -> std::io::Result<()> {
    use bl_live::fx::{self, Place};
    let key = || arg.map(shared::endpoint_key).ok_or_else(|| std::io::Error::other("endpoint id missing"));
    // The change is made once the registry is written; a failed restart of
    // the audio service only delays it (the app offers "Try again").
    let restart = || {
        if let Err(e) = fx::restart_audio_service() {
            let _ = std::fs::write(shared::dir().join("last-error.txt"), format!("{cmd}: restart: {e}"));
        }
        Ok(())
    };
    match cmd {
        "--apo-enable" => {
            fx::enable(Place::SYSTEM, &key()?)?;
            restart()
        }
        "--apo-disable" => {
            fx::disable(Place::SYSTEM, &key()?)?;
            restart()
        }
        // The speakers' echo-reference tap.
        "--apo-enable-out" => {
            fx::enable(Place::SYSTEM_RENDER, &key()?)?;
            restart()
        }
        "--apo-disable-out" => {
            fx::disable(Place::SYSTEM_RENDER, &key()?)?;
            restart()
        }
        "--apo-restart-audio" => fx::restart_audio_service(),
        // Uninstall: give every microphone its own effects back.
        "--apo-disable-all" => {
            for k in fx::enabled_endpoints() {
                fx::disable_anywhere(&k)?;
            }
            restart()
        }
        "--apo-register" => dll_call("DllRegisterServer"),
        "--apo-unregister" => dll_call("DllUnregisterServer"),
        _ => Err(std::io::Error::other("unknown switch")),
    }
}

pub const APO_DLL: &str = "filtrar_ruidos_apo.dll";

/// Calls a self-registration export of the APO DLL beside the executable
/// (what `regsvr32` does, without the 32/64-bit `regsvr32` question).
#[cfg(windows)]
fn dll_call(export: &str) -> std::io::Result<()> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let exe = std::env::current_exe()?;
    let dll = exe.with_file_name(APO_DLL);
    let w: Vec<u16> = dll.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    unsafe {
        let m = LoadLibraryW(w.as_ptr());
        if m.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let name = std::ffi::CString::new(export).unwrap();
        let f = GetProcAddress(m, name.as_ptr() as *const u8).ok_or_else(std::io::Error::last_os_error)?;
        let f: unsafe extern "system" fn() -> i32 = std::mem::transmute(f);
        let hr = f();
        if hr < 0 { Err(std::io::Error::other(format!("{export}: {hr:#x}"))) } else { Ok(()) }
    }
}
