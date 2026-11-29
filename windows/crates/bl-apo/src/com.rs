//! The COM side of the APO, written out by hand: the audio engine creates
//! APOs *aggregated* (it passes an outer `IUnknown`), which needs a
//! non-delegating `IUnknown` that COM helper crates do not offer.
//!
//! Interfaces: `IAudioProcessingObject`, `IAudioProcessingObjectRT`,
//! `IAudioProcessingObjectConfiguration`, `IAudioSystemEffects` and
//! `IAudioSystemEffects2` (an SFX with no user-visible sub-effects).

use crate::runtime::{self, Live};
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};

type Hresult = i32;

const fn hr(v: u32) -> Hresult {
    v as i32
}

const S_OK: Hresult = 0;
const S_FALSE: Hresult = 1;
const E_NOINTERFACE: Hresult = hr(0x8000_4002);
const E_POINTER: Hresult = hr(0x8000_4003);
const E_FAIL: Hresult = hr(0x8000_4005);
const E_OUTOFMEMORY: Hresult = hr(0x8007_000E);
const CLASS_E_NOAGGREGATION: Hresult = hr(0x8004_0110);
const CLASS_E_CLASSNOTAVAILABLE: Hresult = hr(0x8004_0111);
const SELFREG_E_CLASS: Hresult = hr(0x8004_0201);
const APOERR_FORMAT_NOT_SUPPORTED: Hresult = hr(0x887D_0003);
const APOERR_ALREADY_UNLOCKED: Hresult = hr(0x887D_0006);
const APOERR_NUM_CONNECTIONS_INVALID: Hresult = hr(0x887D_0007);
const APOERR_INVALID_CONNECTION_FORMAT: Hresult = hr(0x887D_0009);
const APOERR_APO_LOCKED: Hresult = hr(0x887D_000A);

/// APO_FLAG_DEFAULT: input and output share rate, channels and sample size.
const APO_FLAG_DEFAULT: i32 = 0x0E;
const BUFFER_VALID: i32 = 1;
const BUFFER_SILENT: i32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Guid {
    pub d1: u32,
    pub d2: u16,
    pub d3: u16,
    pub d4: [u8; 8],
}

impl Guid {
    pub const fn from_u128(v: u128) -> Self {
        Self { d1: (v >> 96) as u32, d2: (v >> 80) as u16, d3: (v >> 64) as u16, d4: (v as u64).to_be_bytes() }
    }
}

/// Must match `bl_live::fx::CLSID`.
pub const CLSID_FILTRAR_RUIDOS_APO: Guid = Guid::from_u128(0x5D482C31_FCDD_426F_80AD_2496ABD91BE3);
pub const IID_IUNKNOWN: Guid = Guid::from_u128(0x00000000_0000_0000_C000_000000000046);
pub const IID_ICLASSFACTORY: Guid = Guid::from_u128(0x00000001_0000_0000_C000_000000000046);
pub const IID_IAUDIOPROCESSINGOBJECT: Guid = Guid::from_u128(0xfd7f2b29_24d0_4b5c_b177_592c39f9ca10);
pub const IID_IAUDIOPROCESSINGOBJECTRT: Guid = Guid::from_u128(0x9e1d6a6d_ddbc_4e95_a4c7_ad64ba37846c);
pub const IID_IAUDIOPROCESSINGOBJECTCONFIGURATION: Guid = Guid::from_u128(0x0e5ed805_aba6_49c3_8f9a_2b8c889c4fa8);
pub const IID_IAUDIOSYSTEMEFFECTS: Guid = Guid::from_u128(0x5fa00f27_add6_499a_8a9d_6b98521fa75b);
pub const IID_IAUDIOSYSTEMEFFECTS2: Guid = Guid::from_u128(0xbafe99d2_7436_44ce_9e0e_4d89afbfff56);
pub const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: Guid = Guid::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

// ── Vtables ───────────────────────────────────────────────────────────────

type Qi = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult;
type Ref = unsafe extern "system" fn(*mut c_void) -> u32;

#[repr(C)]
pub struct UnkVtbl {
    pub qi: Qi,
    pub add_ref: Ref,
    pub release: Ref,
}

#[repr(C)]
pub struct ApoVtbl {
    pub unk: UnkVtbl,
    pub reset: unsafe extern "system" fn(*mut c_void) -> Hresult,
    pub get_latency: unsafe extern "system" fn(*mut c_void, *mut i64) -> Hresult,
    pub get_registration_properties: unsafe extern "system" fn(*mut c_void, *mut *mut RegProperties) -> Hresult,
    pub initialize: unsafe extern "system" fn(*mut c_void, u32, *const u8) -> Hresult,
    pub is_input_format_supported:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *mut *mut c_void) -> Hresult,
    pub is_output_format_supported:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *mut *mut c_void) -> Hresult,
    pub get_input_channel_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> Hresult,
}

#[repr(C)]
pub struct RtVtbl {
    pub unk: UnkVtbl,
    pub apo_process:
        unsafe extern "system" fn(*mut c_void, u32, *const *const ConnectionProperty, u32, *mut *mut ConnectionProperty),
    pub calc_input_frames: unsafe extern "system" fn(*mut c_void, u32) -> u32,
    pub calc_output_frames: unsafe extern "system" fn(*mut c_void, u32) -> u32,
}

#[repr(C)]
pub struct CfgVtbl {
    pub unk: UnkVtbl,
    pub lock_for_process: unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const *const ConnectionDescriptor,
        u32,
        *const *const ConnectionDescriptor,
    ) -> Hresult,
    pub unlock_for_process: unsafe extern "system" fn(*mut c_void) -> Hresult,
}

#[repr(C)]
pub struct SfxVtbl {
    pub unk: UnkVtbl,
    pub get_effects_list: unsafe extern "system" fn(*mut c_void, *mut *mut Guid, *mut u32, *mut c_void) -> Hresult,
}

#[repr(C)]
pub struct ClassFactoryVtbl {
    pub unk: UnkVtbl,
    pub create_instance: unsafe extern "system" fn(*mut c_void, *mut c_void, *const Guid, *mut *mut c_void) -> Hresult,
    pub lock_server: unsafe extern "system" fn(*mut c_void, i32) -> Hresult,
}

/// IAudioMediaType (only the call the APO makes).
#[repr(C)]
pub struct MediaTypeVtbl {
    pub unk: UnkVtbl,
    pub is_compressed_format: usize,
    pub is_equal: usize,
    pub get_audio_format: usize,
    pub get_uncompressed_audio_format: unsafe extern "system" fn(*mut c_void, *mut UncompressedFormat) -> Hresult,
}

#[repr(C)]
pub struct DeviceCollectionVtbl {
    pub unk: UnkVtbl,
    pub get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> Hresult,
    pub item: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> Hresult,
}

#[repr(C)]
pub struct DeviceVtbl {
    pub unk: UnkVtbl,
    pub activate: usize,
    pub open_property_store: usize,
    pub get_id: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> Hresult,
    pub get_state: usize,
}

// ── Structures ────────────────────────────────────────────────────────────

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UncompressedFormat {
    pub format_type: Guid,
    pub samples_per_frame: u32,
    pub bytes_per_sample_container: u32,
    pub valid_bits_per_sample: u32,
    pub frames_per_second: f32,
    pub channel_mask: u32,
}

#[repr(C)]
pub struct ConnectionDescriptor {
    pub kind: i32,
    pub buffer: usize,
    pub max_frame_count: u32,
    pub format: *mut c_void,
    pub signature: u32,
}

#[repr(C)]
pub struct ConnectionProperty {
    pub buffer: usize,
    pub valid_frame_count: u32,
    pub buffer_flags: i32,
    pub signature: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RegProperties {
    pub clsid: Guid,
    pub flags: i32,
    pub friendly_name: [u16; 256],
    pub copyright: [u16; 256],
    pub major_version: u32,
    pub minor_version: u32,
    pub min_input_connections: u32,
    pub max_input_connections: u32,
    pub min_output_connections: u32,
    pub max_output_connections: u32,
    pub max_instances: u32,
    pub num_apo_interfaces: u32,
    pub apo_interfaces: [Guid; 1],
}

/// APOInitSystemEffects; APOInitSystemEffects2 continues after it.
#[repr(C)]
pub struct InitSystemEffects {
    pub cb_size: u32,
    pub clsid: Guid,
    pub endpoint_properties: *mut c_void,
    pub system_effects_properties: *mut c_void,
    pub reserved: *mut c_void,
    pub device_collection: *mut c_void,
}

// ── COM call helpers ──────────────────────────────────────────────────────

unsafe fn vtbl<T>(p: *mut c_void) -> &'static T {
    unsafe { &**(p as *const *const T) }
}

unsafe fn add_ref(p: *mut c_void) -> u32 {
    unsafe { (vtbl::<UnkVtbl>(p).add_ref)(p) }
}

unsafe fn release(p: *mut c_void) -> u32 {
    unsafe { (vtbl::<UnkVtbl>(p).release)(p) }
}

unsafe fn format_of(media_type: *mut c_void) -> Option<UncompressedFormat> {
    if media_type.is_null() {
        return None;
    }
    let mut f = UncompressedFormat::default();
    let r = unsafe { (vtbl::<MediaTypeVtbl>(media_type).get_uncompressed_audio_format)(media_type, &mut f) };
    (r >= 0).then_some(f)
}

/// 32-bit float, the engine's format between effects.
pub fn supported(f: &UncompressedFormat) -> bool {
    f.format_type == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
        && f.bytes_per_sample_container == 4
        && (1..=32).contains(&f.samples_per_frame)
        && (8_000.0..=384_000.0).contains(&f.frames_per_second)
}

fn same(a: &UncompressedFormat, b: &UncompressedFormat) -> bool {
    a.format_type == b.format_type
        && a.samples_per_frame == b.samples_per_frame
        && a.bytes_per_sample_container == b.bytes_per_sample_container
        && a.frames_per_second == b.frames_per_second
}

/// The endpoint id of the last device of an APOInitSystemEffects collection
/// (the audio endpoint the effect is attached to).
unsafe fn endpoint_id(collection: *mut c_void) -> Option<String> {
    if collection.is_null() {
        return None;
    }
    unsafe {
        let c = vtbl::<DeviceCollectionVtbl>(collection);
        let mut n = 0u32;
        if (c.get_count)(collection, &mut n) < 0 || n == 0 {
            return None;
        }
        let mut dev = null_mut();
        if (c.item)(collection, n - 1, &mut dev) < 0 || dev.is_null() {
            return None;
        }
        let mut id: *mut u16 = null_mut();
        let ok = (vtbl::<DeviceVtbl>(dev).get_id)(dev, &mut id) >= 0 && !id.is_null();
        let out = ok.then(|| {
            let len = (0..).take_while(|&i| *id.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(id, len))
        });
        if !id.is_null() {
            windows_sys::Win32::System::Com::CoTaskMemFree(id as *const c_void);
        }
        release(dev);
        out
    }
}

// ── The APO object ────────────────────────────────────────────────────────

#[repr(C)]
struct Apo {
    nd: &'static UnkVtbl,
    apo: &'static ApoVtbl,
    rt: &'static RtVtbl,
    cfg: &'static CfgVtbl,
    sfx: &'static SfxVtbl,
    refs: AtomicU32,
    /// The controlling IUnknown: the aggregating object, or our own `nd`.
    outer: *mut c_void,
    endpoint: Mutex<String>,
    channels: AtomicU32,
    latency_hns: AtomicI64,
    locked: AtomicBool,
    /// Owned by the audio thread between LockForProcess and UnlockForProcess.
    live: UnsafeCell<Option<Live>>,
}

// SAFETY: `live` is only touched by LockForProcess/UnlockForProcess (which
// the engine never runs concurrently with APOProcess) and by APOProcess.
unsafe impl Sync for Apo {}
unsafe impl Send for Apo {}

static OBJECTS: AtomicU32 = AtomicU32::new(0);

const OFF_ND: usize = offset_of!(Apo, nd);
const OFF_APO: usize = offset_of!(Apo, apo);
const OFF_RT: usize = offset_of!(Apo, rt);
const OFF_CFG: usize = offset_of!(Apo, cfg);
const OFF_SFX: usize = offset_of!(Apo, sfx);

unsafe fn obj<'a, const OFF: usize>(this: *mut c_void) -> &'a Apo {
    unsafe { &*((this as *mut u8).sub(OFF) as *const Apo) }
}

fn iface(o: &Apo, off: usize) -> *mut c_void {
    (o as *const Apo as *mut u8).wrapping_add(off) as *mut c_void
}

// Delegating IUnknown of every interface: everything goes to the outer object.
unsafe extern "system" fn d_qi<const OFF: usize>(this: *mut c_void, riid: *const Guid, ppv: *mut *mut c_void) -> Hresult {
    unsafe {
        let outer = obj::<OFF>(this).outer;
        (vtbl::<UnkVtbl>(outer).qi)(outer, riid, ppv)
    }
}
unsafe extern "system" fn d_add_ref<const OFF: usize>(this: *mut c_void) -> u32 {
    unsafe { add_ref(obj::<OFF>(this).outer) }
}
unsafe extern "system" fn d_release<const OFF: usize>(this: *mut c_void) -> u32 {
    unsafe { release(obj::<OFF>(this).outer) }
}
const fn unk<const OFF: usize>() -> UnkVtbl {
    UnkVtbl { qi: d_qi::<OFF>, add_ref: d_add_ref::<OFF>, release: d_release::<OFF> }
}

// Non-delegating IUnknown: the object's own identity and lifetime.
unsafe extern "system" fn nd_qi(this: *mut c_void, riid: *const Guid, ppv: *mut *mut c_void) -> Hresult {
    unsafe {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        *ppv = null_mut();
        let o = obj::<OFF_ND>(this);
        let riid = *riid;
        if riid == IID_IUNKNOWN {
            *ppv = this;
            nd_add_ref(this);
            return S_OK;
        }
        let off = if riid == IID_IAUDIOPROCESSINGOBJECT {
            OFF_APO
        } else if riid == IID_IAUDIOPROCESSINGOBJECTRT {
            OFF_RT
        } else if riid == IID_IAUDIOPROCESSINGOBJECTCONFIGURATION {
            OFF_CFG
        } else if riid == IID_IAUDIOSYSTEMEFFECTS || riid == IID_IAUDIOSYSTEMEFFECTS2 {
            OFF_SFX
        } else {
            return E_NOINTERFACE;
        };
        let p = iface(o, off);
        add_ref(p);
        *ppv = p;
        S_OK
    }
}
unsafe extern "system" fn nd_add_ref(this: *mut c_void) -> u32 {
    unsafe { obj::<OFF_ND>(this).refs.fetch_add(1, Ordering::AcqRel) + 1 }
}
unsafe extern "system" fn nd_release(this: *mut c_void) -> u32 {
    unsafe {
        let o = obj::<OFF_ND>(this);
        let n = o.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if n == 0 {
            drop(Box::from_raw(o as *const Apo as *mut Apo));
            OBJECTS.fetch_sub(1, Ordering::AcqRel);
        }
        n
    }
}

static ND_VTBL: UnkVtbl = UnkVtbl { qi: nd_qi, add_ref: nd_add_ref, release: nd_release };

// IAudioProcessingObject
unsafe extern "system" fn apo_reset(_this: *mut c_void) -> Hresult {
    S_OK
}
unsafe extern "system" fn apo_get_latency(this: *mut c_void, out: *mut i64) -> Hresult {
    unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        *out = obj::<OFF_APO>(this).latency_hns.load(Ordering::Relaxed);
        S_OK
    }
}
fn utf16_256(s: &str) -> [u16; 256] {
    let mut a = [0u16; 256];
    for (d, c) in a.iter_mut().take(255).zip(s.encode_utf16()) {
        *d = c;
    }
    a
}
pub fn registration_properties() -> RegProperties {
    let mut ver = env!("CARGO_PKG_VERSION").split('.').map(|v| v.parse::<u32>().unwrap_or(0));
    RegProperties {
        clsid: CLSID_FILTRAR_RUIDOS_APO,
        flags: APO_FLAG_DEFAULT,
        friendly_name: utf16_256(FRIENDLY_NAME),
        copyright: utf16_256(COPYRIGHT),
        major_version: ver.next().unwrap_or(0),
        minor_version: ver.next().unwrap_or(0),
        min_input_connections: 1,
        max_input_connections: 1,
        min_output_connections: 1,
        max_output_connections: 1,
        max_instances: u32::MAX,
        num_apo_interfaces: 1,
        apo_interfaces: [IID_IAUDIOPROCESSINGOBJECT],
    }
}
unsafe extern "system" fn apo_get_registration_properties(_this: *mut c_void, out: *mut *mut RegProperties) -> Hresult {
    unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        let p = windows_sys::Win32::System::Com::CoTaskMemAlloc(size_of::<RegProperties>()) as *mut RegProperties;
        if p.is_null() {
            *out = null_mut();
            return E_OUTOFMEMORY;
        }
        p.write(registration_properties());
        *out = p;
        S_OK
    }
}
unsafe extern "system" fn apo_initialize(this: *mut c_void, size: u32, data: *const u8) -> Hresult {
    unsafe {
        let o = obj::<OFF_APO>(this);
        if !data.is_null() && size as usize >= size_of::<InitSystemEffects>() {
            let init = &*(data as *const InitSystemEffects);
            if let Some(id) = endpoint_id(init.device_collection) {
                *o.endpoint.lock().unwrap_or_else(|e| e.into_inner()) = id;
            }
        }
        S_OK
    }
}
unsafe fn format_supported(opposite: *mut c_void, requested: *mut c_void, supported_out: *mut *mut c_void) -> Hresult {
    unsafe {
        if requested.is_null() || supported_out.is_null() {
            return E_POINTER;
        }
        *supported_out = null_mut();
        let Some(req) = format_of(requested) else {
            return APOERR_FORMAT_NOT_SUPPORTED;
        };
        let matches = match format_of(opposite) {
            Some(opp) => same(&opp, &req),
            None => true,
        };
        if supported(&req) && matches {
            add_ref(requested);
            *supported_out = requested;
            S_OK
        } else {
            APOERR_FORMAT_NOT_SUPPORTED
        }
    }
}
unsafe extern "system" fn apo_is_input_format_supported(
    _this: *mut c_void,
    opposite: *mut c_void,
    requested: *mut c_void,
    supported_out: *mut *mut c_void,
) -> Hresult {
    unsafe { format_supported(opposite, requested, supported_out) }
}
unsafe extern "system" fn apo_is_output_format_supported(
    _this: *mut c_void,
    opposite: *mut c_void,
    requested: *mut c_void,
    supported_out: *mut *mut c_void,
) -> Hresult {
    unsafe { format_supported(opposite, requested, supported_out) }
}
unsafe extern "system" fn apo_get_input_channel_count(this: *mut c_void, out: *mut u32) -> Hresult {
    unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        *out = obj::<OFF_APO>(this).channels.load(Ordering::Relaxed);
        S_OK
    }
}

static APO_VTBL: ApoVtbl = ApoVtbl {
    unk: unk::<OFF_APO>(),
    reset: apo_reset,
    get_latency: apo_get_latency,
    get_registration_properties: apo_get_registration_properties,
    initialize: apo_initialize,
    is_input_format_supported: apo_is_input_format_supported,
    is_output_format_supported: apo_is_output_format_supported,
    get_input_channel_count: apo_get_input_channel_count,
};

// IAudioProcessingObjectRT
unsafe extern "system" fn rt_apo_process(
    this: *mut c_void,
    n_in: u32,
    ins: *const *const ConnectionProperty,
    n_out: u32,
    outs: *mut *mut ConnectionProperty,
) {
    unsafe {
        let o = obj::<OFF_RT>(this);
        if !o.locked.load(Ordering::Acquire) || n_in < 1 || n_out < 1 || ins.is_null() || outs.is_null() {
            return;
        }
        let (Some(inp), Some(out)) = ((*ins).as_ref(), (*outs).as_mut()) else {
            return;
        };
        let Some(live) = (*o.live.get()).as_mut() else {
            return;
        };
        let ch = live.channels();
        let n = inp.valid_frame_count as usize;
        if inp.buffer == 0 || out.buffer == 0 {
            return;
        }
        let same_buffer = inp.buffer == out.buffer;
        let input = (inp.buffer_flags != BUFFER_SILENT)
            .then(|| std::slice::from_raw_parts(inp.buffer as *const f32, n * ch));
        let output = std::slice::from_raw_parts_mut(out.buffer as *mut f32, n * ch);
        live.process(input, output, same_buffer);
        out.valid_frame_count = n as u32;
        out.buffer_flags = BUFFER_VALID;
    }
}
unsafe extern "system" fn rt_calc_frames(_this: *mut c_void, n: u32) -> u32 {
    n
}

static RT_VTBL: RtVtbl = RtVtbl {
    unk: unk::<OFF_RT>(),
    apo_process: rt_apo_process,
    calc_input_frames: rt_calc_frames,
    calc_output_frames: rt_calc_frames,
};

// IAudioProcessingObjectConfiguration
unsafe extern "system" fn cfg_lock_for_process(
    this: *mut c_void,
    n_in: u32,
    ins: *const *const ConnectionDescriptor,
    n_out: u32,
    outs: *const *const ConnectionDescriptor,
) -> Hresult {
    unsafe {
        let o = obj::<OFF_CFG>(this);
        if o.locked.load(Ordering::Acquire) {
            return APOERR_APO_LOCKED;
        }
        if n_in != 1 || n_out != 1 || ins.is_null() || outs.is_null() {
            return APOERR_NUM_CONNECTIONS_INVALID;
        }
        let (Some(i), Some(out)) = ((*ins).as_ref(), (*outs).as_ref()) else {
            return E_POINTER;
        };
        let (Some(fi), Some(fo)) = (format_of(i.format), format_of(out.format)) else {
            return APOERR_INVALID_CONNECTION_FORMAT;
        };
        if !supported(&fi) || !same(&fi, &fo) {
            return APOERR_INVALID_CONNECTION_FORMAT;
        }
        let rate = fi.frames_per_second.round() as u32;
        let channels = fi.samples_per_frame as usize;
        let max_frames = i.max_frame_count as usize;
        let endpoint = bl_live::shared::endpoint_key(&o.endpoint.lock().unwrap_or_else(|e| e.into_inner()));
        let Ok(live) = std::panic::catch_unwind(|| Live::start(rate, channels, max_frames, endpoint)) else {
            return E_FAIL;
        };
        o.latency_hns.store(live.latency_hns(), Ordering::Relaxed);
        o.channels.store(channels as u32, Ordering::Relaxed);
        *o.live.get() = Some(live);
        o.locked.store(true, Ordering::Release);
        S_OK
    }
}
unsafe extern "system" fn cfg_unlock_for_process(this: *mut c_void) -> Hresult {
    unsafe {
        let o = obj::<OFF_CFG>(this);
        if !o.locked.swap(false, Ordering::AcqRel) {
            return APOERR_ALREADY_UNLOCKED;
        }
        drop((*o.live.get()).take());
        S_OK
    }
}

static CFG_VTBL: CfgVtbl = CfgVtbl {
    unk: unk::<OFF_CFG>(),
    lock_for_process: cfg_lock_for_process,
    unlock_for_process: cfg_unlock_for_process,
};

// IAudioSystemEffects2: no sub-effects to list.
unsafe extern "system" fn sfx_get_effects_list(
    _this: *mut c_void,
    ids: *mut *mut Guid,
    count: *mut u32,
    _event: *mut c_void,
) -> Hresult {
    unsafe {
        if ids.is_null() || count.is_null() {
            return E_POINTER;
        }
        *ids = null_mut();
        *count = 0;
        S_OK
    }
}

static SFX_VTBL: SfxVtbl = SfxVtbl { unk: unk::<OFF_SFX>(), get_effects_list: sfx_get_effects_list };

/// Creates an APO, aggregated in `outer` when it is not null.
unsafe fn create(outer: *mut c_void, riid: *const Guid, ppv: *mut *mut c_void) -> Hresult {
    unsafe {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        *ppv = null_mut();
        if !outer.is_null() && *riid != IID_IUNKNOWN {
            return CLASS_E_NOAGGREGATION;
        }
        let p = Box::into_raw(Box::new(Apo {
            nd: &ND_VTBL,
            apo: &APO_VTBL,
            rt: &RT_VTBL,
            cfg: &CFG_VTBL,
            sfx: &SFX_VTBL,
            refs: AtomicU32::new(1),
            outer: null_mut(),
            endpoint: Mutex::new(String::new()),
            channels: AtomicU32::new(0),
            latency_hns: AtomicI64::new(0),
            locked: AtomicBool::new(false),
            live: UnsafeCell::new(None),
        }));
        OBJECTS.fetch_add(1, Ordering::AcqRel);
        let nd = p as *mut c_void; // `nd` is the first field
        (*p).outer = if outer.is_null() { nd } else { outer };
        let r = nd_qi(nd, riid, ppv);
        nd_release(nd);
        r
    }
}

// ── Class factory and DLL exports ─────────────────────────────────────────

#[repr(C)]
struct ClassFactory {
    vtbl: &'static ClassFactoryVtbl,
}

unsafe extern "system" fn cf_qi(this: *mut c_void, riid: *const Guid, ppv: *mut *mut c_void) -> Hresult {
    unsafe {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        if *riid == IID_IUNKNOWN || *riid == IID_ICLASSFACTORY {
            *ppv = this;
            S_OK
        } else {
            *ppv = null_mut();
            E_NOINTERFACE
        }
    }
}
unsafe extern "system" fn cf_add_ref(_this: *mut c_void) -> u32 {
    2
}
unsafe extern "system" fn cf_release(_this: *mut c_void) -> u32 {
    1
}
unsafe extern "system" fn cf_create_instance(
    _this: *mut c_void,
    outer: *mut c_void,
    riid: *const Guid,
    ppv: *mut *mut c_void,
) -> Hresult {
    unsafe { create(outer, riid, ppv) }
}
unsafe extern "system" fn cf_lock_server(_this: *mut c_void, _lock: i32) -> Hresult {
    S_OK
}

static CLASS_FACTORY_VTBL: ClassFactoryVtbl = ClassFactoryVtbl {
    unk: UnkVtbl { qi: cf_qi, add_ref: cf_add_ref, release: cf_release },
    create_instance: cf_create_instance,
    lock_server: cf_lock_server,
};
static CLASS_FACTORY: ClassFactory = ClassFactory { vtbl: &CLASS_FACTORY_VTBL };

/// # Safety
/// COM entry point: pointers as COM passes them.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(clsid: *const Guid, riid: *const Guid, ppv: *mut *mut c_void) -> Hresult {
    unsafe {
        if ppv.is_null() || clsid.is_null() {
            return E_POINTER;
        }
        *ppv = null_mut();
        if *clsid != CLSID_FILTRAR_RUIDOS_APO {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        cf_qi(&CLASS_FACTORY as *const ClassFactory as *mut c_void, riid, ppv)
    }
}

/// Never unloaded: the audio engine keeps the DLL for its lifetime, and the
/// plugin libraries it loaded stay with it.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> Hresult {
    S_FALSE
}

const FRIENDLY_NAME: &str = "Filtrar ruídos (redução de ruído do BigLinux)";
const COPYRIGHT: &str = "GPL-3.0-or-later — BigLinux e Bruno dos Santos Vaz";

fn register() -> std::io::Result<()> {
    use bl_live::reg::{HKEY_LOCAL_MACHINE as HKLM, Key};
    let clsid = bl_live::fx::CLSID;
    let dll = runtime::module_path();
    let k = Key::create(HKLM, &format!(r"SOFTWARE\Classes\CLSID\{clsid}"), false)?;
    k.set_string("", FRIENDLY_NAME)?;
    let k = Key::create(HKLM, &format!(r"SOFTWARE\Classes\CLSID\{clsid}\InprocServer32"), false)?;
    k.set_string("", &dll.to_string_lossy())?;
    k.set_string("ThreadingModel", "Both")?;
    let p = registration_properties();
    let k = Key::create(HKLM, &format!(r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\{clsid}"), false)?;
    k.set_string("FriendlyName", FRIENDLY_NAME)?;
    k.set_string("Copyright", COPYRIGHT)?;
    k.set_dword("MajorVersion", p.major_version)?;
    k.set_dword("MinorVersion", p.minor_version)?;
    k.set_dword("Flags", p.flags as u32)?;
    k.set_dword("MinInputConnections", p.min_input_connections)?;
    k.set_dword("MaxInputConnections", p.max_input_connections)?;
    k.set_dword("MinOutputConnections", p.min_output_connections)?;
    k.set_dword("MaxOutputConnections", p.max_output_connections)?;
    k.set_dword("MaxInstances", p.max_instances)?;
    k.set_dword("NumAPOInterfaces", 1)?;
    k.set_string("APOInterface0", "{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}")?;
    Ok(())
}

fn unregister() -> std::io::Result<()> {
    use bl_live::reg::{HKEY_LOCAL_MACHINE as HKLM, delete_tree};
    let clsid = bl_live::fx::CLSID;
    delete_tree(HKLM, &format!(r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\{clsid}"))?;
    delete_tree(HKLM, &format!(r"SOFTWARE\Classes\CLSID\{clsid}"))
}

#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> Hresult {
    if register().is_ok() { S_OK } else { SELFREG_E_CLASS }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> Hresult {
    if unregister().is_ok() { S_OK } else { SELFREG_E_CLASS }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clsid_matches_the_registry_string() {
        let g = CLSID_FILTRAR_RUIDOS_APO;
        let s = format!(
            "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{}}}",
            g.d1,
            g.d2,
            g.d3,
            g.d4[0],
            g.d4[1],
            g.d4[2..].iter().map(|b| format!("{b:02X}")).collect::<String>()
        );
        assert_eq!(s, bl_live::fx::CLSID);
    }
}
