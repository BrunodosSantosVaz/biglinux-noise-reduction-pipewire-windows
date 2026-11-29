//! Loads the APO DLL the way the Windows audio engine does — `DllGetClassObject`,
//! an aggregated `CreateInstance`, format negotiation, `LockForProcess` and
//! `APOProcess` — and checks that it filters the noisy speech clip, follows
//! settings changes live and reports its status.
//!
//! `BL_APO_DLL` points at `filtrar_ruidos_apo.dll` (the CI passes the one in
//! `dist\`, with `ladspa\` and `models\` beside it); `BL_TESTDATA` at the
//! folder holding `speech.pcm`.
#![cfg(windows)]

use bl_core::config::{AppSettings, NoiseModel};
use filtrar_ruidos_apo::com::*;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const S_OK: i32 = 0;
const CLASS_E_CLASSNOTAVAILABLE: i32 = 0x8004_0111_u32 as i32;
const APOERR_FORMAT_NOT_SUPPORTED: i32 = 0x887D_0003_u32 as i32;
const APOERR_ALREADY_UNLOCKED: i32 = 0x887D_0006_u32 as i32;
const BUFFER_VALID: i32 = 1;

type GetClassObject = unsafe extern "system" fn(*const Guid, *const Guid, *mut *mut c_void) -> i32;
type NoArgs = unsafe extern "system" fn() -> i32;

fn dll_path() -> String {
    std::env::var("BL_APO_DLL").expect("BL_APO_DLL = path of filtrar_ruidos_apo.dll")
}

fn proc_addr(name: &str) -> usize {
    let wide: Vec<u16> = dll_path().encode_utf16().chain(Some(0)).collect();
    let m = unsafe { LoadLibraryW(wide.as_ptr()) };
    assert!(!m.is_null(), "LoadLibrary {}", dll_path());
    let c = std::ffi::CString::new(name).unwrap();
    let f = unsafe { GetProcAddress(m, c.as_ptr() as *const u8) };
    f.expect(name) as usize
}

unsafe fn vt<T>(p: *mut c_void) -> &'static T {
    unsafe { &**(p as *const *const T) }
}

unsafe fn qi(p: *mut c_void, iid: &Guid) -> Result<*mut c_void, i32> {
    let mut out = null_mut();
    let r = unsafe { (vt::<UnkVtbl>(p).qi)(p, iid, &mut out) };
    if r == S_OK { Ok(out) } else { Err(r) }
}

unsafe fn release(p: *mut c_void) -> u32 {
    unsafe { (vt::<UnkVtbl>(p).release)(p) }
}

fn factory() -> *mut c_void {
    let get: GetClassObject = unsafe { std::mem::transmute(proc_addr("DllGetClassObject")) };
    let mut f = null_mut();
    let wrong = Guid::from_u128(1);
    assert_eq!(unsafe { get(&wrong, &IID_ICLASSFACTORY, &mut f) }, CLASS_E_CLASSNOTAVAILABLE);
    assert_eq!(unsafe { get(&CLSID_FILTRAR_RUIDOS_APO, &IID_ICLASSFACTORY, &mut f) }, S_OK);
    f
}

unsafe fn create(outer: *mut c_void, iid: &Guid) -> Result<*mut c_void, i32> {
    let f = factory();
    let mut out = null_mut();
    let r = unsafe { (vt::<ClassFactoryVtbl>(f).create_instance)(f, outer, iid, &mut out) };
    if r == S_OK { Ok(out) } else { Err(r) }
}

// ── A fake IAudioMediaType ────────────────────────────────────────────────

#[repr(C)]
struct MediaType {
    vtbl: &'static MediaTypeVtbl,
    format: UncompressedFormat,
    refs: AtomicU32,
}

unsafe extern "system" fn mt_qi(this: *mut c_void, _: *const Guid, out: *mut *mut c_void) -> i32 {
    unsafe {
        *out = this;
        mt_add_ref(this);
    }
    S_OK
}
unsafe extern "system" fn mt_add_ref(this: *mut c_void) -> u32 {
    unsafe { (*(this as *mut MediaType)).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "system" fn mt_release(this: *mut c_void) -> u32 {
    unsafe { (*(this as *mut MediaType)).refs.fetch_sub(1, Ordering::Relaxed) - 1 }
}
unsafe extern "system" fn mt_uncompressed(this: *mut c_void, out: *mut UncompressedFormat) -> i32 {
    unsafe { *out = (*(this as *mut MediaType)).format };
    S_OK
}
static MT_VTBL: MediaTypeVtbl = MediaTypeVtbl {
    unk: UnkVtbl { qi: mt_qi, add_ref: mt_add_ref, release: mt_release },
    is_compressed_format: 0,
    is_equal: 0,
    get_audio_format: 0,
    get_uncompressed_audio_format: mt_uncompressed,
};

fn media_type(rate: f32, channels: u32, float: bool) -> *mut c_void {
    let format = UncompressedFormat {
        format_type: if float { KSDATAFORMAT_SUBTYPE_IEEE_FLOAT } else { Guid::from_u128(0x00000001_0000_0010_8000_00aa00389b71) },
        samples_per_frame: channels,
        bytes_per_sample_container: if float { 4 } else { 2 },
        valid_bits_per_sample: if float { 32 } else { 16 },
        frames_per_second: rate,
        channel_mask: 0,
    };
    Box::into_raw(Box::new(MediaType { vtbl: &MT_VTBL, format, refs: AtomicU32::new(1) })) as *mut c_void
}

// ── A fake aggregating outer object ───────────────────────────────────────

#[repr(C)]
struct Outer {
    vtbl: &'static UnkVtbl,
    inner: *mut c_void,
    refs: AtomicU32,
}
unsafe extern "system" fn outer_qi(this: *mut c_void, iid: *const Guid, out: *mut *mut c_void) -> i32 {
    unsafe {
        if *iid == IID_IUNKNOWN {
            *out = this;
            outer_add_ref(this);
            return S_OK;
        }
        let inner = (*(this as *mut Outer)).inner;
        (vt::<UnkVtbl>(inner).qi)(inner, iid, out)
    }
}
unsafe extern "system" fn outer_add_ref(this: *mut c_void) -> u32 {
    unsafe { (*(this as *mut Outer)).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "system" fn outer_release(this: *mut c_void) -> u32 {
    unsafe { (*(this as *mut Outer)).refs.fetch_sub(1, Ordering::Relaxed) - 1 }
}
static OUTER_VTBL: UnkVtbl = UnkVtbl { qi: outer_qi, add_ref: outer_add_ref, release: outer_release };

// ── Audio helpers ─────────────────────────────────────────────────────────

const SR: usize = 48_000;

fn speech() -> Vec<f32> {
    let dir = std::env::var("BL_TESTDATA").expect("BL_TESTDATA = folder with speech.pcm");
    std::fs::read(format!("{dir}/speech.pcm"))
        .expect("speech.pcm")
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
        .collect()
}

/// 2 s of noise, the speech over noise, 1 s of noise (48 kHz mono).
fn noisy() -> Vec<f32> {
    let s = speech();
    let mut x = vec![0.0f32; 2 * SR];
    x.extend(&s);
    x.extend(vec![0.0f32; SR]);
    let mut seed = 0x1234_5678u32;
    for v in x.iter_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *v += ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.06;
    }
    x
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

struct Locked {
    apo: *mut c_void,
    rt: *mut c_void,
    cfg: *mut c_void,
    channels: usize,
}

unsafe fn lock(apo: *mut c_void, rate: f32, channels: u32) -> Locked {
    unsafe {
        let rt = qi(apo, &IID_IAUDIOPROCESSINGOBJECTRT).unwrap();
        let cfg = qi(apo, &IID_IAUDIOPROCESSINGOBJECTCONFIGURATION).unwrap();
        let mt = media_type(rate, channels, true);
        let d = ConnectionDescriptor { kind: 0, buffer: 0, max_frame_count: 4096, format: mt, signature: 0 };
        let pin: *const ConnectionDescriptor = &d;
        let pout: *const ConnectionDescriptor = &d;
        assert_eq!((vt::<CfgVtbl>(cfg).lock_for_process)(cfg, 1, &pin, 1, &pout), S_OK);
        Locked { apo, rt, cfg, channels: channels as usize }
    }
}

impl Locked {
    /// Pushes `x` (interleaved) through APOProcess in `period`-frame buffers.
    fn run(&self, x: &[f32], period: usize, in_place: bool) -> Vec<f32> {
        let mut y = vec![0.0f32; x.len()];
        let ch = self.channels;
        for (i, o) in x.chunks(period * ch).zip(y.chunks_mut(period * ch)) {
            let n = i.len() / ch;
            let mut buf = i.to_vec();
            let pi = ConnectionProperty { buffer: buf.as_ptr() as usize, valid_frame_count: n as u32, buffer_flags: BUFFER_VALID, signature: 0 };
            let mut po = ConnectionProperty {
                buffer: if in_place { buf.as_mut_ptr() as usize } else { o.as_mut_ptr() as usize },
                valid_frame_count: 0,
                buffer_flags: 0,
                signature: 0,
            };
            let ppi: *const ConnectionProperty = &pi;
            let mut ppo: *mut ConnectionProperty = &mut po;
            unsafe { (vt::<RtVtbl>(self.rt).apo_process)(self.rt, 1, &ppi, 1, &mut ppo) };
            assert_eq!(po.valid_frame_count as usize, n);
            assert_eq!(po.buffer_flags, BUFFER_VALID);
            if in_place {
                o.copy_from_slice(&buf);
            }
        }
        y
    }

    fn unlock(self) {
        unsafe {
            assert_eq!((vt::<CfgVtbl>(self.cfg).unlock_for_process)(self.cfg), S_OK);
            assert_eq!((vt::<CfgVtbl>(self.cfg).unlock_for_process)(self.cfg), APOERR_ALREADY_UNLOCKED);
            release(self.rt);
            release(self.cfg);
            release(self.apo);
        }
    }
}

fn use_settings(s: &AppSettings) {
    bl_live::shared::write_settings(&bl_live::chain::apo_settings(s)).unwrap();
}

fn status() -> bl_live::shared::ApoStatus {
    bl_live::shared::read_status("unknown").expect("status file")
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[test]
fn registration_and_interfaces() {
    unsafe {
        let apo = create(null_mut(), &IID_IAUDIOPROCESSINGOBJECT).unwrap();
        for iid in [
            IID_IUNKNOWN,
            IID_IAUDIOPROCESSINGOBJECTRT,
            IID_IAUDIOPROCESSINGOBJECTCONFIGURATION,
            IID_IAUDIOSYSTEMEFFECTS,
            IID_IAUDIOSYSTEMEFFECTS2,
        ] {
            release(qi(apo, &iid).unwrap_or_else(|e| panic!("QI {iid:?}: {e:#x}")));
        }
        assert!(qi(apo, &Guid::from_u128(42)).is_err());
        let mut props = null_mut();
        assert_eq!((vt::<ApoVtbl>(apo).get_registration_properties)(apo, &mut props), S_OK);
        let p = &*props;
        assert_eq!(p.clsid, CLSID_FILTRAR_RUIDOS_APO);
        assert_eq!(p.flags, 0x0E);
        assert_eq!(p.apo_interfaces[0], IID_IAUDIOPROCESSINGOBJECT);
        let name = String::from_utf16_lossy(&p.friendly_name[..p.friendly_name.iter().position(|&c| c == 0).unwrap()]);
        assert!(name.starts_with("Filtrar ruídos"), "{name}");
        windows_sys::Win32::System::Com::CoTaskMemFree(props as *const c_void);
        let sfx = qi(apo, &IID_IAUDIOSYSTEMEFFECTS2).unwrap();
        let (mut ids, mut n) = (null_mut(), 7u32);
        assert_eq!((vt::<SfxVtbl>(sfx).get_effects_list)(sfx, &mut ids, &mut n, null_mut()), S_OK);
        assert_eq!(n, 0);
        release(sfx);
        assert_eq!(release(apo), 0, "the last release frees the object");
    }
}

#[test]
fn aggregation_delegates_to_the_outer_object() {
    unsafe {
        let outer = Box::into_raw(Box::new(Outer { vtbl: &OUTER_VTBL, inner: null_mut(), refs: AtomicU32::new(1) }));
        let o = outer as *mut c_void;
        assert!(create(o, &IID_IAUDIOPROCESSINGOBJECT).is_err(), "aggregation needs IUnknown");
        let inner = create(o, &IID_IUNKNOWN).unwrap();
        (*outer).inner = inner;
        let apo = qi(inner, &IID_IAUDIOPROCESSINGOBJECT).unwrap();
        assert_eq!((*outer).refs.load(Ordering::Relaxed), 2, "QI through the inner object adds a reference to the outer one");
        let id = qi(apo, &IID_IUNKNOWN).unwrap();
        assert_eq!(id, o, "the identity is the outer object");
        release(id);
        let rt = qi(apo, &IID_IAUDIOPROCESSINGOBJECTRT).unwrap();
        release(rt);
        release(apo);
        assert_eq!((*outer).refs.load(Ordering::Relaxed), 1);
        assert_eq!(release(inner), 0);
    }
}

#[test]
fn format_negotiation_takes_float_only() {
    unsafe {
        let apo = create(null_mut(), &IID_IAUDIOPROCESSINGOBJECT).unwrap();
        let f = vt::<ApoVtbl>(apo);
        let float = media_type(48_000.0, 2, true);
        let int16 = media_type(48_000.0, 2, false);
        let other_rate = media_type(44_100.0, 2, true);
        let mut out = null_mut();
        assert_eq!((f.is_input_format_supported)(apo, null_mut(), float, &mut out), S_OK);
        assert_eq!(out, float);
        release(out);
        assert_eq!((f.is_input_format_supported)(apo, null_mut(), int16, &mut out), APOERR_FORMAT_NOT_SUPPORTED);
        assert!(out.is_null());
        assert_eq!((f.is_output_format_supported)(apo, float, other_rate, &mut out), APOERR_FORMAT_NOT_SUPPORTED);
        assert_eq!((f.is_output_format_supported)(apo, float, float, &mut out), S_OK);
        release(out);
        release(apo);
    }
}

#[test]
fn filters_follows_settings_and_reports_status() {
    let dir = std::env::temp_dir().join(format!("bl-apo-test-{}", std::process::id()));
    // SAFETY: set before the APO's threads start; no other test reads it.
    unsafe { std::env::set_var("BL_APO_DIR", &dir) };
    let mut s = AppSettings::default();
    s.noise_reduction.enabled = true;
    s.noise_reduction.model = NoiseModel::Dfn3;
    use_settings(&s);

    // 44.1 kHz stereo, as many USB microphones run: resampled both ways.
    let x48 = noisy();
    let n = x48.len() * 441 / 480;
    let mono: Vec<f32> = (0..n).map(|i| x48[i * 480 / 441]).collect();
    let stereo: Vec<f32> = mono.iter().flat_map(|v| [*v, *v]).collect();
    unsafe {
        let apo = create(null_mut(), &IID_IAUDIOPROCESSINGOBJECT).unwrap();
        assert_eq!((vt::<ApoVtbl>(apo).initialize)(apo, 0, std::ptr::null()), S_OK);
        let l = lock(apo, 44_100.0, 2);
        let mut lat = 0i64;
        assert_eq!((vt::<ApoVtbl>(apo).get_latency)(apo, &mut lat), S_OK);
        assert!((lat - 250_000).abs() < 1_000, "25 ms of resampling delay: {lat}");
        let y = l.run(&stereo, 441, false);
        assert!(y.iter().all(|v| v.is_finite()));
        let left: Vec<f32> = y.chunks(2).map(|f| f[0]).collect();
        let pause = 44_100 + 44_100 / 4..2 * 44_100;
        let (noise_in, noise_out) = (rms(&mono[pause.clone()]), rms(&left[pause]));
        eprintln!("44.1 kHz DFN3: noise {:.1} dB -> {:.1} dB", 20.0 * noise_in.log10(), 20.0 * noise_out.max(1e-9).log10());
        assert!(noise_out < noise_in * 0.1, "at least 20 dB less noise in the pause");
        let speech_part = 2 * 44_100 + 44_100 / 2..2 * 44_100 + 44_100;
        assert!(rms(&left[speech_part]) > noise_in, "the voice survives");

        std::thread::sleep(Duration::from_millis(800));
        let st = status();
        assert_eq!(st.rate, 44_100);
        assert_eq!(st.channels, 2);
        assert_eq!(st.model, "Dfn3");
        assert!(st.frames >= n as u64, "frames {}", st.frames);
        assert!(st.processing_within(5_000));
        assert_eq!(st.error, None);

        // Turning the filter off in the app reaches the running APO.
        s.noise_reduction.enabled = false;
        s.mic_bypass = true;
        use_settings(&s);
        std::thread::sleep(Duration::from_millis(800));
        let y = l.run(&stereo, 441, false);
        let left: Vec<f32> = y.chunks(2).map(|f| f[0]).collect();
        let pause = 44_100 + 44_100 / 4..2 * 44_100;
        let ratio = rms(&left[pause.clone()]) / rms(&mono[pause]);
        assert!((0.9..1.1).contains(&ratio), "off = the microphone as it is: noise kept ({ratio:.2})");
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(status().model, "off");
        l.unlock();
    }

    // 48 kHz mono in place: no resampling, no added delay.
    s.mic_bypass = false;
    s.noise_reduction.enabled = true;
    use_settings(&s);
    unsafe {
        let apo = create(null_mut(), &IID_IAUDIOPROCESSINGOBJECT).unwrap();
        let l = lock(apo, 48_000.0, 1);
        let mut lat = 1i64;
        assert_eq!((vt::<ApoVtbl>(apo).get_latency)(apo, &mut lat), S_OK);
        assert_eq!(lat, 0);
        let y = l.run(&x48, 480, true);
        let pause = SR + SR / 4..2 * SR;
        assert!(rms(&y[pause.clone()]) < rms(&x48[pause]) * 0.1);
        l.unlock();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn self_registration_entry_points_exist() {
    // Registering needs administrator rights (the installer does it); here
    // only check the exports the installer calls.
    let _: NoArgs = unsafe { std::mem::transmute(proc_addr("DllRegisterServer")) };
    let _: NoArgs = unsafe { std::mem::transmute(proc_addr("DllUnregisterServer")) };
    let can_unload: NoArgs = unsafe { std::mem::transmute(proc_addr("DllCanUnloadNow")) };
    assert_eq!(unsafe { can_unload() }, 1, "S_FALSE: stays loaded");
}
