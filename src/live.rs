//! Live runtime controls: updates FOV floats inside installed code caves without
//! re-hooking, and watches vicewide.ini for hot-reloads.
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use crate::options::{self, Options};
use crate::sys::VirtualProtect;

static CUTSCENE_FOV_ADDR: AtomicUsize = AtomicUsize::new(0);
static TP_FOV_ADDR: AtomicUsize = AtomicUsize::new(0);
static FP_FOV_ADDR: AtomicUsize = AtomicUsize::new(0);
static VEH_FOV_ADDR: AtomicUsize = AtomicUsize::new(0);
static VEH_HEIGHT_ADDR: AtomicUsize = AtomicUsize::new(0);

static SAFEZONE_CAVE_ADDR: AtomicUsize = AtomicUsize::new(0);
static SAFEZONE_LIVE_ADDR: AtomicUsize = AtomicUsize::new(0);

pub fn register_safezone_live(addr: usize) {
    SAFEZONE_LIVE_ADDR.store(addr, Ordering::Release);
}
static SAFEZONE_MIN_ADDR: AtomicUsize = AtomicUsize::new(0);
static CUR_SZ_X: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f6e147b);
static CUR_SZ_Y: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f6e147b);

pub fn register_safezone_addrs(cave: usize, min_data: usize, min_x: f32, min_y: f32) {
    SAFEZONE_CAVE_ADDR.store(cave, Ordering::Release);
    SAFEZONE_MIN_ADDR.store(min_data, Ordering::Release);
    CUR_SZ_X.store(min_x.clamp(0.1, 0.93).to_bits(), Ordering::Release);
    CUR_SZ_Y.store(min_y.clamp(0.1, 0.93).to_bits(), Ordering::Release);
}


fn write_safezone_slots() -> bool {
    let (cave, min_data) = (SAFEZONE_CAVE_ADDR.load(Ordering::Acquire), SAFEZONE_MIN_ADDR.load(Ordering::Acquire));
    if cave == 0 || min_data == 0 { return false; }
    let mx = f32::from_bits(CUR_SZ_X.load(Ordering::Acquire));
    let my = f32::from_bits(CUR_SZ_Y.load(Ordering::Acquire));
    write_f32_range(cave, mx, 0.1, 0.93) && write_f32_range(cave + 4, my, 0.1, 0.93)
        && write_f32_range(cave + 0x10, mx.min(0.70), 0.1, 0.70)
        && write_f32_range(cave + 0x14, my.min(0.70), 0.1, 0.70)
        && write_f32_range(min_data, mx.min(my), 0.1, 0.93)
        && { let l = SAFEZONE_LIVE_ADDR.load(Ordering::Acquire); if l != 0 { write_f32_range(l, if mx >= 0.929 { 1.0 } else { mx }, 0.1, 1.0) && write_f32_range(l + 4, if my >= 0.929 { 1.0 } else { my }, 0.1, 1.0) } else { true } }
}

pub fn set_safezone_min_x(v: f32) -> bool { CUR_SZ_X.store(v.clamp(0.1, 0.93).to_bits(), Ordering::Release); write_safezone_slots() }
pub fn set_safezone_min_y(v: f32) -> bool { CUR_SZ_Y.store(v.clamp(0.1, 0.93).to_bits(), Ordering::Release); write_safezone_slots() }


pub fn register_fov_addrs(cutscene: Option<usize>, tp: Option<usize>, fp: Option<usize>, veh: Option<usize>, veh_h: Option<usize>) {
    if let Some(a) = cutscene {
        CUTSCENE_FOV_ADDR.store(a, Ordering::Release);
    }
    if let Some(a) = tp {
        TP_FOV_ADDR.store(a, Ordering::Release);
    }
    if let Some(a) = fp {
        FP_FOV_ADDR.store(a, Ordering::Release);
    }
    if let Some(a) = veh {
        VEH_FOV_ADDR.store(a, Ordering::Release);
    }
    if let Some(a) = veh_h {
        VEH_HEIGHT_ADDR.store(a, Ordering::Release);
    }
}

fn write_f32_range(addr: usize, value: f32, min: f32, max: f32) -> bool {
    if addr == 0 {
        return false;
    }
    let bytes = value.clamp(min, max).to_le_bytes();
    unsafe {
        let mut old = 0u32;
        if VirtualProtect(addr as *mut c_void, 4, 0x40, &mut old) == 0 {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, 4);
        VirtualProtect(addr as *mut c_void, 4, old, &mut old);
    }
    true
}

fn write_f32(addr: usize, value: f32) -> bool { write_f32_range(addr, value, 0.5, 2.0) }

pub fn set_cutscene_fov(scale: f32) -> bool {
    write_f32(CUTSCENE_FOV_ADDR.load(Ordering::Acquire), scale)
}

pub fn set_tp_fov(scale: f32) -> bool {
    TARGET_TP_FOV.store(scale.clamp(0.5, 2.0).to_bits(), Ordering::Release);
    true
}

pub fn set_fp_fov(scale: f32) -> bool {
    write_f32(FP_FOV_ADDR.load(Ordering::Acquire), scale)
}

pub fn set_veh_fov(scale: f32) -> bool {
    TARGET_VEH_FOV.store(scale.clamp(0.5, 2.0).to_bits(), Ordering::Release);
    true
}

pub fn set_veh_height(offset: f32) -> bool {
    TARGET_VEH_H.store(offset.clamp(-1.5, 3.0).to_bits(), Ordering::Release);
    true
}

/// Apply all live-configurable values from Options into installed caves.
pub fn apply(o: &Options) {
    let cs = o.fov.unwrap_or(1.0) as f32;
    let tp = o.tp_fov.unwrap_or(1.0) as f32;
    let fp = o.fp_fov.unwrap_or(1.0) as f32;
    let vh = o.veh_fov.unwrap_or(1.0) as f32;
    let vhh = o.veh_height.unwrap_or(0.0) as f32;
    let a = set_cutscene_fov(cs);
    let b = set_tp_fov(tp);
    let c = set_fp_fov(fp);
    let d = set_veh_fov(vh);
    let e = set_veh_height(vhh);
    if a || b || c || d || e {
        crate::log::info(&format!(
            "hot-reload applied: cutscene_fov={cs:.2}, thirdperson_fov={tp:.2}, firstperson_fov={fp:.2}, vehicle_fov={vh:.2}, vehicle_cam_height={vhh:.2}"
        ));
    }
}

/// Watches vicewide.ini and hot-reloads live settings whenever saved.
pub fn hot_reload_watcher() {
    let path = options::ini_path();
    let mut last_mod: Option<SystemTime> = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let cur_mod = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if cur_mod.is_some() && cur_mod != last_mod {
            last_mod = cur_mod;
            if let Some(o) = options::read_current() {
                apply(&o);
            }
        }
    }
}

static IN_VEH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TARGET_TP_FOV: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1.0f32.to_bits());
static TARGET_VEH_FOV: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1.0f32.to_bits());
static TARGET_VEH_H: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0.0f32.to_bits());
static SMOOTH_STATE: std::sync::Mutex<(f32, f32, Option<std::time::Instant>)> = std::sync::Mutex::new((1.0, 0.0, None));

pub fn in_veh_ptr() -> usize {
    (&IN_VEH as *const std::sync::atomic::AtomicBool) as usize
}

/// Smoothly ease 3rd-person FOV and vehicle camera height when entering/exiting vehicles.
pub fn tick_camera_smooth() {
    let mut g = match SMOOTH_STATE.try_lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let now = std::time::Instant::now();
    let dt = g.2.map_or(0.016, |last| now.duration_since(last).as_secs_f32().clamp(0.0, 0.1));
    g.2 = Some(now);
    let in_v = IN_VEH.load(Ordering::Relaxed);
    let t_fov = f32::from_bits(if in_v {
        TARGET_VEH_FOV.load(Ordering::Relaxed)
    } else {
        TARGET_TP_FOV.load(Ordering::Relaxed)
    });
    let t_h = if in_v { f32::from_bits(TARGET_VEH_H.load(Ordering::Relaxed)) } else { 0.0 };
    let k = 1.0 - (-dt * 6.5).exp();
    let (prev_fov, prev_h) = (g.0, g.1);
    let next_fov = if (t_fov - prev_fov).abs() < 0.0005 { t_fov } else { prev_fov + (t_fov - prev_fov) * k };
    let next_h = if (t_h - prev_h).abs() < 0.0005 { t_h } else { prev_h + (t_h - prev_h) * k };
    if (next_fov - prev_fov).abs() > 1e-6 || (next_h - prev_h).abs() > 1e-6 {
        g.0 = next_fov;
        g.1 = next_h;
        let _ = write_f32(TP_FOV_ADDR.load(Ordering::Acquire), next_fov);
        let _ = write_f32(VEH_FOV_ADDR.load(Ordering::Acquire), next_fov);
        let _ = write_f32_range(VEH_HEIGHT_ADDR.load(Ordering::Acquire), next_h, -1.5, 3.0);
    }
}
