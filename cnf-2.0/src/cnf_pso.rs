//! CNF 2.0 UI shader swap (ported from Jaba0815/CNF-2.0-Ultrawide, gated behind crate::is_cnf()).
//! Intercepts D3D12 PSO creation and replaces the two 16:9 inset compositor pixel shaders:
//!   - 05f496d3 (gameplay HUD) -> wide.bin
//!   - d2cb422a (pause menu & map) -> mapwide.bin (Full width)
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static ORIGINAL: &[u8] = include_bytes!("cnf_shaders/original.bin");
static WIDE: &[u8] = include_bytes!("cnf_shaders/wide_329.bin");
static PAUSE_PS: &[u8] = include_bytes!("cnf_shaders/pausePS.bin");
static MAPWIDE: &[u8] = include_bytes!("cnf_shaders/mapwide.bin");

#[repr(C)]
struct Bytecode { ptr: *const u8, len: usize }

#[repr(C)]
struct StreamDesc { size: usize, stream: *mut u8 }

type FnCreateGfxPso = unsafe extern "system" fn(*mut c_void, *mut c_void, *const u8, *mut *mut c_void) -> i32;
type FnCreatePso = unsafe extern "system" fn(*mut c_void, *mut StreamDesc, *const u8, *mut *mut c_void) -> i32;
type FnD3D12CreateDevice = unsafe extern "system" fn(*mut c_void, u32, *const u8, *mut *mut c_void) -> i32;

static INSTALLED: AtomicBool = AtomicBool::new(false);
static ORIG_GFX: AtomicUsize = AtomicUsize::new(0);
static ORIG_STREAM: AtomicUsize = AtomicUsize::new(0);
static SEEN_HUD: AtomicBool = AtomicBool::new(false);
static SEEN_MENU: AtomicBool = AtomicBool::new(false);

// IID_ID3D12Device: {189819f1-1db6-4b57-be54-1821339b85f7}
const IID_ID3D12_DEVICE: [u8; 16] = [
    0xf1, 0x19, 0x98, 0x18, 0xb6, 0x1d, 0x57, 0x4b, 0xbe, 0x54, 0x18, 0x21, 0x33, 0x9b, 0x85, 0xf7,
];

unsafe extern "system" {
    fn LoadLibraryA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(h: *mut c_void, name: *const u8) -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, size: usize, new_prot: u32, old_prot: *mut u32) -> i32;
}

unsafe fn match_shader(bc: &Bytecode) -> Option<(&'static [u8], bool)> {
    if bc.ptr.is_null() { return None; }
    if bc.len == ORIGINAL.len() {
        let s = unsafe { std::slice::from_raw_parts(bc.ptr, bc.len) };
        if s == ORIGINAL { return Some((WIDE, false)); }
    } else if bc.len == PAUSE_PS.len() {
        let s = unsafe { std::slice::from_raw_parts(bc.ptr, bc.len) };
        if s == PAUSE_PS { return Some((MAPWIDE, true)); }
    }
    None
}

unsafe extern "system" fn hook_create_gfx_pso(
    dev: *mut c_void, desc: *mut c_void, riid: *const u8, out: *mut *mut c_void,
) -> i32 {
    let orig: FnCreateGfxPso = unsafe { std::mem::transmute(ORIG_GFX.load(Ordering::Relaxed)) };
    if !desc.is_null() {
        // D3D12_GRAPHICS_PIPELINE_STATE_DESC: RootSig (8) + VS (16) -> PS at offset 24 (0x18)
        let ps = unsafe { &mut *((desc as *mut u8).add(24) as *mut Bytecode) };
        if let Some((alt, is_pause)) = unsafe { match_shader(ps) } {
            let saved = Bytecode { ptr: ps.ptr, len: ps.len };
            ps.ptr = alt.as_ptr();
            ps.len = alt.len();
            let hr = unsafe { orig(dev, desc, riid, out) };
            ps.ptr = saved.ptr;
            ps.len = saved.len;
            if is_pause {
                if !SEEN_MENU.swap(true, Ordering::Relaxed) {
                    crate::log::info(&format!("cnf_pso: swapped pausePS d2cb422a -> mapwide (gfx, hr={hr:#x})"));
                }
            } else if !SEEN_HUD.swap(true, Ordering::Relaxed) {
                crate::log::info(&format!("cnf_pso: swapped HUD 05f496d3 -> wide (gfx, hr={hr:#x})"));
            }
            return hr;
        }
    }
    unsafe { orig(dev, desc, riid, out) }
}

unsafe extern "system" fn hook_create_pso_stream(
    dev: *mut c_void, desc: *mut StreamDesc, riid: *const u8, out: *mut *mut c_void,
) -> i32 {
    let orig: FnCreatePso = unsafe { std::mem::transmute(ORIG_STREAM.load(Ordering::Relaxed)) };
    if !desc.is_null() {
        let sd = unsafe { &*desc };
        if !sd.stream.is_null() && sd.size >= 24 {
            let mut off = 0usize;
            while off + 24 <= sd.size {
                let tag = unsafe { *(sd.stream.add(off) as *const u32) };
                if tag == 2 {
                    // D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS = 2; D3D12_SHADER_BYTECODE follows at +8
                    let ps = unsafe { &mut *(sd.stream.add(off + 8) as *mut Bytecode) };
                    if let Some((alt, is_pause)) = unsafe { match_shader(ps) } {
                        let saved = Bytecode { ptr: ps.ptr, len: ps.len };
                        ps.ptr = alt.as_ptr();
                        ps.len = alt.len();
                        let hr = unsafe { orig(dev, desc, riid, out) };
                        ps.ptr = saved.ptr;
                        ps.len = saved.len;
                        if is_pause {
                            if !SEEN_MENU.swap(true, Ordering::Relaxed) {
                                crate::log::info(&format!("cnf_pso: swapped pausePS d2cb422a -> mapwide (stream, hr={hr:#x})"));
                            }
                        } else if !SEEN_HUD.swap(true, Ordering::Relaxed) {
                            crate::log::info(&format!("cnf_pso: swapped HUD 05f496d3 -> wide (stream, hr={hr:#x})"));
                        }
                        return hr;
                    }
                }
                off += 8;
            }
        }
    }
    unsafe { orig(dev, desc, riid, out) }
}

pub fn install_early() {
    if !crate::is_cnf() || INSTALLED.swap(true, Ordering::SeqCst) { return; }
    unsafe {
        let d3d12 = LoadLibraryA(b"d3d12.dll\0".as_ptr());
        if d3d12.is_null() { crate::log::info("cnf_pso: d3d12.dll not loaded"); return; }
        let proc = GetProcAddress(d3d12, b"D3D12CreateDevice\0".as_ptr());
        if proc.is_null() { crate::log::info("cnf_pso: D3D12CreateDevice missing"); return; }
        let create_dev: FnD3D12CreateDevice = std::mem::transmute(proc);
        let mut dev: *mut c_void = std::ptr::null_mut();
        // D3D_FEATURE_LEVEL_11_0 = 0xb000
        let hr = create_dev(std::ptr::null_mut(), 0xb000, IID_ID3D12_DEVICE.as_ptr(), &mut dev);
        if hr < 0 || dev.is_null() {
            crate::log::info(&format!("cnf_pso: D3D12CreateDevice failed hr={hr:#x}"));
            return;
        }
        let vt = *(dev as *const *mut usize);
        let mut old = 0u32;
        if VirtualProtect(vt as *mut c_void, 52 * 8, 0x40, &mut old) != 0 {
            ORIG_GFX.store(*vt.add(10), Ordering::Relaxed);
            *vt.add(10) = hook_create_gfx_pso as *const () as usize;
            let p47 = *vt.add(47);
            if p47 > 0x10000 {
                ORIG_STREAM.store(p47, Ordering::Relaxed);
                *vt.add(47) = hook_create_pso_stream as *const () as usize;
            }
            let mut tmp = 0u32;
            VirtualProtect(vt as *mut c_void, 52 * 8, old, &mut tmp);
            crate::log::info("cnf_pso: hooked CreateGraphicsPipelineState (10) & CreatePipelineState (47)");
        }
        let rel: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vt.add(2));
        rel(dev);
    }
}