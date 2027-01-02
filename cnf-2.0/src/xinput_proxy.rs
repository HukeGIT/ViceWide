//! XInput 1.4 proxy for CNF 2.0 so ViceWide loads without placing dxgi.dll in the game folder
//! (avoiding MFG-Unlocker's dxgi.dll(local) double-proxy 1 FPS stall).
#![allow(unsafe_code, non_snake_case)]
use std::ffi::c_void;
use crate::sys::*;

fn real(name: &[u8]) -> *mut c_void {
    static LIB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let lib = *LIB.get_or_init(|| {
        let mut b = [0u16; 512];
        let n = unsafe { GetSystemDirectoryW(b.as_mut_ptr(), 512) } as usize;
        let mut p = String::from_utf16_lossy(&b[..n]);
        p.push_str("\\xinput1_4.dll");
        unsafe { LoadLibraryW(wide(&p).as_ptr()) as usize }
    });
    unsafe { GetProcAddress(lib as *mut c_void, name.as_ptr()) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetState(idx: u32, state: *mut c_void) -> u32 {
    let p = real(b"XInputGetState\0");
    if p.is_null() { return 1167; }
    let f: unsafe extern "system" fn(u32, *mut c_void) -> u32 = unsafe { std::mem::transmute(p) };
    unsafe { f(idx, state) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputSetState(idx: u32, vib: *const c_void) -> u32 {
    let p = real(b"XInputSetState\0");
    if p.is_null() { return 1167; }
    let f: unsafe extern "system" fn(u32, *const c_void) -> u32 = unsafe { std::mem::transmute(p) };
    unsafe { f(idx, vib) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetCapabilities(idx: u32, flags: u32, caps: *mut c_void) -> u32 {
    let p = real(b"XInputGetCapabilities\0");
    if p.is_null() { return 1167; }
    let f: unsafe extern "system" fn(u32, u32, *mut c_void) -> u32 = unsafe { std::mem::transmute(p) };
    unsafe { f(idx, flags, caps) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputEnable(enable: i32) {
    let p = real(b"XInputEnable\0");
    if p.is_null() { return; }
    let f: unsafe extern "system" fn(i32) = unsafe { std::mem::transmute(p) };
    unsafe { f(enable) };
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetAudioDeviceIds(
    idx: u32, render_id: *mut u16, render_cnt: *mut u32, cap_id: *mut u16, cap_cnt: *mut u32,
) -> u32 {
    let p = real(b"XInputGetAudioDeviceIds\0");
    if p.is_null() { return 1167; }
    let f: unsafe extern "system" fn(u32, *mut u16, *mut u32, *mut u16, *mut u32) -> u32 = unsafe { std::mem::transmute(p) };
    unsafe { f(idx, render_id, render_cnt, cap_id, cap_cnt) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetBatteryInformation(idx: u32, dev_type: u8, info: *mut c_void) -> u32 {
    let p = real(b"XInputGetBatteryInformation\0");
    if p.is_null() { return 1167; }
    let f: unsafe extern "system" fn(u32, u8, *mut c_void) -> u32 = unsafe { std::mem::transmute(p) };
    unsafe { f(idx, dev_type, info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn XInputGetKeystroke(idx: u32, reserved: u32, ks: *mut c_void) -> u32 {
    let p = real(b"XInputGetKeystroke\0");
    if p.is_null() { return 4306; }
    let f: unsafe extern "system" fn(u32, u32, *mut c_void) -> u32 = unsafe { std::mem::transmute(p) };
    unsafe { f(idx, reserved, ks) }
}