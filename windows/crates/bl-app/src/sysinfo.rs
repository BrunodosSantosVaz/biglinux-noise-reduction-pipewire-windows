//! The system facts the About window shows and copies into bug reports.

#[derive(Debug, Clone, Default)]
pub struct SysInfo {
    pub os: String,
    pub cpu: String,
    pub cores: usize,
    pub ram_gb: f64,
    pub arch: &'static str,
}

pub fn collect() -> SysInfo {
    SysInfo {
        os: os(),
        cpu: cpu(),
        cores: std::thread::available_parallelism().map_or(0, usize::from),
        ram_gb: ram_bytes() as f64 / (1u64 << 30) as f64,
        arch: std::env::consts::ARCH,
    }
}

#[cfg(windows)]
fn os() -> String {
    use bl_live::reg::{HKEY_LOCAL_MACHINE, Key};
    let Ok(Some(k)) = Key::open(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
        return "Windows".into();
    };
    let build: u32 = k.get_string("CurrentBuild").and_then(|b| b.parse().ok()).unwrap_or(0);
    let mut name = k.get_string("ProductName").unwrap_or_else(|| "Windows".into());
    // Windows 11 still says "Windows 10" in ProductName.
    if build >= 22_000 {
        name = name.replace("Windows 10", "Windows 11");
    }
    let display = k.get_string("DisplayVersion").unwrap_or_default();
    let ubr = k.get_dword("UBR").map(|u| format!(".{u}")).unwrap_or_default();
    format!("{name} {display} (build {build}{ubr})").replace("  ", " ")
}

#[cfg(not(windows))]
fn os() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        })
        .unwrap_or_else(|| std::env::consts::OS.into())
}

#[cfg(windows)]
fn cpu() -> String {
    use bl_live::reg::{HKEY_LOCAL_MACHINE, Key};
    Key::open(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .ok()
        .flatten()
        .and_then(|k| k.get_string("ProcessorNameString"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn cpu() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("model name").map(|v| v.trim_start_matches([' ', '\t', ':']).to_string())))
        .unwrap_or_default()
}

#[cfg(windows)]
fn ram_bytes() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 { m.ullTotalPhys } else { 0 }
    }
}

#[cfg(not(windows))]
fn ram_bytes() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("MemTotal:")?.trim().trim_end_matches(" kB").trim().parse::<u64>().ok()
            })
        })
        .map_or(0, |kb| kb * 1024)
}

#[cfg(test)]
mod tests {
    #[test]
    fn collects_something() {
        let s = super::collect();
        assert!(!s.os.is_empty());
        assert!(s.cores >= 1);
        assert!(s.ram_gb > 0.1);
    }
}
