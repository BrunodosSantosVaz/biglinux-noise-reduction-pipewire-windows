//! Small registry helpers over the Win32 API.

use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE, LUID,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Registry::{
    HKEY, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE, REG_OPTION_BACKUP_RESTORE, REG_OPTION_NON_VOLATILE,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, REG_MULTI_SZ, REG_SZ,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn err(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

/// An open registry key, closed on drop.
pub struct Key(HKEY);

// SAFETY: registry handles may be used from any thread.
unsafe impl Send for Key {}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    pub fn open(root: HKEY, path: &str) -> io::Result<Option<Key>> {
        let mut h: HKEY = null_mut();
        let p = wide(path);
        let r = unsafe { RegOpenKeyExW(root, p.as_ptr(), 0, KEY_READ | KEY_WOW64_64KEY, &mut h) };
        match r {
            ERROR_SUCCESS => Ok(Some(Key(h))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            e => Err(err(e)),
        }
    }

    /// Opens (creating) `path` for writing. Keys the audio service owns deny
    /// administrators write access; with `privileged` the key is then opened
    /// the way backup tools do (SeRestorePrivilege), without touching its ACL.
    pub fn create(root: HKEY, path: &str, privileged: bool) -> io::Result<Key> {
        let p = wide(path);
        let mut h: HKEY = null_mut();
        let access = KEY_READ | KEY_WRITE | KEY_WOW64_64KEY;
        let r = unsafe {
            RegCreateKeyExW(root, p.as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, access, null(), &mut h, null_mut())
        };
        if r == ERROR_SUCCESS {
            return Ok(Key(h));
        }
        if r != ERROR_ACCESS_DENIED || !privileged {
            return Err(err(r));
        }
        enable_privileges(&["SeBackupPrivilege", "SeRestorePrivilege"])?;
        let r = unsafe {
            RegCreateKeyExW(
                root,
                p.as_ptr(),
                0,
                null(),
                REG_OPTION_BACKUP_RESTORE,
                access,
                null(),
                &mut h,
                null_mut(),
            )
        };
        if r == ERROR_SUCCESS { Ok(Key(h)) } else { Err(err(r)) }
    }

    /// A value's type and raw bytes, `None` when it does not exist.
    pub fn get(&self, name: &str) -> io::Result<Option<(u32, Vec<u8>)>> {
        let n = wide(name);
        let mut ty = 0u32;
        let mut len = 0u32;
        let r = unsafe { RegQueryValueExW(self.0, n.as_ptr(), null(), &mut ty, null_mut(), &mut len) };
        match r {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            e => return Err(err(e)),
        }
        let mut buf = vec![0u8; len as usize];
        let r = unsafe { RegQueryValueExW(self.0, n.as_ptr(), null(), &mut ty, buf.as_mut_ptr(), &mut len) };
        if r != ERROR_SUCCESS {
            return Err(err(r));
        }
        buf.truncate(len as usize);
        Ok(Some((ty, buf)))
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        match self.get(name).ok()?? {
            (REG_SZ, b) => Some(parse_sz(&b)),
            _ => None,
        }
    }

    pub fn get_multi(&self, name: &str) -> Option<Vec<String>> {
        match self.get(name).ok()?? {
            (REG_MULTI_SZ, b) => Some(parse_multi_sz(&b)),
            (REG_SZ, b) => Some(vec![parse_sz(&b)]),
            _ => None,
        }
    }

    pub fn get_dword(&self, name: &str) -> Option<u32> {
        match self.get(name).ok()?? {
            (REG_DWORD, b) if b.len() >= 4 => Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            _ => None,
        }
    }

    pub fn set(&self, name: &str, ty: u32, data: &[u8]) -> io::Result<()> {
        let n = wide(name);
        let r = unsafe { RegSetValueExW(self.0, n.as_ptr(), 0, ty, data.as_ptr(), data.len() as u32) };
        if r == ERROR_SUCCESS { Ok(()) } else { Err(err(r)) }
    }

    /// The key's default value when `name` is empty.
    pub fn set_string(&self, name: &str, value: &str) -> io::Result<()> {
        self.set(name, REG_SZ, &sz(value))
    }

    pub fn set_dword(&self, name: &str, value: u32) -> io::Result<()> {
        self.set(name, REG_DWORD, &value.to_le_bytes())
    }

    pub fn delete_value(&self, name: &str) -> io::Result<()> {
        let n = wide(name);
        match unsafe { RegDeleteValueW(self.0, n.as_ptr()) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(err(e)),
        }
    }
}

pub fn delete_tree(root: HKEY, path: &str) -> io::Result<()> {
    let p = wide(path);
    match unsafe { RegDeleteTreeW(root, p.as_ptr()) } {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        e => Err(err(e)),
    }
}

pub fn sz(s: &str) -> Vec<u8> {
    wide(s).iter().flat_map(|u| u.to_le_bytes()).collect()
}

pub fn multi_sz(items: &[String]) -> Vec<u8> {
    let mut w: Vec<u16> = Vec::new();
    for s in items {
        w.extend(s.encode_utf16());
        w.push(0);
    }
    w.push(0);
    w.iter().flat_map(|u| u.to_le_bytes()).collect()
}

fn units(b: &[u8]) -> Vec<u16> {
    b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

pub fn parse_sz(b: &[u8]) -> String {
    let u = units(b);
    let end = u.iter().position(|&c| c == 0).unwrap_or(u.len());
    String::from_utf16_lossy(&u[..end])
}

pub fn parse_multi_sz(b: &[u8]) -> Vec<String> {
    units(b)
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// Enables privileges the process token holds but has off (administrators
/// hold SeBackupPrivilege and SeRestorePrivilege).
pub fn enable_privileges(names: &[&str]) -> io::Result<()> {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut result = Ok(());
        for name in names {
            let mut luid = LUID { LowPart: 0, HighPart: 0 };
            let w = wide(name);
            if LookupPrivilegeValueW(null(), w.as_ptr(), &mut luid) == 0 {
                result = Err(io::Error::last_os_error());
                continue;
            }
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            AdjustTokenPrivileges(token, 0, &tp, 0, null_mut(), null_mut());
            // AdjustTokenPrivileges "succeeds" when the token lacks the privilege.
            let e = io::Error::last_os_error();
            if e.raw_os_error().unwrap_or(0) != 0 {
                result = Err(e);
            }
        }
        CloseHandle(token);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_codecs() {
        assert_eq!(parse_sz(&sz("açaí")), "açaí");
        let l = vec!["{a}".to_string(), "{b}".to_string()];
        assert_eq!(parse_multi_sz(&multi_sz(&l)), l);
        assert!(parse_multi_sz(&multi_sz(&[])).is_empty());
    }
}
