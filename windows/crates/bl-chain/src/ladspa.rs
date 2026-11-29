//! LADSPA host, as PipeWire's `plugin_ladspa.c`: loads a plugin library at run
//! time and drives it through the C ABI. The BigLinux plugins (DFN3, DFN3-LL,
//! DPDFNet, limiter) and the SWH ones are used unchanged, built as `.dll` on
//! Windows and as the system `.so` on Linux.

use crate::plugin::{Dir, Kind, Plugin, PortInfo};
use libloading::Library;
use std::ffi::{CStr, c_char, c_ulong, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Handle = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct RangeHint {
    hint: i32,
    lower: f32,
    upper: f32,
}

#[repr(C)]
struct Descriptor {
    unique_id: c_ulong,
    label: *const c_char,
    properties: i32,
    name: *const c_char,
    maker: *const c_char,
    copyright: *const c_char,
    port_count: c_ulong,
    port_descriptors: *const i32,
    port_names: *const *const c_char,
    port_range_hints: *const RangeHint,
    implementation_data: *mut c_void,
    instantiate: Option<unsafe extern "C" fn(*const Descriptor, c_ulong) -> Handle>,
    connect_port: Option<unsafe extern "C" fn(Handle, c_ulong, *mut f32)>,
    activate: Option<unsafe extern "C" fn(Handle)>,
    run: Option<unsafe extern "C" fn(Handle, c_ulong)>,
    run_adding: Option<unsafe extern "C" fn(Handle, c_ulong)>,
    set_run_adding_gain: Option<unsafe extern "C" fn(Handle, f32)>,
    deactivate: Option<unsafe extern "C" fn(Handle)>,
    cleanup: Option<unsafe extern "C" fn(Handle)>,
}

const PORT_INPUT: i32 = 0x1;
const PORT_AUDIO: i32 = 0x8;
const HINT_BOUNDED_BELOW: i32 = 0x1;
const HINT_BOUNDED_ABOVE: i32 = 0x2;
const HINT_SAMPLE_RATE: i32 = 0x8;
const HINT_LOGARITHMIC: i32 = 0x10;
const HINT_INTEGER: i32 = 0x20;
const HINT_DEFAULT_MASK: i32 = 0x3C0;

type DescriptorFn = unsafe extern "C" fn(c_ulong) -> *const Descriptor;

/// Where plugin libraries are looked up on Windows: the file stem of the
/// Linux path the original code writes, with `.dll`, under these directories.
#[derive(Clone, Debug, Default)]
pub struct SearchPath {
    pub dirs: Vec<PathBuf>,
}

impl SearchPath {
    pub fn resolve(&self, plugin: &str) -> PathBuf {
        let p = Path::new(plugin);
        if cfg!(unix) && p.is_absolute() && p.exists() {
            return p.to_path_buf();
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        // Rust cdylibs for the windows-gnu target drop the `lib` prefix.
        let names = [stem, stem.strip_prefix("lib").unwrap_or(stem)];
        for d in &self.dirs {
            for n in names {
                let c = d.join(Path::new(n).with_extension(std::env::consts::DLL_EXTENSION));
                if c.exists() {
                    return c;
                }
            }
        }
        Path::new(stem).with_extension(std::env::consts::DLL_EXTENSION)
    }
}

/// A loaded library and the descriptor of one label in it.
pub struct Loaded {
    _lib: Arc<Library>,
    desc: *const Descriptor,
    ports: Vec<PortInfo>,
}

// SAFETY: a LADSPA descriptor is immutable static data of a loaded library,
// which `_lib` keeps loaded.
unsafe impl Send for Loaded {}
unsafe impl Sync for Loaded {}

impl Loaded {
    pub fn open(path: &Path, label: &str) -> Result<Self, String> {
        // SAFETY: loading a LADSPA plugin runs its initializers; these are the
        // project's own plugins and the SWH set, which have none with effects.
        let lib = unsafe { Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
        let lib = Arc::new(lib);
        // SAFETY: `ladspa_descriptor` has this signature by the LADSPA spec.
        let f: libloading::Symbol<DescriptorFn> = unsafe { lib.get(b"ladspa_descriptor\0") }
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let mut i = 0;
        loop {
            // SAFETY: the host may call it with increasing indices until null.
            let d = unsafe { f(i) };
            if d.is_null() {
                return Err(format!("{}: no label {label}", path.display()));
            }
            // SAFETY: a non-null descriptor is valid while the library is loaded.
            let dl = unsafe { CStr::from_ptr((*d).label) };
            if dl.to_bytes() == label.as_bytes() {
                // SAFETY: as above.
                let ports = unsafe { port_infos(&*d) };
                return Ok(Self {
                    _lib: lib.clone(),
                    desc: d,
                    ports,
                });
            }
            i += 1;
        }
    }

    pub fn instantiate(&self, rate: u32) -> Result<LadspaPlugin, String> {
        // SAFETY: descriptor valid while `_lib` lives; instantiate by spec.
        let h = unsafe {
            let d = &*self.desc;
            d.instantiate.ok_or("no instantiate")?(self.desc, rate as c_ulong)
        };
        if h.is_null() {
            return Err("instantiate failed".into());
        }
        Ok(LadspaPlugin {
            lib: Loaded {
                _lib: self._lib.clone(),
                desc: self.desc,
                ports: self.ports.clone(),
            },
            h,
            active: false,
        })
    }
}

/// `make_desc` + `get_default` of plugin_ladspa.c.
unsafe fn port_infos(d: &Descriptor) -> Vec<PortInfo> {
    let n = d.port_count as usize;
    let mut out = Vec::with_capacity(n);
    for p in 0..n {
        // SAFETY: arrays of `port_count` entries by the LADSPA spec.
        let (pd, name, h) = unsafe {
            (
                *d.port_descriptors.add(p),
                CStr::from_ptr(*d.port_names.add(p)).to_string_lossy().into_owned(),
                *d.port_range_hints.add(p),
            )
        };
        let dir = if pd & PORT_INPUT != 0 { Dir::In } else { Dir::Out };
        let kind = if pd & PORT_AUDIO != 0 { Kind::Audio } else { Kind::Control };
        let lower = if h.hint & HINT_BOUNDED_BELOW != 0 { h.lower } else { -f32::MAX };
        let upper = if h.hint & HINT_BOUNDED_ABOVE != 0 { h.upper } else { f32::MAX };
        let def = get_default(h.hint, lower, upper);
        out.push(PortInfo {
            name,
            dir,
            kind,
            def,
            min: lower,
            max: upper,
            sample_rate: h.hint & HINT_SAMPLE_RATE != 0,
        });
    }
    out
}

fn get_default(hint: i32, lower: f32, upper: f32) -> f32 {
    let log = hint & HINT_LOGARITHMIC != 0;
    let mix = |wl: f32, wu: f32| {
        if log {
            (lower.ln() * wl + upper.ln() * wu).exp()
        } else {
            lower * wl + upper * wu
        }
    };
    let def = match hint & HINT_DEFAULT_MASK {
        0x40 => lower,
        0x140 => upper,
        0x80 => mix(0.75, 0.25),
        0xC0 => mix(0.5, 0.5),
        0x100 => mix(0.25, 0.75),
        0x200 => 0.0,
        0x240 => 1.0,
        0x280 => 100.0,
        0x2C0 => 440.0,
        _ => {
            if upper == lower {
                upper
            } else {
                (0.5 * upper).max(lower).min(upper)
            }
        }
    };
    if hint & HINT_INTEGER != 0 { def.round() } else { def }
}

/// One LADSPA instance.
pub struct LadspaPlugin {
    lib: Loaded,
    h: Handle,
    active: bool,
}

// SAFETY: a LADSPA instance may be moved between threads between calls; the
// graph only calls it from one thread at a time.
unsafe impl Send for LadspaPlugin {}

impl Plugin for LadspaPlugin {
    fn ports(&self) -> &[PortInfo] {
        &self.lib.ports
    }
    unsafe fn connect_port(&mut self, port: usize, data: *mut f32) {
        // SAFETY: the caller keeps `data` valid, per the trait contract.
        unsafe {
            if let Some(f) = (*self.lib.desc).connect_port {
                f(self.h, port as c_ulong, data);
            }
        }
    }
    fn activate(&mut self) {
        // SAFETY: valid handle; activate by spec.
        unsafe {
            if let Some(f) = (*self.lib.desc).activate {
                f(self.h);
            }
        }
        self.active = true;
    }
    fn run(&mut self, samples: usize) {
        // SAFETY: valid handle with every port connected by the graph.
        unsafe {
            if let Some(f) = (*self.lib.desc).run {
                f(self.h, samples as c_ulong);
            }
        }
    }
}

impl Drop for LadspaPlugin {
    fn drop(&mut self) {
        // SAFETY: valid handle, released exactly once.
        unsafe {
            let d = &*self.lib.desc;
            if self.active
                && let Some(f) = d.deactivate
            {
                f(self.h);
            }
            if let Some(f) = d.cleanup {
                f(self.h);
            }
        }
    }
}
