//! ViceWide by Huke: ultrawide, FOV, and live settings mod for GTA VI (LMB).
//! Options (vicewide.ini, created on first start next to dxgi.dll).
#![allow(unsafe_code)]
mod cnf_pso;
mod dxgi_hook;
mod live;
mod ui;
mod log;
mod options;
mod patches;
mod proxy;
mod xinput_proxy;
mod sys;
mod tiles;
#[cfg(feature = "vpad")]
mod vpad;
mod window;

use std::ffi::c_void;

use sys::{SetEnvironmentVariableW, wide};

fn set_env(k: &str, v: &str) {
    unsafe { SetEnvironmentVariableW(wide(k).as_ptr(), wide(v).as_ptr()) };
}


pub(crate) fn is_cnf() -> bool {
    unsafe extern "system" {
        fn GetModuleFileNameW(h: *mut c_void, buf: *mut u16, size: u32) -> u32;
    }
    let mut buf = [0u16; 260];
    let n = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() { return false; }
    let s = String::from_utf16_lossy(&buf[..n]).to_ascii_lowercase();
    s.ends_with("\\cnf.exe") || s == "cnf.exe"
}
pub(crate) fn is_tequila_native() -> bool {
    unsafe { !sys::GetModuleHandleW(wide("tequila_native.dll").as_ptr()).is_null() }
}

fn check_tequila_ultrawide(disable: bool, res: Option<(u32, u32)>) {
    if !is_tequila_native() { return; }
    if let Some((w, h)) = res {
        let mode = format!("{w}x{h}");
        set_env("LARP_DISPLAY_MODE", &mode);
        set_env("LARP_RESOLUTION", &mode);
        log::info(&format!("tequila: set LARP_DISPLAY_MODE/LARP_RESOLUTION={mode}"));
    }
    dxgi_hook::install_tequila_factory_hook();
    if disable {
        set_env("LARP_ULTRAWIDE", "0");
        log::info("tequila: detected tequila_native.dll; set LARP_ULTRAWIDE=0 to avoid double-patching");
    }
    let env_off = std::env::var("LARP_ULTRAWIDE")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
        .unwrap_or(false);
    if let Ok(appdata) = std::env::var("APPDATA") {
        let cfg = std::path::PathBuf::from(appdata).join("app.tequila.launcher").join("launcher-config.json");
        if let Ok(text) = std::fs::read_to_string(&cfg) {
            let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            if compact.contains("\"ultrawide\":true") && !env_off {
                log::info("warning: Tequila launcher-config.json has ultrawide=true; turn Ultrawide OFF in Tequila if you see conflicts");
            }
        }
    }
}
/// Warn early if Wine loaded its builtin d3d12.dll instead of vkd3d-proton.
fn check_wine_d3d12() {
    let wine = unsafe {
        let ntdll = sys::GetModuleHandleW(wide("ntdll.dll").as_ptr());
        !ntdll.is_null() && !sys::GetProcAddress(ntdll, b"wine_get_version\0".as_ptr()).is_null()
    };
    if !wine { return; }
    let builtin_d3d12 = unsafe {
        let d3d12 = sys::GetModuleHandleW(wide("d3d12.dll").as_ptr());
        !d3d12.is_null() && !sys::GetProcAddress(d3d12, b"D3D12CoreCreateLayeredDevice\0".as_ptr()).is_null()
    };
    if !builtin_d3d12 { return; }
    let ovr = std::env::var("WINEDLLOVERRIDES").unwrap_or_default();
    let lower = ovr.to_ascii_lowercase();
    if lower.contains("dxgi") && !lower.contains("d3d12") {
        log::info(&format!("warning: Wine loaded builtin d3d12.dll instead of vkd3d-proton because WINEDLLOVERRIDES ({ovr}) lacks d3d12,d3d12core=n"));
    } else {
        log::info("warning: Wine loaded builtin d3d12.dll instead of vkd3d-proton (check WINEDLLOVERRIDES includes d3d12,d3d12core=n)");
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(_h: *mut c_void, reason: u32, _r: *mut c_void) -> i32 {
    if reason == 1 {
        check_wine_d3d12();
        #[cfg(feature = "vpad")]
        std::thread::spawn(vpad::install);
        patches::restore_exe();
        let o = options::options();
        if let Some((w, h)) = o.res {
            set_env("VICTORY_DISPLAY_MODE", &format!("{w}x{h}"));
            set_env("VICTORY_NATIVE_1440P", "0");
            set_env("VICTORY_RENDER_1080P", "0");
        }
        if o.disable_upscaling == options::DisableUpscaling::Full {
            for (var, label) in [("VICTORY_FSR_4K", "FSR"), ("VICTORY_FSR_PATH", "FSR"), ("VICTORY_DLSS", "DLSS")] {
                if let Ok(v) = std::env::var(var) && !v.is_empty() && v != "0" {
                    log::info(&format!("disable_upscaling = full: detected {label} ({var}={v}), overriding to 0"));
                }
                set_env(var, "0");
            }
        }
        if o.disable_upscaling != options::DisableUpscaling::Off {
            if let Ok(v) = std::env::var("VICTORY_RENDER_SCALE") && v.trim() != "1" {
                log::info(&format!(
                    "disable_upscaling = {}: VICTORY_RENDER_SCALE={v} overridden to 1",
                    match o.disable_upscaling {
                        options::DisableUpscaling::Game => "game",
                        _ => "full",
                    }
                ));
            }
            set_env("VICTORY_RENDER_SCALE", "1");
        }
        check_tequila_ultrawide(patches::wanted(&o), o.res);
        if patches::wanted(&o) {
            set_env("VICTORY_NO_UW", "1");
            let o2 = o.clone();
            if is_cnf() { log::info("cnf.exe detected: clean v0.6.0 mode"); std::thread::spawn(dxgi_hook::install_cnf_factory_hook); std::thread::spawn(cnf_pso::install_early); }
            std::thread::spawn(move || patches::memory_patcher(o2));
            std::thread::spawn(live::hot_reload_watcher);
        }
        if o.borderless != options::Borderless::Off {
            let (mode, res) = (o.borderless, o.res);
            std::thread::spawn(move || window::borderless_watcher(mode, res));
        }
    }
    1
}
