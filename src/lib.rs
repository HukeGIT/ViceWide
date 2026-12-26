//! ViceWide by Huke: ultrawide, FOV, and live settings mod for GTA VI (LMB).
//! Options (vicewide.ini, created on first start next to dxgi.dll).
#![allow(unsafe_code)]
mod live;
mod overlay;
mod log;
mod options;
mod patches;
mod proxy;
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
        if patches::wanted(&o) {
            set_env("VICTORY_NO_UW", "1");
            let o2 = o.clone();
            std::thread::spawn(move || patches::memory_patcher(o2));
            std::thread::spawn(live::hot_reload_watcher);
        overlay::spawn();
        }
        if o.borderless != options::Borderless::Off {
            let (mode, res) = (o.borderless, o.res);
            std::thread::spawn(move || window::borderless_watcher(mode, res));
        }
    }
    1
}
