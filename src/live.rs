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
    write_f32(TP_FOV_ADDR.load(Ordering::Acquire), scale)
}

pub fn set_fp_fov(scale: f32) -> bool {
    write_f32(FP_FOV_ADDR.load(Ordering::Acquire), scale)
}

pub fn set_veh_fov(scale: f32) -> bool {
    write_f32(VEH_FOV_ADDR.load(Ordering::Acquire), scale)
}

pub fn set_veh_height(offset: f32) -> bool {
    write_f32_range(VEH_HEIGHT_ADDR.load(Ordering::Acquire), offset, -1.5, 3.0)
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
