//! Pure offscreen UI state and GTA VI / Vice City themed RGBA renderer
//! for the in-game D3D12 overlay (zero external assets, zero idle GPU cost).
#![allow(unsafe_code, non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use crate::live;
use crate::log;
use crate::options;
use crate::sys::{wide, Rect};

pub const UI_W: i32 = 380;
pub const UI_H: i32 = 620;
const HEADER_H: i32 = 84;
const PAD: i32 = 18;
const SEC_H: i32 = 22;
const SLIDER_H: i32 = 42;
const SLIDER_Y0: i32 = HEADER_H + 10;
const SECTIONS: [(usize, &str); 3] = [(0, "FOV"), (4, "CAMERA"), (5, "HUD")];
const HK_Y: i32 = SLIDER_Y0 + 8 * SLIDER_H + 3 * SEC_H + 10;
const BTN_Y: i32 = HK_Y + 40;

fn slider_y(i: usize) -> i32 {
    let mut y = SLIDER_Y0;
    for j in 0..=i {
        if SECTIONS.iter().any(|&(idx, _)| idx == j) { y += SEC_H; }
        if j == i { return y; }
        y += SLIDER_H;
    }
    y
}

fn section_y(first_slider: usize) -> i32 {
    slider_y(first_slider) - SEC_H
}
const BTN_H: i32 = 32;
const BTN_GAP: i32 = 10;

const TRANSPARENT: i32 = 1;
const DT_LEFT: u32 = 0x0000;
const DT_CENTER: u32 = 0x0001;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;

const FW_NORMAL: i32 = 400;
const FW_SEMIBOLD: i32 = 600;
const FW_EXTRABOLD: i32 = 800;
const CLEARTYPE_QUALITY: u32 = 5;
const DEFAULT_CHARSET: u32 = 1;
const BI_RGB: u32 = 0;

// GDI COLORREF is 0x00BBGGRR
const COL_TEXT: u32 = 0x00FF_F9FA;
const COL_MUTED: u32 = 0x00C8_B2C4;
const COL_CYAN: u32 = 0x00F6_F936;      // #36F9F6
const COL_PINK: u32 = 0x009E_4DFF;      // #FF4D9E
const COL_CORAL: u32 = 0x0066_9BFF;     // #FF9B66

#[repr(C)]
struct BitmapInfoHeader {
    biSize: u32, biWidth: i32, biHeight: i32, biPlanes: u16, biBitCount: u16,
    biCompression: u32, biSizeImage: u32, biXPelsPerMeter: i32, biYPelsPerMeter: i32,
    biClrUsed: u32, biClrImportant: u32,
}
#[repr(C)]
struct BitmapInfo { bmiHeader: BitmapInfoHeader, bmiColors: [u32; 1] }

#[cfg_attr(windows, link(name = "user32"))]
unsafe extern "system" {
    fn DrawTextW(hdc: *mut c_void, s: *const u16, n: i32, r: *mut Rect, fmt: u32) -> i32;
}
#[cfg_attr(windows, link(name = "gdi32"))]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn CreateDIBSection(
        hdc: *mut c_void, bmi: *const BitmapInfo, usage: u32,
        bits: *mut *mut c_void, sec: *mut c_void, off: u32,
    ) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn DeleteObject(obj: *mut c_void) -> i32;
    fn SelectObject(hdc: *mut c_void, obj: *mut c_void) -> *mut c_void;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, col: u32) -> u32;
    fn GdiFlush() -> i32;
    fn CreateFontW(
        h: i32, w: i32, esc: i32, ori: i32, weight: i32, italic: u32, ul: u32, strike: u32,
        charset: u32, out_prec: u32, clip_prec: u32, qual: u32, pitch: u32, face: *const u16,
    ) -> *mut c_void;
}

#[derive(Clone, Copy)]
struct SliderDef {
    label: &'static str,
    min: f32,
    max: f32,
    default: f32,
    restart: bool,
}

const SLIDERS: [SliderDef; 8] = [
    SliderDef { label: "Third-Person FOV", min: 0.50, max: 2.00, default: 1.00, restart: false },
    SliderDef { label: "First-Person FOV", min: 0.50, max: 2.00, default: 1.00, restart: false },
    SliderDef { label: "Vehicle FOV",      min: 0.50, max: 2.00, default: 1.00, restart: false },
    SliderDef { label: "Cutscene FOV",       min: 0.50, max: 2.00, default: 1.00, restart: false },
    SliderDef { label: "Vehicle Cam Height", min: -1.50, max: 3.00, default: 0.00, restart: false },
    SliderDef { label: "Safe Zone Min X",  min: 0.10, max: 0.93, default: 0.93, restart: false },
    SliderDef { label: "Safe Zone Min Y",  min: 0.10, max: 0.93, default: 0.93, restart: false },
    SliderDef { label: "HUD Scale",        min: 0.80, max: 2.00, default: 1.00, restart: true },
];

const BUTTONS: [&str; 3] = ["Reload", "Save", "Reset"];

struct UiState {
    values: [f32; 8],
    visible: bool,
    loaded: bool,
    dirty: bool,
    pos_x: i32,
    pos_y: i32,
    dragging_panel: bool,
    drag_off_x: i32,
    drag_off_y: i32,
    dragging_slider: Option<usize>,
    hover_btn: Option<usize>,
    hover_close: bool,
    hover_hk: bool,
    binding_key: bool,
    hotkey_mods: u8,
    hotkey_vk: usize,
    status: String,
    toast_start: Option<Instant>,
    gameplay_at: Option<Instant>,
    toast_done: bool,
}

static STATE: Mutex<UiState> = Mutex::new(UiState {
    values: [1.0, 1.0, 1.0, 1.0, 0.0, 0.93, 0.93, 1.0],
    visible: false,
    loaded: false,
    dirty: true,
    pos_x: 48,
    pos_y: 48,
    dragging_panel: false,
    drag_off_x: 0,
    drag_off_y: 0,
    dragging_slider: None,
    hover_btn: None,
    hover_close: false,
    hover_hk: false,
    binding_key: false,
    hotkey_mods: 0,
    hotkey_vk: 0x7B,
    status: String::new(),
    toast_start: None,
    gameplay_at: None,
    toast_done: false,
});

pub const MOD_CTRL: u8 = 1;
pub const MOD_ALT: u8 = 2;
pub const MOD_SHIFT: u8 = 4;

pub fn is_modifier_vk(vk: usize) -> bool {
    matches!(vk, 0x10..=0x12 | 0xA0..=0xA5)
}

pub fn combo_name(mods: u8, vk: usize) -> String {
    let mut parts = Vec::new();
    if mods & MOD_CTRL != 0 { parts.push("Ctrl".to_string()); }
    if mods & MOD_ALT != 0 { parts.push("Alt".to_string()); }
    if mods & MOD_SHIFT != 0 { parts.push("Shift".to_string()); }
    let key = match vk {
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0x2D => "Ins".to_string(),
        0x2E => "Del".to_string(),
        0x21 => "PgUp".to_string(),
        0x22 => "PgDn".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0xC0 => "`".to_string(),
        0x09 => "Tab".to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        _ => format!("VK{vk:X}"),
    };
    parts.push(key);
    parts.join("+")
}

fn parse_combo(s: &str) -> Option<(u8, usize)> {
    let mut mods = 0u8;
    let mut vk = None;
    for tok in s.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        match tok.as_str() {
            "CTRL" | "CONTROL" => mods |= MOD_CTRL,
            "ALT" => mods |= MOD_ALT,
            "SHIFT" => mods |= MOD_SHIFT,
            "" => {}
            k => {
                vk = if let Some(n) = k.strip_prefix('F').and_then(|r| r.parse::<usize>().ok()).filter(|n| (1..=12).contains(n)) {
                    Some(0x6F + n)
                } else if let Some(n) = k.strip_prefix("NUM").and_then(|r| r.parse::<usize>().ok()).filter(|n| *n <= 9) {
                    Some(0x60 + n)
                } else if k.len() == 1 && k.as_bytes()[0].is_ascii_uppercase() {
                    Some(k.as_bytes()[0] as usize)
                } else if k == "`" {
                    Some(0xC0)
                } else {
                    match k {
                        "INS" | "INSERT" => Some(0x2D),
                        "DEL" | "DELETE" => Some(0x2E),
                        "PGUP" | "PAGEUP" => Some(0x21),
                        "PGDN" | "PAGEDOWN" => Some(0x22),
                        "HOME" => Some(0x24),
                        "END" => Some(0x23),
                        "TAB" => Some(0x09),
                        _ => k.strip_prefix("VK").and_then(|h| usize::from_str_radix(h, 16).ok()),
                    }
                };
            }
        }
    }
    vk.map(|v| (mods, v))
}

pub fn hotkey_combo() -> (u8, usize) {
    let mut st = STATE.lock().unwrap();
    if !st.loaded {
        if let Some((m, k)) = options::read_key_str("menu_key").and_then(|s| parse_combo(&s)) {
            st.hotkey_mods = m;
            st.hotkey_vk = k;
        }
        st.loaded = true;
    }
    (st.hotkey_mods, st.hotkey_vk)
}

pub fn is_binding_key() -> bool { STATE.lock().unwrap().binding_key }

pub fn capture_hotkey(mods: u8, vk: usize) -> bool {
    if is_modifier_vk(vk) { return false; } // Wait for the actual non-modifier key
    let mut st = STATE.lock().unwrap();
    if !st.binding_key { return false; }
    st.binding_key = false;
    if vk == 0x1B {
        st.status = "Hotkey change cancelled".to_string();
    } else {
        st.hotkey_mods = mods;
        st.hotkey_vk = vk;
        let name = combo_name(mods, vk);
        let _ = options::save_keys(&[("menu_key", name.clone())]);
        log::info(&format!("overlay: menu hotkey set to {name}"));
        st.status = format!("Hotkey set to {name}");
    }
    st.dirty = true;
    true
}

fn hk_rect() -> Rect { Rect { l: UI_W - PAD - 122, t: HK_Y, r: UI_W - PAD, b: HK_Y + 26 } }
fn load_from_ini(st: &mut UiState) {
    if let Some(o) = options::read_current() {
        st.values[0] = o.tp_fov.unwrap_or(1.0) as f32;
        st.values[1] = o.fp_fov.unwrap_or(1.0) as f32;
        st.values[2] = o.veh_fov.unwrap_or(1.0) as f32;
        st.values[3] = o.fov.unwrap_or(1.0) as f32;
        st.values[4] = o.veh_height.unwrap_or(0.0) as f32;
        st.values[5] = o.safezone_min_x.unwrap_or(0.93) as f32;
        st.values[6] = o.safezone_min_y.unwrap_or(0.93) as f32;
        st.values[7] = o.hud_scale.unwrap_or(1.0) as f32;
    }
    if let Some(x) = options::read_key_i32("menu_x") { st.pos_x = x; }
    if let Some(y) = options::read_key_i32("menu_y") { st.pos_y = y; }
    if let Some((m, k)) = options::read_key_str("menu_key").and_then(|s| parse_combo(&s)) { st.hotkey_mods = m; st.hotkey_vk = k; }
    st.loaded = true;
    st.dirty = true;
}

fn save_pos(x: i32, y: i32) {
    let _ = options::save_keys(&[("menu_x", x.to_string()), ("menu_y", y.to_string())]);
}

fn save_all(st: &mut UiState) {
    let pairs = [
        ("thirdperson_fov_scale", format!("{:.2}", st.values[0])),
        ("firstperson_fov_scale", format!("{:.2}", st.values[1])),
        ("vehicle_fov_scale", format!("{:.2}", st.values[2])),
        ("cutscene_fov_scale", format!("{:.2}", st.values[3])),
        ("vehicle_cam_height", format!("{:.2}", st.values[4])),
        ("safezone_min_x", format!("{:.2}", st.values[5])),
        ("safezone_min_y", format!("{:.2}", st.values[6])),
        ("hud_scale", format!("{:.2}", st.values[7])),
        ("menu_x", st.pos_x.to_string()),
        ("menu_y", st.pos_y.to_string()),
        ("menu_key", combo_name(st.hotkey_mods, st.hotkey_vk)),
    ];
    match options::save_keys(&pairs) {
        Ok(()) => {
            log::info("overlay: saved settings");
            st.status = "Saved".to_string();
        }
        Err(e) => st.status = format!("Save failed: {e}"),
    }
    st.dirty = true;
}

fn apply_slider_value(i: usize, v: f32) {
    match i {
        0 => { let _ = live::set_tp_fov(v); }
        1 => { let _ = live::set_fp_fov(v); }
        2 => { let _ = live::set_veh_fov(v); }
        3 => { let _ = live::set_cutscene_fov(v); }
        4 => { let _ = live::set_veh_height(v); }
        5 => { let _ = live::set_safezone_min_x(v); }
        6 => { let _ = live::set_safezone_min_y(v); }
        _ => {}
    }
}

fn slider_track_rect(i: usize) -> Rect {
    let y = slider_y(i) + 25;
    Rect { l: PAD, t: y, r: UI_W - PAD, b: y + 6 }
}

fn btn_rect(i: usize) -> Rect {
    let total_w = UI_W - 2 * PAD;
    let bw = (total_w - 2 * BTN_GAP) / 3;
    let l = PAD + (i as i32) * (bw + BTN_GAP);
    Rect { l, t: BTN_Y, r: l + bw, b: BTN_Y + BTN_H }
}

fn close_rect() -> Rect {
    Rect { l: UI_W - 36, t: 12, r: UI_W - 12, b: 36 }
}

fn in_rect(x: i32, y: i32, r: Rect) -> bool {
    x >= r.l && x <= r.r && y >= r.t && y <= r.b
}

fn update_slider_from_x(st: &mut UiState, i: usize, lx: i32) {
    let r = slider_track_rect(i);
    let t = ((lx - r.l) as f32 / (r.r - r.l) as f32).clamp(0.0, 1.0);
    let d = SLIDERS[i];
    let v = d.min + t * (d.max - d.min);
    let rounded = (v * 100.0).round() / 100.0;
    if (st.values[i] - rounded).abs() > 0.001 {
        st.values[i] = rounded;
        apply_slider_value(i, rounded);
        st.status = if d.restart { "Restart required for this setting".to_string() } else if i == 5 || i == 6 { "Reopen HUD/menu to apply".to_string() } else { String::new() };
        st.dirty = true;
    }
}

static LOADING_SEEN: AtomicBool = AtomicBool::new(false);
static GAMEPLAY_READY: AtomicBool = AtomicBool::new(false);
static LAST_VW: AtomicI32 = AtomicI32::new(0);
static LAST_VH: AtomicI32 = AtomicI32::new(0);

pub fn loading_seen_ptr() -> usize {
    (&LOADING_SEEN as *const AtomicBool) as usize
}

pub fn set_viewport(vw: i32, vh: i32) {
    if vw > 0 { LAST_VW.store(vw, Ordering::Relaxed); }
    if vh > 0 { LAST_VH.store(vh, Ordering::Relaxed); }
}

pub fn gameplay_ready_ptr() -> usize {
    (&GAMEPLAY_READY as *const AtomicBool) as usize
}

/// Returns (elapsed_secs, alpha) while the 2-lap perimeter comet glow should be drawn.
pub fn toast_glow() -> Option<(f32, f32)> {
    let mut st = STATE.lock().unwrap();
    if !LOADING_SEEN.load(Ordering::Acquire) && GAMEPLAY_READY.load(Ordering::Acquire) { LOADING_SEEN.store(true, Ordering::Release); }
    if st.visible || st.toast_done || !LOADING_SEEN.load(Ordering::Acquire) {
        return None;
    }
    let secs = st.toast_start.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
    if secs >= 5.6 {
        return None;
    }
    Some((secs, 1.0))
}

pub fn should_render() -> bool {
    let mut st = STATE.lock().unwrap();
    if !st.loaded { load_from_ini(&mut st); }
    if st.visible {
        st.toast_done = true;
        return true;
    }
    if !LOADING_SEEN.load(Ordering::Acquire) && GAMEPLAY_READY.load(Ordering::Acquire) { LOADING_SEEN.store(true, Ordering::Release); }
    if st.toast_done || !LOADING_SEEN.load(Ordering::Acquire) {
        return false;
    }
    let secs = st.toast_start.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
    let (vw, vh) = (LAST_VW.load(Ordering::Relaxed), LAST_VH.load(Ordering::Relaxed));
    if secs >= 3.0 && GAMEPLAY_READY.load(Ordering::Acquire) && vw > 0 && vh > 0 {
        let gp_secs = st.gameplay_at.get_or_insert_with(|| {
            log::info(&format!("toast: showing resolution {vw}x{vh}"));
            Instant::now()
        }).elapsed().as_secs_f32();
        if gp_secs >= 4.0 {
            st.toast_done = true;
            st.dirty = true;
            return false;
        }
    }
    true
}

pub fn is_visible() -> bool {
    STATE.lock().unwrap().visible
}

pub fn toggle(vw: i32, vh: i32) {
    let mut st = STATE.lock().unwrap();
    st.visible = !st.visible;
    if st.visible {
        load_from_ini(&mut st);
        st.pos_x = st.pos_x.clamp(0, (vw - UI_W).max(0));
        st.pos_y = st.pos_y.clamp(0, (vh - UI_H).max(0));
        st.dirty = true;
    }
}

pub fn panel_pos(vw: i32, vh: i32) -> (i32, i32) {
    let mut st = STATE.lock().unwrap();
    if !st.visible { return (16, 16); }
    let cx = st.pos_x.clamp(0, (vw - UI_W).max(0));
    let cy = st.pos_y.clamp(0, (vh - UI_H).max(0));
    st.pos_x = cx;
    st.pos_y = cy;
    (cx, cy)
}

pub fn on_mouse_down(mx: i32, my: i32) -> bool {
    let mut st = STATE.lock().unwrap();
    if !st.visible { return false; }
    let lx = mx - st.pos_x;
    let ly = my - st.pos_y;
    if lx < 0 || ly < 0 || lx > UI_W || ly > UI_H { return false; }

    if in_rect(lx, ly, close_rect()) {
        st.visible = false;
        st.dragging_panel = false;
        st.dragging_slider = None; st.binding_key = false;
        return true;
    }
    for i in 0..SLIDERS.len() {
        let r = slider_track_rect(i);
        if lx >= r.l - 8 && lx <= r.r + 8 && ly >= r.t - 10 && ly <= r.b + 10 {
            st.dragging_slider = Some(i);
            update_slider_from_x(&mut st, i, lx);
            return true;
        }
    }
    if in_rect(lx, ly, hk_rect()) {
        st.binding_key = !st.binding_key;
        st.status = if st.binding_key { "Press any key (Esc to cancel)".to_string() } else { String::new() };
        st.dirty = true;
        return true;
    }
    for i in 0..BUTTONS.len() {
        if in_rect(lx, ly, btn_rect(i)) {
            match i {
                0 => {
                    load_from_ini(&mut st);
                    for j in 0..5 { apply_slider_value(j, st.values[j]); }
                    log::info("overlay: reloaded settings");
                    st.status = "Reloaded".to_string();
                }
                1 => save_all(&mut st),
                2 => {
                    for (j, d) in SLIDERS.iter().enumerate() {
                        st.values[j] = d.default;
                        apply_slider_value(j, d.default);
                    }
                    st.hotkey_mods = 0; st.hotkey_vk = 0x7B; log::info("overlay: reset settings to defaults");
                    st.status = "Reset to defaults (Save to keep)".to_string();
                }
                _ => {}
            }
            st.dirty = true;
            return true;
        }
    }
    if ly <= HEADER_H {
        st.dragging_panel = true;
        st.drag_off_x = lx;
        st.drag_off_y = ly;
    }
    true
}

pub fn on_mouse_move(mx: i32, my: i32, vw: i32, vh: i32) -> bool {
    let mut st = STATE.lock().unwrap();
    if !st.visible { return false; }
    if st.dragging_panel {
        st.pos_x = (mx - st.drag_off_x).clamp(0, (vw - UI_W).max(0));
        st.pos_y = (my - st.drag_off_y).clamp(0, (vh - UI_H).max(0));
        return true;
    }
    let lx = mx - st.pos_x;
    let ly = my - st.pos_y;
    if let Some(i) = st.dragging_slider {
        update_slider_from_x(&mut st, i, lx);
        return true;
    }
    if lx >= 0 && ly >= 0 && lx <= UI_W && ly <= UI_H {
        let hc = in_rect(lx, ly, close_rect());
        let hhk = in_rect(lx, ly, hk_rect());
        let hb = (0..BUTTONS.len()).find(|&i| in_rect(lx, ly, btn_rect(i)));
        if hc != st.hover_close || hb != st.hover_btn || hhk != st.hover_hk {
            st.hover_close = hc;
            st.hover_btn = hb;
            st.hover_hk = hhk;
            st.dirty = true;
        }
    } else if st.hover_close || st.hover_btn.is_some() {
        st.hover_close = false;
        st.hover_btn = None;
        st.dirty = true;
    }
    false
}

pub fn on_mouse_up() -> bool {
    let mut save = None;
    let consumed = {
        let mut st = STATE.lock().unwrap();
        let was_drag = st.dragging_panel || st.dragging_slider.is_some();
        if st.dragging_panel {
            st.dragging_panel = false;
            save = Some((st.pos_x, st.pos_y));
        }
        st.dragging_slider = None;
        was_drag
    };
    if let Some((x, y)) = save { save_pos(x, y); }
    consumed
}

// --- Procedural pixel helpers (write directly into BGRA top-down DIB) ---

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

#[inline]
fn lerp_rgb(c0: (f32, f32, f32), c1: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    let k = t.clamp(0.0, 1.0);
    (lerp(c0.0, c1.0, k), lerp(c0.1, c1.1, k), lerp(c0.2, c1.2, k))
}

#[inline]
fn put_px(buf: &mut [u8], x: i32, y: i32, r: f32, g: f32, b: f32) {
    if x < 0 || y < 0 || x >= UI_W || y >= UI_H { return; }
    let idx = ((y * UI_W + x) as usize) * 4;
    buf[idx] = b.clamp(0.0, 255.0) as u8;
    buf[idx + 1] = g.clamp(0.0, 255.0) as u8;
    buf[idx + 2] = r.clamp(0.0, 255.0) as u8;
    buf[idx + 3] = 255;
}

#[inline]
fn blend_px(buf: &mut [u8], x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
    if x < 0 || y < 0 || x >= UI_W || y >= UI_H || a <= 0.0 { return; }
    let k = a.clamp(0.0, 1.0);
    let idx = ((y * UI_W + x) as usize) * 4;
    buf[idx] = (buf[idx] as f32 * (1.0 - k) + b * k).clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 * (1.0 - k) + g * k).clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 * (1.0 - k) + r * k).clamp(0.0, 255.0) as u8;
}

fn fill_round_rect(buf: &mut [u8], r: Rect, rad: f32, c: (f32, f32, f32), alpha: f32) {
    let w = (r.r - r.l) as f32;
    let h = (r.b - r.t) as f32;
    let cx = r.l as f32 + w * 0.5;
    let cy = r.t as f32 + h * 0.5;
    let hx = w * 0.5 - rad;
    let hy = h * 0.5 - rad;
    for y in r.t..r.b {
        for x in r.l..r.r {
            let px = (x as f32 + 0.5 - cx).abs() - hx;
            let py = (y as f32 + 0.5 - cy).abs() - hy;
            let dx = px.max(0.0);
            let dy = py.max(0.0);
            let d = (dx * dx + dy * dy).sqrt() + px.max(py).min(0.0) - rad;
            if d < 0.7 {
                let cov = (0.7 - d).clamp(0.0, 1.0);
                blend_px(buf, x, y, c.0, c.1, c.2, alpha * cov);
            }
        }
    }
}

fn stroke_round_rect(buf: &mut [u8], r: Rect, rad: f32, c: (f32, f32, f32), alpha: f32) {
    let w = (r.r - r.l) as f32;
    let h = (r.b - r.t) as f32;
    let cx = r.l as f32 + w * 0.5;
    let cy = r.t as f32 + h * 0.5;
    let hx = w * 0.5 - rad;
    let hy = h * 0.5 - rad;
    for y in r.t..r.b {
        for x in r.l..r.r {
            let px = (x as f32 + 0.5 - cx).abs() - hx;
            let py = (y as f32 + 0.5 - cy).abs() - hy;
            let dx = px.max(0.0);
            let dy = py.max(0.0);
            let d = (dx * dx + dy * dy).sqrt() + px.max(py).min(0.0) - rad;
            if d.abs() < 1.0 {
                let cov = (1.0 - d.abs()).clamp(0.0, 1.0);
                blend_px(buf, x, y, c.0, c.1, c.2, alpha * cov);
            }
        }
    }
}

fn draw_palm(buf: &mut [u8], bx: f32, by: f32, scale: f32, lean: f32) {
    let col = (16.0, 10.0, 24.0);
    // Curved trunk
    let steps = 42;
    let mut tx = bx;
    let mut ty = by;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        tx = bx + lean * t * t * scale;
        ty = by - 58.0 * t * scale;
        let thick = lerp(4.2, 1.4, t) * scale;
        for dy in -4..=4 {
            for dx in -5..=5 {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                if d <= thick {
                    blend_px(buf, (tx + dx as f32) as i32, (ty + dy as f32) as i32, col.0, col.1, col.2, 0.94);
                }
            }
        }
    }
    // 7 sweeping fronds
    let fronds: [(f32, f32, f32); 7] = [
        (-2.7, 26.0, 14.0), (-2.1, 32.0, 12.0), (-1.45, 24.0, 10.0),
        (-0.85, 26.0, 12.0), (-0.3, 30.0, 14.0), (0.25, 24.0, 16.0),
        (2.85, 22.0, 16.0),
    ];
    for (ang, len, droop) in fronds {
        for s in 0..=30 {
            let t = s as f32 / 30.0;
            let fx = tx + ang.cos() * len * t * scale;
            let fy = ty + ang.sin() * len * t * scale * 0.55 + droop * t * t * scale;
            let w = (1.0 - t * 0.72) * 3.2 * scale;
            for dy in -3..=3 {
                for dx in -3..=3 {
                    if ((dx * dx + dy * dy) as f32).sqrt() <= w {
                        blend_px(buf, (fx + dx as f32) as i32, (fy + dy as f32) as i32, col.0, col.1, col.2, 0.92);
                    }
                }
            }
        }
    }
}

fn paint_vice_bg(buf: &mut [u8], values: &[f32; 8], hover_btn: Option<usize>, hover_close: bool, hover_hk: bool, binding_key: bool) {
    // 1. Body dark glass gradient (#16111F -> #100E18)
    for y in HEADER_H..UI_H {
        let t = (y - HEADER_H) as f32 / (UI_H - HEADER_H) as f32;
        let c = lerp_rgb((24.0, 17.0, 34.0), (14.0, 13.0, 22.0), t);
        for x in 0..UI_W {
            put_px(buf, x, y, c.0, c.1, c.2);
        }
    }
    // Subtle magenta ambient glow near top of body
    for y in HEADER_H..(HEADER_H + 60) {
        let fy = 1.0 - (y - HEADER_H) as f32 / 60.0;
        for x in 0..UI_W {
            let fx = 1.0 - ((x as f32 / UI_W as f32) - 0.65).abs() * 1.4;
            if fx > 0.0 {
                blend_px(buf, x, y, 255.0, 46.0, 148.0, fy * fy * fx * 0.14);
            }
        }
    }

    // 2. Vice City sunset header banner
    for y in 0..HEADER_H {
        let ty = y as f32 / HEADER_H as f32;
        let top_c = lerp_rgb((24.0, 15.0, 46.0), (138.0, 26.0, 108.0), (ty * 1.35).min(1.0));
        let bot_c = lerp_rgb((138.0, 26.0, 108.0), (255.0, 108.0, 74.0), ((ty - 0.35) / 0.65).clamp(0.0, 1.0));
        for x in 0..UI_W {
            let tx = x as f32 / UI_W as f32;
            let glow = (tx * 0.95).clamp(0.0, 1.0);
            let c = lerp_rgb(top_c, bot_c, glow * ty.sqrt());
            put_px(buf, x, y, c.0, c.1, c.2);
        }
    }

    // 3. Sliced Outrun sunset sun behind right side of header
    let sx = UI_W as f32 - 86.0;
    let sy = HEADER_H as f32 - 16.0;
    let sr = 38.0;
    for y in 0..HEADER_H {
        // Horizontal retro slice bands on lower half
        let dy = y as f32 - sy;
        let cut = dy > 4.0 && ((y % 7 == 0) || (y % 7 == 1 && dy > 14.0));
        if cut { continue; }
        for x in (UI_W - 160)..UI_W {
            let dx = x as f32 - sx;
            let d = (dx * dx + dy * dy).sqrt();
            if d < sr + 12.0 {
                if d < sr {
                    let st = ((sy + sr - y as f32) / (sr * 2.0)).clamp(0.0, 1.0);
                    let sc = lerp_rgb((255.0, 62.0, 146.0), (255.0, 224.0, 102.0), st);
                    let edge = (sr - d).clamp(0.0, 1.0);
                    blend_px(buf, x, y, sc.0, sc.1, sc.2, 0.92 * edge);
                } else {
                    let halo = (1.0 - (d - sr) / 12.0).clamp(0.0, 1.0);
                    blend_px(buf, x, y, 255.0, 120.0, 130.0, halo * halo * 0.35);
                }
            }
        }
    }

    // 4. Left-to-right readability vignette behind "ViceWide" text
    for y in 0..HEADER_H {
        for x in 0..220 {
            let k = (1.0 - x as f32 / 220.0).powi(2) * 0.58;
            blend_px(buf, x, y, 16.0, 10.0, 28.0, k);
        }
    }

    // 5. Palm silhouettes on the right edge (drawn inside header only)
    draw_palm(buf, UI_W as f32 - 36.0, HEADER_H as f32 + 2.0, 0.98, -18.0);
    draw_palm(buf, UI_W as f32 - 12.0, HEADER_H as f32 + 4.0, 0.72, -14.0);
    // Clean bottom clip so palms don't spill below header
    for y in HEADER_H..(HEADER_H + 5) {
        let t = (y - HEADER_H) as f32 / (UI_H - HEADER_H) as f32;
        let c = lerp_rgb((24.0, 17.0, 34.0), (14.0, 13.0, 22.0), t);
        for x in 0..UI_W { put_px(buf, x, y, c.0, c.1, c.2); }
    }

    // 6. Crisp neon cyan -> hot pink divider bar
    for x in 0..UI_W {
        let tx = x as f32 / UI_W as f32;
        let nc = lerp_rgb((54.0, 249.0, 246.0), (255.0, 77.0, 158.0), tx);
        put_px(buf, x, HEADER_H - 2, nc.0, nc.1, nc.2);
        put_px(buf, x, HEADER_H - 1, nc.0 * 0.7, nc.1 * 0.7, nc.2 * 0.7);
        blend_px(buf, x, HEADER_H, nc.0, nc.1, nc.2, 0.25);
    }

    // 7. Close button pill
    let cr = close_rect();
    fill_round_rect(buf, cr, 6.0, if hover_close { (255.0, 77.0, 158.0) } else { (18.0, 12.0, 28.0) }, if hover_close { 0.85 } else { 0.55 });

    // 8. F10 / Esc subtle pill badge
    fill_round_rect(buf, Rect { l: UI_W - 140, t: 14, r: UI_W - 42, b: 34 }, 9.0, (18.0, 12.0, 28.0), 0.55);
    stroke_round_rect(buf, Rect { l: UI_W - 140, t: 14, r: UI_W - 42, b: 34 }, 9.0, (255.0, 255.0, 255.0), 0.16);

    // 8b. Subtle section divider hairlines
    for &(idx, _) in &SECTIONS {
        let sy = section_y(idx) + SEC_H - 6;
        for x in (PAD + 64)..(UI_W - PAD) {
            let t = (x - (PAD + 64)) as f32 / ((UI_W - PAD) - (PAD + 64)).max(1) as f32;
            let a = (1.0 - t) * 0.45;
            blend_px(buf, x, sy, 255.0, 77.0, 158.0, a);
        }
    }

    // 9. Neon gradient sliders + white-rimmed knobs + value pills
    for (i, d) in SLIDERS.iter().enumerate() {
        let y_lbl = slider_y(i) + 1;
        // Value pill behind numeric readout
        fill_round_rect(buf, Rect { l: UI_W - PAD - 48, t: y_lbl, r: UI_W - PAD, b: y_lbl + 20 }, 6.0, (36.0, 26.0, 48.0), 0.90);
        stroke_round_rect(buf, Rect { l: UI_W - PAD - 48, t: y_lbl, r: UI_W - PAD, b: y_lbl + 20 }, 6.0, (255.0, 77.0, 158.0), 0.28);

        let tr = slider_track_rect(i);
        fill_round_rect(buf, tr, 3.0, (44.0, 34.0, 56.0), 0.95);
        let frac = ((values[i] - d.min) / (d.max - d.min)).clamp(0.0, 1.0);
        let kx = tr.l + (frac * (tr.r - tr.l) as f32).round() as i32;
        if kx > tr.l + 2 {
            let fw = (kx - tr.l).max(1) as f32;
            for y in tr.t..tr.b {
                for x in tr.l..kx {
                    let ft = (x - tr.l) as f32 / fw;
                    let fc = lerp_rgb((54.0, 249.0, 246.0), (255.0, 77.0, 158.0), ft);
                    blend_px(buf, x, y, fc.0, fc.1, fc.2, 0.98);
                }
            }
        }
        // Glowing white-rimmed knob
        let cy = (tr.t + tr.b) as f32 * 0.5;
        let kc = lerp_rgb((54.0, 249.0, 246.0), (255.0, 77.0, 158.0), frac);
        for dy in -10..=10 {
            for dx in -10..=10 {
                let px = kx + dx;
                let py = cy as i32 + dy;
                let dist = ((dx * dx + dy * dy) as f32).sqrt();
                if dist < 10.0 && dist > 6.5 {
                    blend_px(buf, px, py, kc.0, kc.1, kc.2, (1.0 - (dist - 6.5) / 3.5) * 0.45);
                } else if dist <= 6.5 && dist > 4.6 {
                    blend_px(buf, px, py, 255.0, 255.0, 255.0, 0.98);
                } else if dist <= 4.6 {
                    blend_px(buf, px, py, kc.0, kc.1, kc.2, 1.0);
                }
            }
        }
    }

        // 9b. Live Menu Hotkey pill
    let hr = hk_rect();
    let hfill = if binding_key { (78.0, 34.0, 74.0) } else if hover_hk { (58.0, 44.0, 74.0) } else { (36.0, 26.0, 48.0) };
    let hborder = if binding_key { (54.0, 249.0, 246.0) } else if hover_hk { (255.0, 77.0, 158.0) } else { (92.0, 70.0, 112.0) };
    fill_round_rect(buf, hr, 7.0, hfill, 0.95);
    stroke_round_rect(buf, hr, 7.0, hborder, if binding_key || hover_hk { 0.9 } else { 0.55 });

    // 10. Sleek action buttons ("Save" highlighted with pink neon border)
    for i in 0..BUTTONS.len() {
        let r = btn_rect(i);
        let hov = hover_btn == Some(i);
        let fill = if i == 1 {
            if hov { (76.0, 32.0, 62.0) } else { (54.0, 24.0, 46.0) }
        } else if hov {
            (58.0, 44.0, 74.0)
        } else {
            (36.0, 27.0, 46.0)
        };
        let bcol = if i == 1 { (255.0, 77.0, 158.0) } else if hov { (54.0, 249.0, 246.0) } else { (92.0, 70.0, 112.0) };
        fill_round_rect(buf, r, 8.0, fill, 0.95);
        stroke_round_rect(buf, r, 8.0, bcol, if i == 1 || hov { 0.85 } else { 0.55 });
    }

    // 11. Subtle neon border around whole panel
    stroke_round_rect(buf, Rect { l: 1, t: 1, r: UI_W - 1, b: UI_H - 1 }, 10.0, (255.0, 77.0, 158.0), 0.35);
}

unsafe fn draw_str(hdc: *mut c_void, text: &str, mut r: Rect, fmt: u32, color: u32) {
    let w = wide(text);
    unsafe {
        SetTextColor(hdc, color);
        DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut r, fmt | DT_SINGLELINE);
    }
}

/// Returns fresh RGBA8 pixels (UI_W * UI_H * 4) whenever the UI needs re-uploading.
pub fn take_dirty_rgba() -> Option<Vec<u8>> {
    let (visible, toast_secs, toast_ready, toast_alpha, hk_label, dirty) = {
        let mut st = STATE.lock().unwrap();
        if !st.loaded { load_from_ini(&mut st); }
        let (secs, ready, alpha) = if !st.visible && !st.toast_done && LOADING_SEEN.load(Ordering::Acquire) {
            let s = st.toast_start.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
            let fade_in = (s / 0.45).clamp(0.0, 1.0);
            let (vw, vh) = (LAST_VW.load(Ordering::Relaxed), LAST_VH.load(Ordering::Relaxed));
            if s >= 3.0 && GAMEPLAY_READY.load(Ordering::Acquire) && vw > 0 && vh > 0 {
                let gp = st.gameplay_at.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
                let fade_out = ((4.0 - gp) / 1.2).clamp(0.0, 1.0);
                (s, true, (fade_in * fade_out).clamp(0.0, 1.0))
            } else {
                (s, false, fade_in)
            }
        } else { (0.0, false, 0.0) };
        let d = st.dirty || (!st.visible && alpha > 0.0);
        if !st.visible && alpha > 0.0 { st.dirty = false; }
        (st.visible, secs, ready, alpha, combo_name(st.hotkey_mods, st.hotkey_vk), d)
    };
    if !visible && toast_alpha > 0.0 {
        if !dirty { return None; }
        return Some(unsafe { render_toast_rgba(&hk_label, toast_secs, toast_ready, toast_alpha) });
    }
    let (values, hover_btn, hover_close, hover_hk, binding_key, hk_label, status) = {
        let mut st = STATE.lock().unwrap();
        if !st.dirty { return None; }
        st.dirty = false;
        (st.values, st.hover_btn, st.hover_close, st.hover_hk, st.binding_key, combo_name(st.hotkey_mods, st.hotkey_vk), st.status.clone())
    };

    unsafe {
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() { return None; }
        let bmi = BitmapInfo {
            bmiHeader: BitmapInfoHeader {
                biSize: std::mem::size_of::<BitmapInfoHeader>() as u32,
                biWidth: UI_W,
                biHeight: -UI_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(hdc, &bmi, 0, &mut bits, std::ptr::null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(hdc);
            return None;
        }
        let old_bmp = SelectObject(hdc, dib);

        let n = (UI_W * UI_H) as usize;
        let bgra = std::slice::from_raw_parts_mut(bits as *mut u8, n * 4);
        paint_vice_bg(bgra, &values, hover_btn, hover_close, hover_hk, binding_key);

        let face = wide("Segoe UI");
        let f_title = CreateFontW(-26, 0, 0, 0, FW_EXTRABOLD, 1, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_by = CreateFontW(-12, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_sub = CreateFontW(-11, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_label = CreateFontW(-13, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_btn = CreateFontW(-12, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());

        SetBkMode(hdc, TRANSPARENT);
        let old_f = SelectObject(hdc, f_title);

        // ViceWide with subtle cyan/pink drop shadow
        draw_str(hdc, "ViceWide", Rect { l: PAD + 2, t: 18, r: 220, b: 48 }, DT_LEFT | DT_VCENTER, COL_PINK);
        draw_str(hdc, "ViceWide", Rect { l: PAD, t: 16, r: 220, b: 46 }, DT_LEFT | DT_VCENTER, COL_TEXT);

        SelectObject(hdc, f_by);
        draw_str(hdc, "by Huke", Rect { l: PAD + 2, t: 48, r: 160, b: 68 }, DT_LEFT | DT_VCENTER, COL_CYAN);

        SelectObject(hdc, f_sub);
        draw_str(hdc, &hk_label.clone(), Rect { l: UI_W - 140, t: 14, r: UI_W - 42, b: 34 }, DT_CENTER | DT_VCENTER, COL_TEXT);

        SelectObject(hdc, f_label);
        draw_str(hdc, "×", close_rect(), DT_CENTER | DT_VCENTER, if hover_close { COL_TEXT } else { COL_MUTED });

        SelectObject(hdc, f_by);
        for &(idx, title) in &SECTIONS {
            let sy = section_y(idx) + 2;
            draw_str(hdc, title, Rect { l: PAD, t: sy, r: PAD + 120, b: sy + SEC_H - 2 }, DT_LEFT | DT_VCENTER, COL_PINK);
        }

        for (i, d) in SLIDERS.iter().enumerate() {
            let y_lbl = slider_y(i) + 1;
            SelectObject(hdc, f_label);
            draw_str(hdc, d.label, Rect { l: PAD, t: y_lbl, r: 180, b: y_lbl + 20 }, DT_LEFT | DT_VCENTER, COL_TEXT);
            let hint = if d.restart {
                Some("(restart required)")
            } else if i == 5 || i == 6 {
                Some("(reopen HUD/menu)")
            } else {
                None
            };
            if let Some(h) = hint {
                SelectObject(hdc, f_sub);
                draw_str(hdc, h, Rect { l: 146, t: y_lbl, r: 292, b: y_lbl + 20 }, DT_LEFT | DT_VCENTER, COL_CORAL);
            }
            SelectObject(hdc, f_label);
            draw_str(
                hdc,
                &format!("{:.2}", values[i]),
                Rect { l: UI_W - PAD - 48, t: y_lbl, r: UI_W - PAD, b: y_lbl + 20 },
                DT_CENTER | DT_VCENTER,
                COL_CYAN,
            );
        }

        SelectObject(hdc, f_label);
        draw_str(hdc, "Menu Hotkey", Rect { l: PAD, t: HK_Y, r: 180, b: HK_Y + 26 }, DT_LEFT | DT_VCENTER, COL_TEXT);
        let htext = if binding_key { "Press key…" } else { &hk_label };
        draw_str(hdc, htext, hk_rect(), DT_CENTER | DT_VCENTER, if binding_key { COL_PINK } else { COL_CYAN });

        SelectObject(hdc, f_btn);
        for (i, label) in BUTTONS.iter().enumerate() {
            draw_str(hdc, label, btn_rect(i), DT_CENTER | DT_VCENTER, COL_TEXT);
        }

        SelectObject(hdc, f_sub);
        let msg = if status.is_empty() { "Drag header to move  •  Live FOV auto-applies" } else { &status };
        draw_str(hdc, msg, Rect { l: PAD, t: BTN_Y + BTN_H + 10, r: UI_W - PAD, b: UI_H - 18 }, DT_CENTER | DT_VCENTER, COL_MUTED);
        draw_str(hdc, concat!("v", env!("CARGO_PKG_VERSION")), Rect { l: UI_W - PAD - 64, t: UI_H - 20, r: UI_W - PAD, b: UI_H - 4 }, DT_CENTER | DT_VCENTER, 0x00685A78);
        GdiFlush();

        // Convert BGRA DIB -> RGBA8 with frosted alpha (242/255) & rounded corner mask
        let src = std::slice::from_raw_parts(bits as *const u8, n * 4);
        let mut rgba = vec![0u8; n * 4];
        let corner_r = 10.0f32;
        for y in 0..UI_H {
            for x in 0..UI_W {
                let idx = ((y * UI_W + x) as usize) * 4;
                let dx = if x < 10 { 10 - x } else if x >= UI_W - 10 { x - (UI_W - 11) } else { 0 };
                let dy = if y < 10 { 10 - y } else if y >= UI_H - 10 { y - (UI_H - 11) } else { 0 };
                let dist = ((dx * dx + dy * dy) as f32).sqrt();
                let a = if dist > corner_r + 0.5 { 0u8 } else if dist > corner_r - 0.5 { 130u8 } else { 242u8 };
                rgba[idx] = src[idx + 2];
                rgba[idx + 1] = src[idx + 1];
                rgba[idx + 2] = src[idx];
                rgba[idx + 3] = a;
            }
        }

        SelectObject(hdc, old_f);
        DeleteObject(f_title);
        DeleteObject(f_by);
        DeleteObject(f_sub);
        DeleteObject(f_label);
        DeleteObject(f_btn);
        SelectObject(hdc, old_bmp);
        DeleteObject(dib);
        DeleteDC(hdc);
        Some(rgba)
    }
}

fn aspect_label(w: i32, h: i32) -> &'static str {
    let r = w as f32 / h.max(1) as f32;
    if (r - 32.0 / 9.0).abs() < 0.2 { "32:9" }
    else if (r - 21.0 / 9.0).abs() < 0.2 { "21:9" }
    else if (r - 16.0 / 9.0).abs() < 0.12 { "16:9" }
    else if (r - 16.0 / 10.0).abs() < 0.1 { "16:10" }
    else { "custom" }
}

unsafe fn render_toast_rgba(hk_label: &str, secs: f32, ready: bool, alpha_mul: f32) -> Vec<u8> {
    const TW: i32 = 336;
    const TH: i32 = 102;
    let n = (UI_W * UI_H) as usize;
    let mut out = vec![0u8; n * 4];
    unsafe {
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        let bi = BitmapInfo {
            bmiHeader: BitmapInfoHeader {
                biSize: std::mem::size_of::<BitmapInfoHeader>() as u32,
                biWidth: UI_W,
                biHeight: -UI_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: (n * 4) as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(hdc, &bi, 0, &mut bits, std::ptr::null_mut(), 0);
        if hbm.is_null() || bits.is_null() {
            if !hbm.is_null() { DeleteObject(hbm); }
            DeleteDC(hdc);
            return out;
        }
        let old_bm = SelectObject(hdc, hbm);
        let bgra = std::slice::from_raw_parts_mut(bits as *mut u8, n * 4);
        let card = Rect { l: 0, t: 0, r: TW, b: TH };
        fill_round_rect(bgra, card, 10.0, (20.0, 11.0, 34.0), 1.0);
        // Subtle sunset header wash matching main menu
        for y in 0..48 {
            let t = y as f32 / 48.0;
            let r = 46.0 * (1.0 - t) + 20.0 * t;
            let g = 14.0 * (1.0 - t) + 11.0 * t;
            let b = 62.0 * (1.0 - t) + 34.0 * t;
            for x in 4..(TW - 2) { blend_px(bgra, x, y, r, g, b, 0.72); }
        }
        // Left neon cyan -> hot pink accent bar
        for y in 6..(TH - 6) {
            let t = (y - 6) as f32 / (TH - 12).max(1) as f32;
            let r = 54.0 + (255.0 - 54.0) * t;
            let g = 249.0 + (77.0 - 249.0) * t;
            let b = 246.0 + (158.0 - 246.0) * t;
            for x in 0..4 { blend_px(bgra, x, y, r, g, b, 1.0); }
        }
        // Cyan -> hot pink divider hairline below header
        for x in 14..(TW - 14) {
            let t = (x - 14) as f32 / (TW - 28).max(1) as f32;
            let r = 54.0 + (255.0 - 54.0) * t;
            let g = 249.0 + (77.0 - 249.0) * t;
            let b = 246.0 + (158.0 - 246.0) * t;
            blend_px(bgra, x, 50, r, g, b, 0.55);
        }
        stroke_round_rect(bgra, card, 10.0, (255.0, 77.0, 158.0), 0.45);

        let face = wide("Segoe UI");
        let f_title = CreateFontW(-20, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_by = CreateFontW(-12, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_status = CreateFontW(-13, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_sub = CreateFontW(-11, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        SetBkMode(hdc, TRANSPARENT);
        let old_f = SelectObject(hdc, f_title);

        // ViceWide with subtle pink drop shadow (matching main menu)
        draw_str(hdc, "ViceWide", Rect { l: 16, t: 8, r: 220, b: 34 }, DT_LEFT | DT_VCENTER, COL_PINK);
        draw_str(hdc, "ViceWide", Rect { l: 14, t: 6, r: 220, b: 32 }, DT_LEFT | DT_VCENTER, COL_TEXT);

        SelectObject(hdc, f_by);
        draw_str(hdc, "by Huke", Rect { l: 16, t: 29, r: 160, b: 47 }, DT_LEFT | DT_VCENTER, COL_CYAN);

        SelectObject(hdc, f_sub);
        draw_str(hdc, concat!("v", env!("CARGO_PKG_VERSION")), Rect { l: TW - 70, t: 10, r: TW - 14, b: 28 }, DT_CENTER | DT_VCENTER, 0x008A7A9C);

        SelectObject(hdc, f_status);
        let (vw, vh) = (LAST_VW.load(Ordering::Relaxed), LAST_VH.load(Ordering::Relaxed));
        let (status_line, status_col) = if !ready || vw <= 0 || vh <= 0 {
            let dots = match ((secs * 2.5) as usize) % 4 {
                0 => "",
                1 => ".",
                2 => "..",
                _ => "...",
            };
            (format!("Detecting monitor size{dots}"), COL_CORAL)
        } else {
            (format!("{vw} x {vh}  ({})", aspect_label(vw, vh)), COL_CYAN)
        };
        draw_str(hdc, &status_line, Rect { l: 14, t: 56, r: TW - 14, b: 76 }, DT_LEFT | DT_VCENTER, status_col);

        SelectObject(hdc, f_sub);
        draw_str(hdc, &format!("Press {hk_label} to open menu"), Rect { l: 14, t: 76, r: TW - 14, b: 94 }, DT_LEFT | DT_VCENTER, COL_MUTED);
        GdiFlush();

        let src = std::slice::from_raw_parts(bits as *const u8, n * 4);
        for y in 0..TH {
            for x in 0..TW {
                let i = (y * UI_W + x) as usize * 4;
                let a = (242.0 * alpha_mul).round().clamp(0.0, 255.0) as u8;
                out[i]     = src[i + 2];
                out[i + 1] = src[i + 1];
                out[i + 2] = src[i];
                out[i + 3] = a;
            }
        }
        SelectObject(hdc, old_f);
        DeleteObject(f_title);
        DeleteObject(f_by);
        DeleteObject(f_status);
        DeleteObject(f_sub);
        SelectObject(hdc, old_bm);
        DeleteObject(hbm);
        DeleteDC(hdc);
    }
    out
}
