//! In-game D3D12 overlay hook (Option A / v0.2.1).
//! Hooks IDXGIFactory2::CreateSwapChainForHwnd -> IDXGISwapChain3::Present & ResizeBuffers
//! + the game HWND's WndProc, rendering ViceWide's UI quad directly onto the backbuffer.
#![allow(unsafe_code, non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::log;
use crate::sys::{Hwnd, LoadLibraryW, GetModuleHandleW, GetProcAddress, SetWindowLongPtrW, VirtualProtect, wide};
use crate::ui::{self, UI_H, UI_W};

const GWLP_WNDPROC: i32 = -4;
const WM_KEYDOWN: u32 = 0x0100;
const WM_INPUT: u32 = 0x00FF;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
#[repr(C)] struct Point { x: i32, y: i32 }
const CUR_S: i32 = 16;
const CUR_PITCH: usize = 256;

static ORIG_CREATE_SC_HWND: AtomicUsize = AtomicUsize::new(0);
static ORIG_PRESENT: AtomicUsize = AtomicUsize::new(0);
static ORIG_PRESENT1: AtomicUsize = AtomicUsize::new(0);
static ORIG_RESIZE: AtomicUsize = AtomicUsize::new(0);
static ORIG_WNDPROC: AtomicUsize = AtomicUsize::new(0);
static HOOKED_FACTORY: AtomicBool = AtomicBool::new(false);
static HOOKED_SC: AtomicBool = AtomicBool::new(false);
static GAME_HWND: AtomicUsize = AtomicUsize::new(0);
static VIEW_W: AtomicUsize = AtomicUsize::new(1920);
static VIEW_H: AtomicUsize = AtomicUsize::new(1080);
static SC_FMT: AtomicUsize = AtomicUsize::new(28);
static SC_BUFS: AtomicUsize = AtomicUsize::new(3);
static RENDERER: Mutex<Option<Renderer>> = Mutex::new(None);
static QUEUE_PTR: AtomicUsize = AtomicUsize::new(0);
static INIT_FAILED: AtomicBool = AtomicBool::new(false);

// Verified against Windows 10/11 d3d12.h
const IID_ID3D12_COMMAND_QUEUE: [u8; 16] = [
    0xa6, 0x70, 0xc8, 0x0e, 0x7e, 0x5d, 0x22, 0x4c,
    0x8c, 0xfc, 0x5b, 0xaa, 0xe0, 0x76, 0x16, 0xed,
]; // {0ec870a6-5d7e-4c22-8cfc-5baae07616ed}
const IID_ID3D12_DEVICE: [u8; 16] = [
    0xf1, 0x19, 0x98, 0x18, 0xb6, 0x1d, 0x57, 0x4b,
    0xbe, 0x54, 0x18, 0x21, 0x33, 0x9b, 0x85, 0xf7,
]; // {189819f1-1db6-4b57-be54-1821339b85f7}
const IID_ID3D12_RESOURCE: [u8; 16] = [
    0xbe, 0x42, 0x64, 0x69, 0x2e, 0xa7, 0x59, 0x40,
    0xbc, 0x79, 0x5b, 0x5c, 0x98, 0x04, 0x0f, 0xad,
]; // {696442be-a72e-4059-bc79-5b5c98040fad}
const IID_ID3D12_CMD_ALLOC: [u8; 16] = [
    0xe4, 0xde, 0x02, 0x61, 0x59, 0xaf, 0x09, 0x4b,
    0xb9, 0x99, 0xb4, 0x4d, 0x73, 0xf0, 0x9b, 0x24,
]; // {6102dee4-af59-4b09-b999-b44d73f09b24}
const IID_ID3D12_CMD_LIST: [u8; 16] = [
    0x0f, 0x0d, 0x16, 0x5b, 0x1b, 0xac, 0x85, 0x41,
    0x8b, 0xa8, 0xb3, 0xae, 0x42, 0xa5, 0xa4, 0x55,
]; // {5b160d0f-ac1b-4185-8ba8-b3ae42a5a455}
const IID_ID3D12_DESC_HEAP: [u8; 16] = [
    0x1d, 0x47, 0xfb, 0x8e, 0x6c, 0x61, 0x49, 0x4f,
    0x90, 0xf7, 0x12, 0x7b, 0xb7, 0x63, 0xfa, 0x51,
]; // {8efb471d-616c-4f49-90f7-127bb763fa51}
const IID_ID3D12_ROOT_SIG: [u8; 16] = [
    0x66, 0x6b, 0x4a, 0xc5, 0xdf, 0x72, 0xe8, 0x4e,
    0x8b, 0xe5, 0xa9, 0x46, 0xa1, 0x42, 0x92, 0x14,
]; // {c54a6b66-72df-4ee8-8be5-a946a1429214}
const IID_ID3D12_PSO: [u8; 16] = [
    0xf3, 0x30, 0x5a, 0x76, 0x24, 0xf6, 0x6f, 0x4c,
    0xa8, 0x28, 0xac, 0xe9, 0x48, 0x62, 0x24, 0x45,
]; // {765a30f3-f624-4c6f-a828-ace948622445}
const IID_ID3D12_FENCE: [u8; 16] = [
    0xcf, 0x3d, 0x75, 0x0a, 0xd8, 0xc4, 0x91, 0x4b,
    0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76,
]; // {0a753dcf-c4d8-4b91-adf6-be5a60d95a76}

#[cfg_attr(windows, link(name = "user32"))]
unsafe extern "system" {
    fn CallWindowProcW(prev: usize, h: Hwnd, msg: u32, wp: usize, lp: isize) -> isize;

    fn GetCursorPos(pt: *mut Point) -> i32;
    fn ScreenToClient(h: Hwnd, pt: *mut Point) -> i32;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn ClipCursor(rect: *const c_void) -> i32;
}
#[cfg_attr(windows, link(name = "kernel32"))]
unsafe extern "system" {
    fn CreateEventW(attr: *mut c_void, manual: i32, init: i32, name: *const u16) -> *mut c_void;
    fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
}
#[cfg_attr(windows, link(name = "d3d12"))]
unsafe extern "system" {
    fn D3D12SerializeRootSignature(desc: *const RootSigDesc, ver: u32, blob: *mut *mut c_void, err: *mut *mut c_void) -> i32;
}

unsafe fn vtbl(obj: *mut c_void) -> *const usize {
    unsafe { *(obj as *const *const usize) }
}
unsafe fn release(obj: *mut c_void) {
    if !obj.is_null() {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { std::mem::transmute(*vtbl(obj).add(2)) };
        unsafe { f(obj) };
    }
}
unsafe fn query_iface(obj: *mut c_void, iid: &[u8; 16]) -> *mut c_void {
    if obj.is_null() { return std::ptr::null_mut(); }
    let f: unsafe extern "system" fn(*mut c_void, *const u8, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(*vtbl(obj)) };
    let mut out = std::ptr::null_mut();
    if unsafe { f(obj, iid.as_ptr(), &mut out) } >= 0 { out } else { std::ptr::null_mut() }
}
unsafe fn blob_ptr(b: *mut c_void) -> *const u8 {
    let f: unsafe extern "system" fn(*mut c_void) -> *const u8 = unsafe { std::mem::transmute(*vtbl(b).add(3)) };
    unsafe { f(b) }
}
unsafe fn blob_len(b: *mut c_void) -> usize {
    let f: unsafe extern "system" fn(*mut c_void) -> usize = unsafe { std::mem::transmute(*vtbl(b).add(4)) };
    unsafe { f(b) }
}
unsafe fn cpu_handle_start(heap: *mut c_void) -> usize {
    let mut out = 0usize;
    let f: unsafe extern "system" fn(*mut c_void, *mut usize) -> *mut usize =
        unsafe { std::mem::transmute(*vtbl(heap).add(9)) };
    unsafe { f(heap, &mut out) };
    out
}
unsafe fn gpu_handle_start(heap: *mut c_void) -> u64 {
    let mut out = 0u64;
    let f: unsafe extern "system" fn(*mut c_void, *mut u64) -> *mut u64 =
        unsafe { std::mem::transmute(*vtbl(heap).add(10)) };
    unsafe { f(heap, &mut out) };
    out
}

#[repr(C)]
struct SwapChainDesc1 {
    width: u32, height: u32, format: u32, stereo: i32,
    sample_count: u32, sample_quality: u32, buffer_usage: u32, buffer_count: u32,
    scaling: u32, swap_effect: u32, alpha_mode: u32, flags: u32,
}
#[repr(C)] struct DescHeapDesc { ty: u32, num: u32, flags: u32, node_mask: u32 }
#[repr(C)] struct HeapProps { ty: u32, cpu_page: u32, mem_pool: u32, creation_node: u32, visible_node: u32 }
#[repr(C)] struct ResDesc {
    dim: u32, align: u64, width: u64, height: u32, depth: u16, mips: u16,
    fmt: u32, sample_count: u32, sample_qual: u32, layout: u32, flags: u32,
}
#[repr(C)] struct DescRange { range_ty: u32, num: u32, base_reg: u32, reg_space: u32, offset: u32 }
#[repr(C)] struct RootParamTable { num_ranges: u32, ranges: *const DescRange }
#[repr(C)] struct RootParamConst { shader_reg: u32, reg_space: u32, num_32bit: u32 }
#[repr(C)] union RootParamUnion { table: std::mem::ManuallyDrop<RootParamTable>, consts: std::mem::ManuallyDrop<RootParamConst> }
#[repr(C)] struct RootParam { param_ty: u32, u: RootParamUnion, vis: u32 }
#[repr(C)] struct StaticSampler {
    filter: u32, addr_u: u32, addr_v: u32, addr_w: u32, mip_lod_bias: f32,
    max_aniso: u32, cmp_func: u32, border_col: u32, min_lod: f32, max_lod: f32,
    shader_reg: u32, reg_space: u32, vis: u32,
}
#[repr(C)] struct RootSigDesc {
    num_params: u32, params: *const RootParam,
    num_samplers: u32, samplers: *const StaticSampler, flags: u32,
}
#[repr(C)] struct ShaderBytecode { ptr: *const u8, len: usize }
#[repr(C)] struct InputLayout { ptr: *const c_void, num: u32 }
#[repr(C)] #[derive(Clone, Copy)] struct RtBlend {
    blend_en: i32, logic_en: i32,
    src_b: u32, dst_b: u32, blend_op: u32,
    src_a: u32, dst_a: u32, blend_op_a: u32,
    logic_op: u32, write_mask: u8,
}
#[repr(C)] struct BlendDesc { a2c: i32, indep: i32, rt: [RtBlend; 8] }
#[repr(C)] struct RastDesc {
    fill: u32, cull: u32, front_ccw: i32, depth_bias: i32, bias_clamp: f32,
    slope_bias: f32, depth_clip: i32, multisample: i32, aa_line: i32, forced_sc: u32, cons: u32,
}
#[repr(C)] struct PsoDesc {
    root_sig: *mut c_void,
    vs: ShaderBytecode, ps: ShaderBytecode, ds: ShaderBytecode, hs: ShaderBytecode, gs: ShaderBytecode,
    so_ptr: *const c_void, so_num: u32, so_strides: *const u32, so_ns: u32, so_rast: u32,
    blend: BlendDesc, sample_mask: u32, rast: RastDesc,
    ds_en: i32, ds_write: u32, ds_func: u32, st_en: i32, st_r: u8, st_w: u8,
    ff: [u32; 4], bf: [u32; 4],
    il: InputLayout, strip_cut: u32, prim_topo_ty: u32,
    num_rtv: u32, rtv_fmts: [u32; 8], dsv_fmt: u32,
    sc: u32, sq: u32, node_mask: u32, cache_ptr: *const c_void, cache_len: usize, flags: u32,
}
#[repr(C)] struct ResBarrier { ty: u32, flags: u32, res: *mut c_void, sub: u32, before: u32, after: u32 }
#[repr(C)] struct TexCopyLoc { res: *mut c_void, ty: u32, payload: [u64; 4] }
#[repr(C)] struct Viewport { x: f32, y: f32, w: f32, h: f32, min_d: f32, max_d: f32 }
#[repr(C)] struct Scissor { l: i32, t: i32, r: i32, b: i32 }

const HLSL_SRC: &[u8] = b"\
cbuffer Rect : register(b0) { float4 r; float4 glow; };
Texture2D tex : register(t0);
SamplerState smp : register(s0);
struct VOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
VOut VSMain(uint id : SV_VertexID) {
    float2 uv = float2(id & 1, (id >> 1) & 1);
    float2 p = r.xy + uv * r.zw;
    VOut o;
    o.pos = float4(p, 0.0, 1.0);
    o.uv = uv;
    return o;
}
float4 PSMain(VOut i) : SV_Target {
    if (glow.w > 0.5) {
        float2 p = i.uv;
        float w = glow.z;
        float perim = 2.0 * (w + 1.0);
        float head = frac(glow.x / 2.3);
        float lap = smoothstep(0.0, 0.20, glow.x) * smoothstep(5.4, 4.3, glow.x);
        float3 c1 = float3(0.21, 0.98, 0.96);
        float3 c2 = float3(1.00, 0.30, 0.62);
        float3 c3 = float3(1.00, 0.55, 0.26);
        float3 c4 = float3(0.55, 0.23, 1.00);
        float4 eds[4];
        eds[0] = float4(p.y,            (p.x * w) / perim,                      0.0, 0.0);
        eds[1] = float4((1.0 - p.x)*w,  (w + p.y) / perim,                      0.0, 0.0);
        eds[2] = float4(1.0 - p.y,      (w + 1.0 + (1.0 - p.x) * w) / perim,    0.0, 0.0);
        eds[3] = float4(p.x * w,        (2.0 * w + 1.0 + (1.0 - p.y)) / perim,  0.0, 0.0);
        float inv_a = 1.0;
        float a_sum = 0.0;
        float3 c_acc = float3(0.0, 0.0, 0.0);
        [unroll]
        for (int k = 0; k < 4; k++) {
            float d = eds[k].x;
            float s = eds[k].y;
            float dt = frac(head - s + 0.5) - 0.5;
            float tr = (dt >= 0.0)
                ? exp(-dt * 11.0) * smoothstep(0.42, 0.0, dt)
                : exp(dt * 42.0) * smoothstep(-0.06, 0.0, dt);
            float e_a = saturate((exp(-d * 170.0) * 0.90 + exp(-d * 34.0) * 0.28) * tr * lap);
            float ph = frac(s * 2.0 - glow.x * 0.55);
            float3 ec = (ph < 0.25) ? lerp(c1, c2, ph * 4.0)
                      : (ph < 0.50) ? lerp(c2, c3, (ph - 0.25) * 4.0)
                      : (ph < 0.75) ? lerp(c3, c4, (ph - 0.50) * 4.0)
                                    : lerp(c4, c1, (ph - 0.75) * 4.0);
            inv_a *= (1.0 - e_a);
            a_sum += e_a;
            c_acc += ec * e_a;
        }
        return float4(c_acc / max(a_sum, 1e-5), saturate(1.0 - inv_a));
    }
    return tex.Sample(smp, i.uv);
}
\0";

unsafe fn compile_shader(entry: &[u8], target: &[u8]) -> *mut c_void {
    let lib = unsafe { LoadLibraryW(wide("d3dcompiler_47.dll").as_ptr()) };
    if lib.is_null() { return std::ptr::null_mut(); }
    let proc = unsafe { GetProcAddress(lib, b"D3DCompile\0".as_ptr()) };
    if proc.is_null() { return std::ptr::null_mut(); }
    type CompileFn = unsafe extern "system" fn(
        *const u8, usize, *const u8, *const c_void, *mut c_void,
        *const u8, *const u8, u32, u32, *mut *mut c_void, *mut *mut c_void,
    ) -> i32;
    let f: CompileFn = unsafe { std::mem::transmute(proc) };
    let mut code = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    let hr = unsafe {
        f(HLSL_SRC.as_ptr(), HLSL_SRC.len() - 1, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(),
          entry.as_ptr(), target.as_ptr(), 0, 0, &mut code, &mut err)
    };
    if !err.is_null() { unsafe { release(err) }; }
    if hr >= 0 { code } else { std::ptr::null_mut() }
}

const UPLOAD_PITCH: usize = ((UI_W as usize * 4) + 255) & !255;
const UPLOAD_SIZE: usize = UPLOAD_PITCH * (UI_H as usize);

struct Renderer {
    device: *mut c_void,
    alloc: *mut c_void,
    list: *mut c_void,
    rtv_heap: *mut c_void,
    rtv_inc: usize,
    srv_heap: *mut c_void,
    srv_inc: usize,
    root_sig: *mut c_void,
    pso: *mut c_void,
    tex: *mut c_void,
    upload: *mut c_void,
    cur_tex: *mut c_void,
    cur_upload: *mut c_void,
    cur_uploaded: bool,
    fence: *mut c_void,
    fence_val: u64,
    fence_evt: *mut c_void,
    backbufs: Vec<*mut c_void>,
}
unsafe impl Send for Renderer {}

impl Renderer {
    unsafe fn wait_gpu(&mut self, queue: *mut c_void) {
        self.fence_val += 1;
        let v = self.fence_val;
        let sig: unsafe extern "system" fn(*mut c_void, *mut c_void, u64) -> i32 =
            unsafe { std::mem::transmute(*vtbl(queue).add(14)) };
        if unsafe { sig(queue, self.fence, v) } < 0 { return; }
        let completed: unsafe extern "system" fn(*mut c_void) -> u64 =
            unsafe { std::mem::transmute(*vtbl(self.fence).add(8)) };
        if unsafe { completed(self.fence) } < v {
            let set_evt: unsafe extern "system" fn(*mut c_void, u64, *mut c_void) -> i32 =
                unsafe { std::mem::transmute(*vtbl(self.fence).add(9)) };
            unsafe {
                set_evt(self.fence, v, self.fence_evt);
                WaitForSingleObject(self.fence_evt, 2000);
            }
        }
    }

    unsafe fn release_backbufs(&mut self) {
        for b in self.backbufs.drain(..) {
            unsafe { release(b) };
        }
    }

    unsafe fn init_backbufs(&mut self, sc: *mut c_void, count: u32) {
        unsafe { self.release_backbufs() };
        let base_rtv = unsafe { cpu_handle_start(self.rtv_heap) };
        let get_buf: unsafe extern "system" fn(*mut c_void, u32, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(sc).add(9)) };
        let create_rtv: unsafe extern "system" fn(*mut c_void, *mut c_void, *const c_void, usize) =
            unsafe { std::mem::transmute(*vtbl(self.device).add(20)) };
        for i in 0..count.min(8) {
            let mut bb = std::ptr::null_mut();
            if unsafe { get_buf(sc, i, IID_ID3D12_RESOURCE.as_ptr(), &mut bb) } >= 0 && !bb.is_null() {
                unsafe { create_rtv(self.device, bb, std::ptr::null(), base_rtv + (i as usize) * self.rtv_inc) };
                self.backbufs.push(bb);
            }
        }
    }

    unsafe fn new(sc: *mut c_void, queue: *mut c_void, buf_count: u32, fmt: u32) -> Option<Self> {
        let get_dev: unsafe extern "system" fn(*mut c_void, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(queue).add(7)) };
        let mut device = std::ptr::null_mut();
        if unsafe { get_dev(queue, IID_ID3D12_DEVICE.as_ptr(), &mut device) } < 0 || device.is_null() {
            log::info("d3d12: GetDevice failed");
            return None;
        }

        let create_alloc: unsafe extern "system" fn(*mut c_void, u32, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(device).add(9)) };
        let mut alloc = std::ptr::null_mut();
        if unsafe { create_alloc(device, 0, IID_ID3D12_CMD_ALLOC.as_ptr(), &mut alloc) } < 0 {
            log::info("d3d12: CreateCommandAllocator failed");
            return None;
        }

        let create_list: unsafe extern "system" fn(*mut c_void, u32, u32, *mut c_void, *mut c_void, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(device).add(12)) };
        let mut list = std::ptr::null_mut();
        if unsafe { create_list(device, 0, 0, alloc, std::ptr::null_mut(), IID_ID3D12_CMD_LIST.as_ptr(), &mut list) } < 0 {
            log::info("d3d12: CreateCommandList failed");
            return None;
        }
        let close_fn: unsafe extern "system" fn(*mut c_void) -> i32 = unsafe { std::mem::transmute(*vtbl(list).add(9)) };
        unsafe { close_fn(list) };

        let create_heap: unsafe extern "system" fn(*mut c_void, *const DescHeapDesc, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(device).add(14)) };
        let mut rtv_heap = std::ptr::null_mut();
        let rtv_desc = DescHeapDesc { ty: 2, num: 8, flags: 0, node_mask: 0 };
        if unsafe { create_heap(device, &rtv_desc, IID_ID3D12_DESC_HEAP.as_ptr(), &mut rtv_heap) } < 0 {
            log::info("d3d12: RTV heap failed");
            return None;
        }
        let inc_fn: unsafe extern "system" fn(*mut c_void, u32) -> u32 = unsafe { std::mem::transmute(*vtbl(device).add(15)) };
        let rtv_inc = unsafe { inc_fn(device, 2) } as usize;

        let mut srv_heap = std::ptr::null_mut();
        let srv_desc = DescHeapDesc { ty: 0, num: 2, flags: 1, node_mask: 0 };
        let srv_inc = unsafe { inc_fn(device, 0) } as usize;
        if unsafe { create_heap(device, &srv_desc, IID_ID3D12_DESC_HEAP.as_ptr(), &mut srv_heap) } < 0 {
            log::info("d3d12: SRV heap failed");
            return None;
        }

        // Root signature: param 0 = 4 float constants (b0, VS), param 1 = 1 SRV table (t0, PS), static linear clamp sampler (s0)
        let range = DescRange { range_ty: 0, num: 1, base_reg: 0, reg_space: 0, offset: 0xFFFF_FFFF };
        let params = [
            RootParam { param_ty: 1, u: RootParamUnion { consts: std::mem::ManuallyDrop::new(RootParamConst { shader_reg: 0, reg_space: 0, num_32bit: 8 }) }, vis: 0 },
            RootParam { param_ty: 0, u: RootParamUnion { table: std::mem::ManuallyDrop::new(RootParamTable { num_ranges: 1, ranges: &range }) }, vis: 5 },
        ];
        let sampler = StaticSampler {
            filter: 0x15, addr_u: 3, addr_v: 3, addr_w: 3, mip_lod_bias: 0.0,
            max_aniso: 0, cmp_func: 1, border_col: 0, min_lod: 0.0, max_lod: 3.4e38,
            shader_reg: 0, reg_space: 0, vis: 5,
        };
        let rs_desc = RootSigDesc { num_params: 2, params: params.as_ptr(), num_samplers: 1, samplers: &sampler, flags: 0 };
        let mut rs_blob = std::ptr::null_mut();
        let mut rs_err = std::ptr::null_mut();
        if unsafe { D3D12SerializeRootSignature(&rs_desc, 1, &mut rs_blob, &mut rs_err) } < 0 {
            if !rs_err.is_null() { unsafe { release(rs_err) }; }
            log::info("d3d12: SerializeRootSignature failed");
            return None;
        }
        let create_rs: unsafe extern "system" fn(*mut c_void, u32, *const u8, usize, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(device).add(16)) };
        let mut root_sig = std::ptr::null_mut();
        let hr = unsafe { create_rs(device, 0, blob_ptr(rs_blob), blob_len(rs_blob), IID_ID3D12_ROOT_SIG.as_ptr(), &mut root_sig) };
        unsafe { release(rs_blob) };
        if hr < 0 {
            log::info("d3d12: CreateRootSignature failed");
            return None;
        }

        let vs = unsafe { compile_shader(b"VSMain\0", b"vs_5_0\0") };
        let ps = unsafe { compile_shader(b"PSMain\0", b"ps_5_0\0") };
        if vs.is_null() || ps.is_null() {
            log::info("d3d12: shader compile failed");
            return None;
        }
        let mut rt_blends = [RtBlend { blend_en: 0, logic_en: 0, src_b: 2, dst_b: 1, blend_op: 1, src_a: 2, dst_a: 1, blend_op_a: 1, logic_op: 0, write_mask: 0x0F }; 8];
        rt_blends[0] = RtBlend { blend_en: 1, logic_en: 0, src_b: 5, dst_b: 6, blend_op: 1, src_a: 2, dst_a: 6, blend_op_a: 1, logic_op: 0, write_mask: 0x0F };
        let mut rtv_fmts = [0u32; 8];
        rtv_fmts[0] = fmt;
        let pso_desc = PsoDesc {
            root_sig,
            vs: ShaderBytecode { ptr: unsafe { blob_ptr(vs) }, len: unsafe { blob_len(vs) } },
            ps: ShaderBytecode { ptr: unsafe { blob_ptr(ps) }, len: unsafe { blob_len(ps) } },
            ds: ShaderBytecode { ptr: std::ptr::null(), len: 0 },
            hs: ShaderBytecode { ptr: std::ptr::null(), len: 0 },
            gs: ShaderBytecode { ptr: std::ptr::null(), len: 0 },
            so_ptr: std::ptr::null(), so_num: 0, so_strides: std::ptr::null(), so_ns: 0, so_rast: 0,
            blend: BlendDesc { a2c: 0, indep: 0, rt: rt_blends },
            sample_mask: 0xFFFF_FFFF,
            rast: RastDesc { fill: 3, cull: 1, front_ccw: 0, depth_bias: 0, bias_clamp: 0.0, slope_bias: 0.0, depth_clip: 1, multisample: 0, aa_line: 0, forced_sc: 0, cons: 0 },
            ds_en: 0, ds_write: 0, ds_func: 8, st_en: 0, st_r: 0, st_w: 0,
            ff: [1, 1, 1, 8], bf: [1, 1, 1, 8],
            il: InputLayout { ptr: std::ptr::null(), num: 0 }, strip_cut: 0, prim_topo_ty: 3,
            num_rtv: 1, rtv_fmts, dsv_fmt: 0,
            sc: 1, sq: 0, node_mask: 0, cache_ptr: std::ptr::null(), cache_len: 0, flags: 0,
        };
        let create_pso: unsafe extern "system" fn(*mut c_void, *const PsoDesc, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(device).add(10)) };
        let mut pso = std::ptr::null_mut();
        let hr = unsafe { create_pso(device, &pso_desc, IID_ID3D12_PSO.as_ptr(), &mut pso) };
        unsafe { release(vs); release(ps); }
        if hr < 0 {
            log::info(&format!(
                "d3d12: PSO failed hr={hr:#x} sz={} blend={} rast={} ds={} il={} rtv={} fmts={} sc={} cache={} vs={} ps={}",
                std::mem::size_of::<PsoDesc>(),
                std::mem::offset_of!(PsoDesc, blend),
                std::mem::offset_of!(PsoDesc, rast),
                std::mem::offset_of!(PsoDesc, ds_en),
                std::mem::offset_of!(PsoDesc, il),
                std::mem::offset_of!(PsoDesc, num_rtv),
                std::mem::offset_of!(PsoDesc, rtv_fmts),
                std::mem::offset_of!(PsoDesc, sc),
                std::mem::offset_of!(PsoDesc, cache_ptr),
                pso_desc.vs.len,
                pso_desc.ps.len,
            ));
            return None;
        }

        let create_res: unsafe extern "system" fn(*mut c_void, *const HeapProps, u32, *const ResDesc, u32, *const c_void, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(device).add(27)) };
        let tex_hp = HeapProps { ty: 1, cpu_page: 0, mem_pool: 0, creation_node: 1, visible_node: 1 };
        let tex_rd = ResDesc { dim: 3, align: 0, width: UI_W as u64, height: UI_H as u32, depth: 1, mips: 1, fmt: 28, sample_count: 1, sample_qual: 0, layout: 0, flags: 0 };
        let mut tex = std::ptr::null_mut();
        
        if unsafe { create_res(device, &tex_hp, 0, &tex_rd, 0x80, std::ptr::null(), IID_ID3D12_RESOURCE.as_ptr(), &mut tex) } < 0 {
            log::info("d3d12: texture CreateCommittedResource failed");
            return None;
        }

        let up_hp = HeapProps { ty: 2, cpu_page: 0, mem_pool: 0, creation_node: 1, visible_node: 1 };
        let up_rd = ResDesc { dim: 1, align: 0, width: UPLOAD_SIZE as u64, height: 1, depth: 1, mips: 1, fmt: 0, sample_count: 1, sample_qual: 0, layout: 1, flags: 0 };
        let mut upload = std::ptr::null_mut();
        if unsafe { create_res(device, &up_hp, 0, &up_rd, 0x0AC3, std::ptr::null(), IID_ID3D12_RESOURCE.as_ptr(), &mut upload) } < 0 {
            log::info("d3d12: upload buffer failed");
            return None;
        }

        let create_srv: unsafe extern "system" fn(*mut c_void, *mut c_void, *const c_void, usize) =
            unsafe { std::mem::transmute(*vtbl(device).add(18)) };
        let srv_cpu = unsafe { cpu_handle_start(srv_heap) };
        unsafe { create_srv(device, tex, std::ptr::null(), srv_cpu) };

        let cur_rd = ResDesc { dim: 3, align: 0, width: CUR_S as u64, height: CUR_S as u32, depth: 1, mips: 1, fmt: 28, sample_count: 1, sample_qual: 0, layout: 0, flags: 0 };
        let mut cur_tex = std::ptr::null_mut();
        let _ = unsafe { create_res(device, &tex_hp, 0, &cur_rd, 0x80, std::ptr::null(), IID_ID3D12_RESOURCE.as_ptr(), &mut cur_tex) };
        let cup_rd = ResDesc { dim: 1, align: 0, width: (CUR_PITCH * CUR_S as usize) as u64, height: 1, depth: 1, mips: 1, fmt: 0, sample_count: 1, sample_qual: 0, layout: 1, flags: 0 };
        let mut cur_upload = std::ptr::null_mut();
        let _ = unsafe { create_res(device, &up_hp, 0, &cup_rd, 0x0AC3, std::ptr::null(), IID_ID3D12_RESOURCE.as_ptr(), &mut cur_upload) };
        if !cur_tex.is_null() {
            unsafe { create_srv(device, cur_tex, std::ptr::null(), srv_cpu + srv_inc) };
        }
        let create_fence: unsafe extern "system" fn(*mut c_void, u64, u32, *const u8, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(*vtbl(device).add(36)) };
        let mut fence = std::ptr::null_mut();
        let fhr = unsafe { create_fence(device, 0, 0, IID_ID3D12_FENCE.as_ptr(), &mut fence) };
        if fhr < 0 {
            log::info(&format!("d3d12: CreateFence failed hr={fhr:#x}"));
            log::info("d3d12: CreateFence failed");
            return None;
        }
        let fence_evt = unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, std::ptr::null()) };

        let mut r = Renderer {
            device, alloc, list, rtv_heap, rtv_inc, srv_heap, srv_inc, root_sig, pso, tex, upload, cur_tex, cur_upload, cur_uploaded: false,
            fence, fence_val: 0, fence_evt, backbufs: Vec::new(),
        };
        unsafe { r.init_backbufs(sc, buf_count) };
        log::info("d3d12: in-game overlay renderer ready (press F12 to toggle)");
        Some(r)
    }

    unsafe fn render(&mut self, sc: *mut c_void, queue: *mut c_void) {
        let cur_idx_fn: unsafe extern "system" fn(*mut c_void) -> u32 =
            unsafe { std::mem::transmute(*vtbl(sc).add(36)) };
        let idx = unsafe { cur_idx_fn(sc) } as usize;
        if idx >= self.backbufs.len() { return; }
        let bb = self.backbufs[idx];

        let reset_alloc: unsafe extern "system" fn(*mut c_void) -> i32 = unsafe { std::mem::transmute(*vtbl(self.alloc).add(8)) };
        let reset_list: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32 = unsafe { std::mem::transmute(*vtbl(self.list).add(10)) };
        let close_list: unsafe extern "system" fn(*mut c_void) -> i32 = unsafe { std::mem::transmute(*vtbl(self.list).add(9)) };
        let barrier: unsafe extern "system" fn(*mut c_void, u32, *const ResBarrier) = unsafe { std::mem::transmute(*vtbl(self.list).add(26)) };
        let copy_tex: unsafe extern "system" fn(*mut c_void, *const TexCopyLoc, u32, u32, u32, *const TexCopyLoc, *const c_void) =
            unsafe { std::mem::transmute(*vtbl(self.list).add(16)) };
        let set_heaps: unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void) = unsafe { std::mem::transmute(*vtbl(self.list).add(28)) };
        let set_rs: unsafe extern "system" fn(*mut c_void, *mut c_void) = unsafe { std::mem::transmute(*vtbl(self.list).add(30)) };
        let set_tbl: unsafe extern "system" fn(*mut c_void, u32, u64) = unsafe { std::mem::transmute(*vtbl(self.list).add(32)) };
        let set_c: unsafe extern "system" fn(*mut c_void, u32, u32, *const f32, u32) = unsafe { std::mem::transmute(*vtbl(self.list).add(36)) };
        let set_vp: unsafe extern "system" fn(*mut c_void, u32, *const Viewport) = unsafe { std::mem::transmute(*vtbl(self.list).add(21)) };
        let set_sc: unsafe extern "system" fn(*mut c_void, u32, *const Scissor) = unsafe { std::mem::transmute(*vtbl(self.list).add(22)) };
        let set_rt: unsafe extern "system" fn(*mut c_void, u32, *const usize, i32, *const usize) = unsafe { std::mem::transmute(*vtbl(self.list).add(46)) };
        let set_topo: unsafe extern "system" fn(*mut c_void, u32) = unsafe { std::mem::transmute(*vtbl(self.list).add(20)) };
        let draw: unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32) = unsafe { std::mem::transmute(*vtbl(self.list).add(12)) };
        let exec: unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void) = unsafe { std::mem::transmute(*vtbl(queue).add(10)) };

        unsafe {
            if reset_alloc(self.alloc) < 0 { return; }
            if reset_list(self.list, self.alloc, self.pso) < 0 { return; }
        }

        if let Some(rgba) = ui::take_dirty_rgba() {
            let map_fn: unsafe extern "system" fn(*mut c_void, u32, *const c_void, *mut *mut c_void) -> i32 =
                unsafe { std::mem::transmute(*vtbl(self.upload).add(8)) };
            let unmap_fn: unsafe extern "system" fn(*mut c_void, u32, *const c_void) =
                unsafe { std::mem::transmute(*vtbl(self.upload).add(9)) };
            let mut ptr = std::ptr::null_mut();
            if unsafe { map_fn(self.upload, 0, std::ptr::null(), &mut ptr) } >= 0 && !ptr.is_null() {
                let row_bytes = (UI_W as usize) * 4;
                for y in 0..(UI_H as usize) {
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            rgba.as_ptr().add(y * row_bytes),
                            (ptr as *mut u8).add(y * UPLOAD_PITCH),
                            row_bytes,
                        );
                    }
                }
                unsafe { unmap_fn(self.upload, 0, std::ptr::null()) };
                let to_copy = ResBarrier { ty: 0, flags: 0, res: self.tex, sub: 0xFFFF_FFFF, before: 0x80, after: 0x400 };
                let to_ps = ResBarrier { ty: 0, flags: 0, res: self.tex, sub: 0xFFFF_FFFF, before: 0x400, after: 0x80 };
                let dst = TexCopyLoc { res: self.tex, ty: 0, payload: [0; 4] };
                // PLACED_SUBRESOURCE_FOOTPRINT: Offset(u64), Format(u32), Width(u32), Height(u32), Depth(u32), RowPitch(u32)
                let mut src_pay = [0u8; 32];
                src_pay[8..12].copy_from_slice(&28u32.to_le_bytes());
                src_pay[12..16].copy_from_slice(&(UI_W as u32).to_le_bytes());
                src_pay[16..20].copy_from_slice(&(UI_H as u32).to_le_bytes());
                src_pay[20..24].copy_from_slice(&1u32.to_le_bytes());
                src_pay[24..28].copy_from_slice(&(UPLOAD_PITCH as u32).to_le_bytes());
                let src = TexCopyLoc { res: self.upload, ty: 1, payload: unsafe { std::mem::transmute(src_pay) } };
                unsafe {
                    barrier(self.list, 1, &to_copy);
                    copy_tex(self.list, &dst, 0, 0, 0, &src, std::ptr::null());
                    barrier(self.list, 1, &to_ps);
                }
            }
        }

        let vw = VIEW_W.load(Ordering::Relaxed) as f32;
        let vh = VIEW_H.load(Ordering::Relaxed) as f32;
        let (px, py) = ui::panel_pos(vw as i32, vh as i32);
        let ndc = [
            (px as f32 / vw) * 2.0 - 1.0,
            1.0 - (py as f32 / vh) * 2.0,
            (UI_W as f32 / vw) * 2.0,
            -(UI_H as f32 / vh) * 2.0,
        ];

        let to_rt = ResBarrier { ty: 0, flags: 0, res: bb, sub: 0xFFFF_FFFF, before: 0, after: 4 };
        let to_present = ResBarrier { ty: 0, flags: 0, res: bb, sub: 0xFFFF_FFFF, before: 4, after: 0 };
        let rtv_handle = unsafe { cpu_handle_start(self.rtv_heap) } + idx * self.rtv_inc;
        let vp = Viewport { x: 0.0, y: 0.0, w: vw, h: vh, min_d: 0.0, max_d: 1.0 };
        let sc_rect = Scissor { l: 0, t: 0, r: vw as i32, b: vh as i32 };
        let heaps = [self.srv_heap];

        unsafe {
            barrier(self.list, 1, &to_rt);
            set_rt(self.list, 1, &rtv_handle, 0, std::ptr::null());
            set_vp(self.list, 1, &vp);
            set_sc(self.list, 1, &sc_rect);
            set_rs(self.list, self.root_sig);
            set_heaps(self.list, 1, heaps.as_ptr());
            set_tbl(self.list, 1, gpu_handle_start(self.srv_heap));
            if let Some((t_sec, g_alpha)) = ui::toast_glow() {
                let aspect = (vw / vh.max(1.0)).max(1.0);
                let g8 = [-1.0f32, 1.0, 2.0, -2.0, t_sec, g_alpha, aspect, 1.0];
                set_c(self.list, 0, 8, g8.as_ptr(), 0);
                set_topo(self.list, 5); // TRIANGLESTRIP
                draw(self.list, 4, 1, 0, 0);
            }
            let c8 = [ndc[0], ndc[1], ndc[2], ndc[3], 0.0f32, 0.0, 0.0, 0.0];
            set_c(self.list, 0, 8, c8.as_ptr(), 0);
            set_topo(self.list, 5); // TRIANGLESTRIP
            draw(self.list, 4, 1, 0, 0);
            if ui::is_visible() && !self.cur_tex.is_null() && !self.cur_upload.is_null() {
                if !self.cur_uploaded {
                    const SHAPE: [&[u8]; 16] = [
                        b"X...............",
                        b"XX..............",
                        b"XOX.............",
                        b"XOOX............",
                        b"XOOOX...........",
                        b"XOOOOX..........",
                        b"XOOOOOX.........",
                        b"XOOOOOOX........",
                        b"XOOOOOOOX.......",
                        b"XOOOOOOOOX......",
                        b"XOOOOOXXXXX.....",
                        b"XOOXOOX.........",
                        b"XOX.XOOX........",
                        b"XX...XOOX.......",
                        b"X.....XOOX......",
                        b".......XX.......",
                    ];
                    let map_fn: unsafe extern "system" fn(*mut c_void, u32, *const c_void, *mut *mut c_void) -> i32 =
                        std::mem::transmute(*vtbl(self.cur_upload).add(8));
                    let unmap_fn: unsafe extern "system" fn(*mut c_void, u32, *const c_void) =
                        std::mem::transmute(*vtbl(self.cur_upload).add(9));
                    let mut ptr = std::ptr::null_mut();
                    if map_fn(self.cur_upload, 0, std::ptr::null(), &mut ptr) >= 0 && !ptr.is_null() {
                        for (y, row) in SHAPE.iter().enumerate() {
                            for (x, &ch) in row.iter().enumerate() {
                                let px: [u8; 4] = match ch {
                                    b'O' => [255, 255, 255, 255],
                                    b'X' => [18, 20, 26, 255],
                                    _ => [0, 0, 0, 0],
                                };
                                std::ptr::copy_nonoverlapping(px.as_ptr(), (ptr as *mut u8).add(y * CUR_PITCH + x * 4), 4);
                            }
                        }
                        unmap_fn(self.cur_upload, 0, std::ptr::null());
                        let c_to_copy = ResBarrier { ty: 0, flags: 0, res: self.cur_tex, sub: 0xFFFF_FFFF, before: 0x80, after: 0x400 };
                        let c_to_ps = ResBarrier { ty: 0, flags: 0, res: self.cur_tex, sub: 0xFFFF_FFFF, before: 0x400, after: 0x80 };
                        let c_dst = TexCopyLoc { res: self.cur_tex, ty: 0, payload: [0; 4] };
                        let mut c_pay = [0u8; 32];
                        c_pay[8..12].copy_from_slice(&28u32.to_le_bytes());
                        c_pay[12..16].copy_from_slice(&(CUR_S as u32).to_le_bytes());
                        c_pay[16..20].copy_from_slice(&(CUR_S as u32).to_le_bytes());
                        c_pay[20..24].copy_from_slice(&1u32.to_le_bytes());
                        c_pay[24..28].copy_from_slice(&(CUR_PITCH as u32).to_le_bytes());
                        let c_src = TexCopyLoc { res: self.cur_upload, ty: 1, payload: std::mem::transmute(c_pay) };
                        barrier(self.list, 1, &c_to_copy);
                        copy_tex(self.list, &c_dst, 0, 0, 0, &c_src, std::ptr::null());
                        barrier(self.list, 1, &c_to_ps);
                        self.cur_uploaded = true;
                    }
                }
                let hwnd = GAME_HWND.load(Ordering::Acquire) as Hwnd;
                let mut pt = Point { x: 0, y: 0 };
                if !hwnd.is_null() && GetCursorPos(&mut pt) != 0 && ScreenToClient(hwnd, &mut pt) != 0 {
                    let cur_ndc = [
                        (pt.x as f32 / vw) * 2.0 - 1.0,
                        1.0 - (pt.y as f32 / vh) * 2.0,
                        (CUR_S as f32 / vw) * 2.0,
                        -(CUR_S as f32 / vh) * 2.0,
                    ];
                    set_tbl(self.list, 1, gpu_handle_start(self.srv_heap) + self.srv_inc as u64);
                    let cc8 = [cur_ndc[0], cur_ndc[1], cur_ndc[2], cur_ndc[3], 0.0f32, 0.0, 0.0, 0.0];
                    set_c(self.list, 0, 8, cc8.as_ptr(), 0);
                    draw(self.list, 4, 1, 0, 0);
                }
            }
            barrier(self.list, 1, &to_present);
            if close_list(self.list) >= 0 {
                let cmd = self.list;
                exec(queue, 1, &cmd);
            }
        }
        unsafe { self.wait_gpu(queue) };
    }
}

unsafe extern "system" fn hook_wndproc(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize {
    let vw = VIEW_W.load(Ordering::Relaxed) as i32;
    let vh = VIEW_H.load(Ordering::Relaxed) as i32;
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN if ui::is_binding_key() && (lp & (1 << 30)) == 0 => {
            let mut mods = 0u8;
            unsafe {
                if (GetAsyncKeyState(0x11) as u16 & 0x8000) != 0 { mods |= ui::MOD_CTRL; }
                if (GetAsyncKeyState(0x12) as u16 & 0x8000) != 0 { mods |= ui::MOD_ALT; }
                if (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0 { mods |= ui::MOD_SHIFT; }
            }
            ui::capture_hotkey(mods, wp);
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if (lp & (1 << 30)) == 0 => {
            let mut mods = 0u8;
            unsafe {
                if (GetAsyncKeyState(0x11) as u16 & 0x8000) != 0 { mods |= ui::MOD_CTRL; }
                if (GetAsyncKeyState(0x12) as u16 & 0x8000) != 0 { mods |= ui::MOD_ALT; }
                if (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0 { mods |= ui::MOD_SHIFT; }
            }
            let (hm, hk) = ui::hotkey_combo();
            if mods == hm && wp == hk {
                ui::toggle(vw, vh);
                if ui::is_visible() { unsafe { ClipCursor(std::ptr::null()) }; }
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if ui::is_visible() => {
            let mx = (lp & 0xFFFF) as i16 as i32;
            let my = ((lp >> 16) & 0xFFFF) as i16 as i32;
            ui::on_mouse_down(mx, my);
            return 0;
        }
        WM_INPUT if ui::is_visible() => return 0,
        WM_MOUSEMOVE if ui::is_visible() => {
            unsafe { ClipCursor(std::ptr::null()) };
            let mx = (lp & 0xFFFF) as i16 as i32;
            let my = ((lp >> 16) & 0xFFFF) as i16 as i32;
            ui::on_mouse_move(mx, my, vw, vh);
            return 0;
        }
        WM_LBUTTONUP if ui::is_visible() => {
            ui::on_mouse_up();
            return 0;
        }
        _ => {}
    }
    let orig = ORIG_WNDPROC.load(Ordering::Acquire);
    if orig != 0 { unsafe { CallWindowProcW(orig, hwnd, msg, wp, lp) } } else { 0 }
}

unsafe fn draw_overlay_if_visible(sc: *mut c_void) {
    crate::live::tick_camera_smooth();
    ui::set_viewport(VIEW_W.load(Ordering::Relaxed) as i32, VIEW_H.load(Ordering::Relaxed) as i32);
    if ui::should_render() && !INIT_FAILED.load(Ordering::Acquire) {
        let q = QUEUE_PTR.load(Ordering::Acquire) as *mut c_void;
        if !q.is_null() {
            if let Ok(mut guard) = RENDERER.try_lock() {
                if guard.is_none() {
                    let r = unsafe { Renderer::new(sc, q, SC_BUFS.load(Ordering::Relaxed) as u32, SC_FMT.load(Ordering::Relaxed) as u32) };
                    if r.is_none() { INIT_FAILED.store(true, Ordering::Release); }
                    *guard = r;
                }
                if let Some(r) = guard.as_mut() {
                    unsafe { r.render(sc, q) };
                }
            }
        }
    }
}

unsafe extern "system" fn hook_present(sc: *mut c_void, sync: u32, flags: u32) -> i32 {
    unsafe { draw_overlay_if_visible(sc) };
    let orig: unsafe extern "system" fn(*mut c_void, u32, u32) -> i32 =
        unsafe { std::mem::transmute(ORIG_PRESENT.load(Ordering::Acquire)) };
    unsafe { orig(sc, sync, flags) }
}

unsafe extern "system" fn hook_present1(sc: *mut c_void, sync: u32, flags: u32, params: *const c_void) -> i32 {
    unsafe { draw_overlay_if_visible(sc) };
    let orig: unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void) -> i32 =
        unsafe { std::mem::transmute(ORIG_PRESENT1.load(Ordering::Acquire)) };
    unsafe { orig(sc, sync, flags, params) }
}

unsafe extern "system" fn hook_resize(sc: *mut c_void, count: u32, w: u32, h: u32, fmt: u32, flags: u32) -> i32 {
    let q = QUEUE_PTR.load(Ordering::Acquire) as *mut c_void;
    if let Ok(mut guard) = RENDERER.lock() {
        if let Some(r) = guard.as_mut() {
            if !q.is_null() { unsafe { r.wait_gpu(q) }; }
            unsafe { r.release_backbufs() };
        }
    }
    let orig: unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32) -> i32 =
        unsafe { std::mem::transmute(ORIG_RESIZE.load(Ordering::Acquire)) };
    let hr = unsafe { orig(sc, count, w, h, fmt, flags) };
    if hr >= 0 {
        if w > 0 { VIEW_W.store(w as usize, Ordering::Relaxed); }
        if h > 0 { VIEW_H.store(h as usize, Ordering::Relaxed); }
        if let Ok(mut guard) = RENDERER.lock() {
            if let Some(r) = guard.as_mut() {
                let n = if count > 0 { count } else { 3 };
                unsafe { r.init_backbufs(sc, n) };
            }
        }
    }
    hr
}

unsafe extern "system" fn hook_create_sc_hwnd(
    this: *mut c_void, device: *mut c_void, hwnd: *mut c_void,
    desc: *const SwapChainDesc1, fs_desc: *const c_void, restrict: *mut c_void,
    out_sc: *mut *mut c_void,
) -> i32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *const SwapChainDesc1, *const c_void, *mut c_void, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(ORIG_CREATE_SC_HWND.load(Ordering::Acquire)) };
    let hr = unsafe { f(this, device, hwnd, desc, fs_desc, restrict, out_sc) };
    if hr >= 0 && !out_sc.is_null() && !unsafe { (*out_sc).is_null() } && !HOOKED_SC.swap(true, Ordering::AcqRel) {
        let q = unsafe { query_iface(device, &IID_ID3D12_COMMAND_QUEUE) };
        if !q.is_null() {
            QUEUE_PTR.store(q as usize, Ordering::Release);
            if !desc.is_null() {
                let d = unsafe { &*desc };
                if d.width > 0 { VIEW_W.store(d.width as usize, Ordering::Relaxed); }
                if d.height > 0 { VIEW_H.store(d.height as usize, Ordering::Relaxed); }
                if d.format > 0 { SC_FMT.store(d.format as usize, Ordering::Relaxed); }
                if d.buffer_count > 0 { SC_BUFS.store(d.buffer_count as usize, Ordering::Relaxed); }
            }
            GAME_HWND.store(hwnd as usize, Ordering::Release);
            let old_wp = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_wndproc as *const () as isize) };
            ORIG_WNDPROC.store(old_wp as usize, Ordering::Release);

            let sc_vtbl = unsafe { *(*out_sc as *const *mut usize) };
            let mut old = 0u32;
            unsafe {
                let p_slot = sc_vtbl.add(8);
                if VirtualProtect(p_slot as *mut c_void, 8, 0x40, &mut old) != 0 {
                    ORIG_PRESENT.store(*p_slot, Ordering::Release);
                    *p_slot = hook_present as *const () as usize;
                    VirtualProtect(p_slot as *mut c_void, 8, old, &mut old);
                }
                let r_slot = sc_vtbl.add(13);
                if VirtualProtect(r_slot as *mut c_void, 8, 0x40, &mut old) != 0 {
                    ORIG_RESIZE.store(*r_slot, Ordering::Release);
                    *r_slot = hook_resize as *const () as usize;
                    VirtualProtect(r_slot as *mut c_void, 8, old, &mut old);
                }
                let p1_slot = sc_vtbl.add(22);
                if VirtualProtect(p1_slot as *mut c_void, 8, 0x40, &mut old) != 0 {
                    ORIG_PRESENT1.store(*p1_slot, Ordering::Release);
                    *p1_slot = hook_present1 as *const () as usize;
                    VirtualProtect(p1_slot as *mut c_void, 8, old, &mut old);
                }
            }
            unsafe { install_input_hooks(); }
            log::info(&format!("dxgi: hooked Present/ResizeBuffers/WndProc hwnd={hwnd:p}"));
        } else {
            HOOKED_SC.store(false, Ordering::Release);
        }
    }
    hr
}

static INPUT_HOOKED: AtomicBool = AtomicBool::new(false);
static ORIG_GET_RAW_INPUT_DATA: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_RAW_INPUT_BUFFER: AtomicUsize = AtomicUsize::new(0);
static ORIG_SET_CURSOR_POS: AtomicUsize = AtomicUsize::new(0);
static ORIG_CLIP_CURSOR: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_CURSOR_POS: AtomicUsize = AtomicUsize::new(0);
static FROZEN_CUR_X: AtomicI32 = AtomicI32::new(0);
static FROZEN_CUR_Y: AtomicI32 = AtomicI32::new(0);

#[inline]
unsafe fn zero_raw_mouse(pkt: *mut u8, avail: usize) {
    // x64 RAWINPUTHEADER is 24 bytes (dwType at 0); RAWMOUSE ulButtons..=lLastY spans 28..44
    if avail >= 44 && unsafe { *(pkt as *const u32) } == 0 {
        unsafe {
            *(pkt.add(28) as *mut u32) = 0; // usButtonFlags + usButtonData
            *(pkt.add(32) as *mut u32) = 0; // ulRawButtons
            *(pkt.add(36) as *mut i32) = 0; // lLastX
            *(pkt.add(40) as *mut i32) = 0; // lLastY
        }
    }
}

unsafe extern "system" fn hook_get_raw_input_data(
    h_raw: *mut c_void, ui_cmd: u32, p_data: *mut c_void, pcb_size: *mut u32, cb_hdr: u32,
) -> u32 {
    let f: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut u32, u32) -> u32 =
        unsafe { std::mem::transmute(ORIG_GET_RAW_INPUT_DATA.load(Ordering::Acquire)) };
    let r = unsafe { f(h_raw, ui_cmd, p_data, pcb_size, cb_hdr) };
    if ui::is_visible() && ui_cmd == 0x10000003 && !p_data.is_null() && r != u32::MAX && r >= 44 {
        unsafe { zero_raw_mouse(p_data as *mut u8, r as usize) };
    }
    r
}

unsafe extern "system" fn hook_get_raw_input_buffer(
    p_data: *mut c_void, pcb_size: *mut u32, cb_hdr: u32,
) -> u32 {
    let f: unsafe extern "system" fn(*mut c_void, *mut u32, u32) -> u32 =
        unsafe { std::mem::transmute(ORIG_GET_RAW_INPUT_BUFFER.load(Ordering::Acquire)) };
    let r = unsafe { f(p_data, pcb_size, cb_hdr) };
    if ui::is_visible() && !p_data.is_null() && r != u32::MAX && r > 0 && !pcb_size.is_null() {
        let mut ptr = p_data as *mut u8;
        let end = unsafe { ptr.add(*pcb_size as usize) };
        for _ in 0..r {
            let rem = (end as usize).saturating_sub(ptr as usize);
            if rem < 24 { break; }
            let sz = unsafe { *(ptr.add(4) as *const u32) } as usize;
            if sz < 24 || sz > rem { break; }
            unsafe { zero_raw_mouse(ptr, sz) };
            let step = (sz + 7) & !7;
            if step == 0 || step > rem { break; }
            ptr = unsafe { ptr.add(step) };
        }
    }
    r
}

unsafe extern "system" fn hook_set_cursor_pos(x: i32, y: i32) -> i32 {
    if ui::is_visible() { return 1; }
    let f: unsafe extern "system" fn(i32, i32) -> i32 =
        unsafe { std::mem::transmute(ORIG_SET_CURSOR_POS.load(Ordering::Acquire)) };
    unsafe { f(x, y) }
}

unsafe extern "system" fn hook_clip_cursor(rect: *const c_void) -> i32 {
    if ui::is_visible() && !rect.is_null() { return 1; }
    let f: unsafe extern "system" fn(*const c_void) -> i32 =
        unsafe { std::mem::transmute(ORIG_CLIP_CURSOR.load(Ordering::Acquire)) };
    unsafe { f(rect) }
}

unsafe extern "system" fn hook_get_cursor_pos(pt: *mut Point) -> i32 {
    let f: unsafe extern "system" fn(*mut Point) -> i32 =
        unsafe { std::mem::transmute(ORIG_GET_CURSOR_POS.load(Ordering::Acquire)) };
    if ui::is_visible() && !pt.is_null() {
        unsafe {
            (*pt).x = FROZEN_CUR_X.load(Ordering::Relaxed);
            (*pt).y = FROZEN_CUR_Y.load(Ordering::Relaxed);
        }
        return 1;
    }
    let r = unsafe { f(pt) };
    if r != 0 && !pt.is_null() {
        unsafe {
            FROZEN_CUR_X.store((*pt).x, Ordering::Relaxed);
            FROZEN_CUR_Y.store((*pt).y, Ordering::Relaxed);
        }
    }
    r
}

unsafe fn iat_hook_module(module: *mut c_void, real: usize, hook: usize) -> bool {
    if module.is_null() || real == 0 { return false; }
    let base = module as usize;
    let pe_off = unsafe { *((base + 0x3c) as *const u32) } as usize;
    let pe = base + pe_off;
    let dir = unsafe { *((pe + 0x90) as *const u32) } as usize;
    let size = unsafe { *((pe + 0x94) as *const u32) } as usize;
    if dir == 0 || size == 0 { return false; }
    let mut patched = false;
    let mut d = base + dir;
    let end = d + size;
    while d + 20 <= end && unsafe { *((d + 16) as *const u32) } != 0 {
        let mut slot = base + unsafe { *((d + 16) as *const u32) } as usize;
        while unsafe { *(slot as *const usize) } != 0 {
            if unsafe { *(slot as *const usize) } == real {
                let mut old = 0u32;
                if unsafe { VirtualProtect(slot as *mut c_void, 8, 0x04, &mut old) } != 0 {
                    unsafe { *(slot as *mut usize) = hook };
                    unsafe { VirtualProtect(slot as *mut c_void, 8, old, &mut old) };
                    patched = true;
                }
            }
            slot += 8;
        }
        d += 20;
    }
    patched
}

unsafe fn install_input_hooks() {
    if INPUT_HOOKED.swap(true, Ordering::AcqRel) { return; }
    let user32 = unsafe { GetModuleHandleW(wide("user32.dll").as_ptr()) };
    if user32.is_null() { return; }
    let mods = [
        unsafe { GetModuleHandleW(std::ptr::null()) },
        unsafe { GetModuleHandleW(wide("SDL3.dll").as_ptr()) }, unsafe { GetModuleHandleW(wide("larp_runtime.dll").as_ptr()) }, unsafe { GetModuleHandleW(wide("larp_hal.dll").as_ptr()) }, unsafe { GetModuleHandleW(wide("tequila_native.dll").as_ptr()) },
    ];
    let table: [(&[u8], &AtomicUsize, usize); 5] = [
        (b"GetRawInputData\0", &ORIG_GET_RAW_INPUT_DATA, hook_get_raw_input_data as *const () as usize),
        (b"GetRawInputBuffer\0", &ORIG_GET_RAW_INPUT_BUFFER, hook_get_raw_input_buffer as *const () as usize),
        (b"SetCursorPos\0", &ORIG_SET_CURSOR_POS, hook_set_cursor_pos as *const () as usize),
        (b"ClipCursor\0", &ORIG_CLIP_CURSOR, hook_clip_cursor as *const () as usize),
        (b"GetCursorPos\0", &ORIG_GET_CURSOR_POS, hook_get_cursor_pos as *const () as usize),
    ];
    let mut count = 0u32;
    for (name, orig_slot, hook_fn) in table {
        let real = unsafe { GetProcAddress(user32, name.as_ptr()) } as usize;
        if real == 0 { continue; }
        orig_slot.store(real, Ordering::Release);
        for m in mods {
            if unsafe { iat_hook_module(m, real, hook_fn) } { count += 1; }
        }
    }
    log::info(&format!("dxgi: installed {count} mouse/cursor freeze hooks"));
}

pub unsafe fn inspect_factory(factory: *mut c_void) {
    if factory.is_null() || HOOKED_FACTORY.load(Ordering::Acquire) { return; }
    let vtbl_ptr = unsafe { *(factory as *const *mut usize) };
    if vtbl_ptr.is_null() { return; }
    let slot = unsafe { vtbl_ptr.add(15) };
    let mut old = 0u32;
    if unsafe { crate::sys::VirtualProtect(slot as *mut c_void, 8, 0x40, &mut old) } != 0 {
        let orig = unsafe { *slot };
        if orig != hook_create_sc_hwnd as *const () as usize {
            ORIG_CREATE_SC_HWND.store(orig, Ordering::Release);
            unsafe { *slot = hook_create_sc_hwnd as *const () as usize };
            HOOKED_FACTORY.store(true, Ordering::Release);
        }
        unsafe { crate::sys::VirtualProtect(slot as *mut c_void, 8, old, &mut old) };
    }
}
static ORIG_CREATE_FACTORY1: AtomicUsize = AtomicUsize::new(0);
static ORIG_CREATE_FACTORY2: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn hook_create_factory1(riid: *const c_void, out: *mut *mut c_void) -> i32 {
    let orig = ORIG_CREATE_FACTORY1.load(Ordering::Acquire);
    if orig == 0 { return 0x8000_4005u32 as i32; }
    let f: unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(orig) };
    let hr = unsafe { f(riid, out) };
    if hr >= 0 && !out.is_null() && !unsafe { (*out).is_null() } {
        unsafe { inspect_factory(*out) };
    }
    hr
}

unsafe extern "system" fn hook_create_factory2(flags: u32, riid: *const c_void, out: *mut *mut c_void) -> i32 {
    let orig = ORIG_CREATE_FACTORY2.load(Ordering::Acquire);
    if orig == 0 { return 0x8000_4005u32 as i32; }
    let f: unsafe extern "system" fn(u32, *const c_void, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(orig) };
    let hr = unsafe { f(flags, riid, out) };
    if hr >= 0 && !out.is_null() && !unsafe { (*out).is_null() } {
        unsafe { inspect_factory(*out) };
    }
    hr
}

pub fn install_tequila_factory_hook() {
    let teq = unsafe { GetModuleHandleW(wide("tequila_native.dll").as_ptr()) };
    if teq.is_null() { return; }
    let dxgi = unsafe { LoadLibraryW(wide("dxgi.dll").as_ptr()) };
    if dxgi.is_null() { return; }
    let mut count = 0u32;
    for (name, slot, hook_fn) in [
        (b"CreateDXGIFactory1\0".as_slice(), &ORIG_CREATE_FACTORY1, hook_create_factory1 as *const () as usize),
        (b"CreateDXGIFactory2\0".as_slice(), &ORIG_CREATE_FACTORY2, hook_create_factory2 as *const () as usize),
    ] {
        let real = unsafe { GetProcAddress(dxgi, name.as_ptr()) } as usize;
        if real == 0 { continue; }
        slot.store(real, Ordering::Release);
        if unsafe { iat_hook_module(teq, real, hook_fn) } { count += 1; }
    }
    log::info(&format!("tequila: hooked {count} DXGI factory IAT entries on tequila_native.dll"));
}

pub fn install_cnf_factory_hook() {
    let dxgi = unsafe { LoadLibraryW(wide("dxgi.dll").as_ptr()) };
    if dxgi.is_null() {
        log::info("cnf: LoadLibraryW(dxgi.dll) failed");
        return;
    }
    let p = unsafe { GetProcAddress(dxgi, b"CreateDXGIFactory2\0".as_ptr()) };
    if p.is_null() {
        log::info("cnf: GetProcAddress(CreateDXGIFactory2) failed");
        return;
    }
    let create: unsafe extern "system" fn(u32, *const u8, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(p) };
    // IID_IDXGIFactory2 {50c83a1c-e072-4c48-87b0-3630fa36a6d0}
    const IID_FACTORY2: [u8; 16] = [
        0x1c, 0x3a, 0xc8, 0x50, 0x72, 0xe0, 0x48, 0x4c,
        0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0,
    ];
    let mut fac: *mut c_void = std::ptr::null_mut();
    let hr = unsafe { create(0, IID_FACTORY2.as_ptr(), &mut fac) };
    if hr < 0 || fac.is_null() {
        log::info(&format!("cnf: temp CreateDXGIFactory2 failed (hr={hr:#x})"));
        return;
    }
    unsafe {
        inspect_factory(fac);
        let vtbl = *(fac as *const *const usize);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        release(fac);
    }
    log::info(&format!("cnf: vtable-hooked IDXGIFactory2::CreateSwapChainForHwnd (hooked={})", HOOKED_FACTORY.load(Ordering::Acquire)));
}