//! The proxy: this dll is named dxgi.dll, so VIctory loads it; it forwards everything to the real one.
#![allow(unsafe_code, non_snake_case)]
use std::ffi::c_void;

use crate::sys::*;

fn real(name: &[u8]) -> *mut c_void {
    static LIB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let lib = *LIB.get_or_init(|| {
        let mut b = [0u16; 512];
        let n = unsafe { GetSystemDirectoryW(b.as_mut_ptr(), 512) } as usize;
        let mut p = String::from_utf16_lossy(&b[..n]);
        p.push_str("\\dxgi.dll");
        unsafe { LoadLibraryW(wide(&p).as_ptr()) as usize }
    });
    unsafe { GetProcAddress(lib as *mut c_void, name.as_ptr()) }
}

macro_rules! forward {
    ($name:ident, $sym:expr, ($($a:ident: $t:ty),*), $fallback:expr) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($a: $t),*) -> i32 {
            let p = real($sym);
            if p.is_null() { return $fallback; }
            let f: unsafe extern "system" fn($($t),*) -> i32 = unsafe { std::mem::transmute(p) };
            unsafe { f($($a),*) }
        }
    };
}
const E_FAIL: i32 = 0x8000_4005u32 as i32;
forward!(CreateDXGIFactory, b"CreateDXGIFactory\0", (riid: *const c_void, out: *mut *mut c_void), E_FAIL);
forward!(CreateDXGIFactory1, b"CreateDXGIFactory1\0", (riid: *const c_void, out: *mut *mut c_void), E_FAIL);
#[unsafe(no_mangle)]
pub unsafe extern "system" fn CreateDXGIFactory2(flags: u32, riid: *const c_void, out: *mut *mut c_void) -> i32 {
    let p = real(b"CreateDXGIFactory2\0");
    if p.is_null() { return E_FAIL; }
    let f: unsafe extern "system" fn(u32, *const c_void, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(p) };
    let hr = unsafe { f(flags, riid, out) };
    if hr >= 0 && !out.is_null() && !unsafe { (*out).is_null() } {
        unsafe { crate::dxgi_hook::inspect_factory(*out) };
    }
    hr
}
forward!(CreateDXGIFactoryInternal, b"CreateDXGIFactoryInternal\0", (riid: *const c_void, out: *mut *mut c_void), E_FAIL);
forward!(DXGIDeclareAdapterRemovalSupport, b"DXGIDeclareAdapterRemovalSupport\0", (), 0);
forward!(DXGIGetDebugInterface1, b"DXGIGetDebugInterface1\0", (flags: u32, riid: *const c_void, out: *mut *mut c_void), E_FAIL);
