//! Pure offscreen UI state and RGBA renderer for the in-game D3D12 overlay.
//! Renders the 360x440 frosted dark panel into a BGRA/RGBA byte buffer using a GDI
//! DIBSection only when dirty (0% CPU while idle).
#![allow(unsafe_code, non_snake_case)]

use std::ffi::c_void;
use std::sync::Mutex;

use crate::live;
use crate::log;
use crate::options;
use crate::sys::{wide, Rect};

pub const UI_W: i32 = 360;
pub const UI_H: i32 = 440;
const HEADER_H: i32 = 56;
const PAD: i32 = 16;
const SLIDER_H: i32 = 42;
const SLIDER_Y0: i32 = HEADER_H + 10;
const BTN_Y: i32 = SLIDER_Y0 + 6 * SLIDER_H + 14;
const BTN_H: i32 = 30;
const BTN_GAP: i32 = 8;

const TRANSPARENT: i32 = 1;
const DT_LEFT: u32 = 0x0000;
const DT_CENTER: u32 = 0x0001;
const DT_RIGHT: u32 = 0x0002;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;

const FW_NORMAL: i32 = 400;
const FW_SEMIBOLD: i32 = 600;
const FW_BOLD: i32 = 700;
const CLEARTYPE_QUALITY: u32 = 5;
const DEFAULT_CHARSET: u32 = 1;
const BI_RGB: u32 = 0;

// GDI COLORREF is 0x00BBGGRR
const COL_BG: u32 = 0x0022_1C1A;
const COL_HEADER: u32 = 0x002B_2320;
const COL_BORDER: u32 = 0x0046_3B36;
const COL_TRACK: u32 = 0x003B_322E;
const COL_ACCENT: u32 = 0x00F2_A65A;
const COL_ACCENT_HOV: u32 = 0x00FF_BA75;
const COL_BTN: u32 = 0x0035_2D29;
const COL_BTN_HOV: u32 = 0x0048_3D37;
const COL_TEXT: u32 = 0x00F5_F2EE;
const COL_MUTED: u32 = 0x00A6_9E96;
const COL_TAG: u32 = 0x0078_B4F5;

#[repr(C)]
struct BitmapInfoHeader {
    biSize: u32,
    biWidth: i32,
    biHeight: i32,
    biPlanes: u16,
    biBitCount: u16,
    biCompression: u32,
    biSizeImage: u32,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: u32,
    biClrImportant: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmiHeader: BitmapInfoHeader,
    bmiColors: [u32; 1],
}

#[cfg_attr(windows, link(name = "user32"))]
unsafe extern "system" {
    fn DrawTextW(hdc: *mut c_void, s: *const u16, n: i32, r: *mut Rect, fmt: u32) -> i32;
    fn FillRect(hdc: *mut c_void, r: *const Rect, br: *mut c_void) -> i32;
}

#[cfg_attr(windows, link(name = "gdi32"))]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn CreateDIBSection(
        hdc: *mut c_void,
        bmi: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        sec: *mut c_void,
        off: u32,
    ) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn DeleteObject(obj: *mut c_void) -> i32;
    fn SelectObject(hdc: *mut c_void, obj: *mut c_void) -> *mut c_void;
    fn CreateSolidBrush(col: u32) -> *mut c_void;
    fn CreatePen(style: i32, width: i32, col: u32) -> *mut c_void;
    fn RoundRect(hdc: *mut c_void, l: i32, t: i32, r: i32, b: i32, rw: i32, rh: i32) -> i32;
    fn Ellipse(hdc: *mut c_void, l: i32, t: i32, r: i32, b: i32) -> i32;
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

const SLIDERS: [SliderDef; 6] = [
    SliderDef { label: "Third-Person FOV", min: 0.50, max: 2.00, default: 1.00, restart: false },
    SliderDef { label: "First-Person FOV", min: 0.50, max: 2.00, default: 1.00, restart: false },
    SliderDef { label: "Cutscene FOV",     min: 0.50, max: 2.00, default: 1.00, restart: false },
    SliderDef { label: "Safe Zone Min X",  min: 0.10, max: 0.93, default: 0.93, restart: true },
    SliderDef { label: "Safe Zone Min Y",  min: 0.10, max: 0.93, default: 0.93, restart: true },
    SliderDef { label: "HUD Scale",        min: 0.80, max: 2.00, default: 1.00, restart: true },
];

const BUTTONS: [&str; 3] = ["Reload", "Save", "Reset"];

struct UiState {
    values: [f32; 6],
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
    status: String,
}

static STATE: Mutex<UiState> = Mutex::new(UiState {
    values: [1.0, 1.0, 1.0, 0.93, 0.93, 1.0],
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
    status: String::new(),
});

fn load_from_ini(st: &mut UiState) {
    if let Some(o) = options::read_current() {
        st.values[0] = o.tp_fov.unwrap_or(1.0) as f32;
        st.values[1] = o.fp_fov.unwrap_or(1.0) as f32;
        st.values[2] = o.fov.unwrap_or(1.0) as f32;
        st.values[3] = o.safezone_min_x.unwrap_or(0.93) as f32;
        st.values[4] = o.safezone_min_y.unwrap_or(0.93) as f32;
        st.values[5] = o.hud_scale.unwrap_or(1.0) as f32;
    }
    if let Some(x) = options::read_key_i32("menu_x") { st.pos_x = x; }
    if let Some(y) = options::read_key_i32("menu_y") { st.pos_y = y; }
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
        ("cutscene_fov_scale", format!("{:.2}", st.values[2])),
        ("safezone_min_x", format!("{:.2}", st.values[3])),
        ("safezone_min_y", format!("{:.2}", st.values[4])),
        ("hud_scale", format!("{:.2}", st.values[5])),
        ("menu_x", st.pos_x.to_string()),
        ("menu_y", st.pos_y.to_string()),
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
        2 => { let _ = live::set_cutscene_fov(v); }
        _ => {}
    }
}

fn slider_track_rect(i: usize) -> Rect {
    let y = SLIDER_Y0 + (i as i32) * SLIDER_H + 24;
    Rect { l: PAD, t: y, r: UI_W - PAD, b: y + 6 }
}

fn btn_rect(i: usize) -> Rect {
    let total_w = UI_W - 2 * PAD;
    let bw = (total_w - 2 * BTN_GAP) / 3;
    let l = PAD + (i as i32) * (bw + BTN_GAP);
    Rect { l, t: BTN_Y, r: l + bw, b: BTN_Y + BTN_H }
}

fn close_rect() -> Rect {
    Rect { l: UI_W - 36, t: 14, r: UI_W - 10, b: 40 }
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
        st.status = if d.restart { "Restart required for this setting".to_string() } else { String::new() };
        st.dirty = true;
    }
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

pub fn hide() -> bool {
    let mut st = STATE.lock().unwrap();
    if st.visible {
        st.visible = false;
        st.dragging_panel = false;
        st.dragging_slider = None;
        true
    } else {
        false
    }
}

pub fn panel_pos(vw: i32, vh: i32) -> (i32, i32) {
    let mut st = STATE.lock().unwrap();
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
        st.dragging_slider = None;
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
    for i in 0..BUTTONS.len() {
        if in_rect(lx, ly, btn_rect(i)) {
            match i {
                0 => {
                    load_from_ini(&mut st);
                    for j in 0..3 { apply_slider_value(j, st.values[j]); }
                    log::info("overlay: reloaded settings");
                    st.status = "Reloaded".to_string();
                }
                1 => save_all(&mut st),
                2 => {
                    for (j, d) in SLIDERS.iter().enumerate() {
                        st.values[j] = d.default;
                        apply_slider_value(j, d.default);
                    }
                    log::info("overlay: reset settings to defaults");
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
        let hb = (0..BUTTONS.len()).find(|&i| in_rect(lx, ly, btn_rect(i)));
        if hc != st.hover_close || hb != st.hover_btn {
            st.hover_close = hc;
            st.hover_btn = hb;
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

unsafe fn draw_str(hdc: *mut c_void, text: &str, mut r: Rect, fmt: u32, color: u32) {
    let w = wide(text);
    unsafe {
        SetTextColor(hdc, color);
        DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut r, fmt | DT_SINGLELINE);
    }
}

/// Returns fresh RGBA8 pixels (UI_W * UI_H * 4) whenever the UI needs re-uploading.
pub fn take_dirty_rgba() -> Option<Vec<u8>> {
    let (values, hover_btn, hover_close, status) = {
        let mut st = STATE.lock().unwrap();
        if !st.dirty { return None; }
        st.dirty = false;
        (st.values, st.hover_btn, st.hover_close, st.status.clone())
    };

    unsafe {
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() { return None; }
        let bmi = BitmapInfo {
            bmiHeader: BitmapInfoHeader {
                biSize: std::mem::size_of::<BitmapInfoHeader>() as u32,
                biWidth: UI_W,
                biHeight: -UI_H, // top-down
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

        let br_bg = CreateSolidBrush(COL_BG);
        let br_hdr = CreateSolidBrush(COL_HEADER);
        let br_track = CreateSolidBrush(COL_TRACK);
        let br_acc = CreateSolidBrush(COL_ACCENT);
        let br_btn = CreateSolidBrush(COL_BTN);
        let br_btn_hov = CreateSolidBrush(COL_BTN_HOV);
        let br_border = CreateSolidBrush(COL_BORDER);
        let pen_none = CreatePen(5, 0, 0);
        let pen_border = CreatePen(0, 1, COL_BORDER);

        let face = wide("Segoe UI");
        let f_title = CreateFontW(-19, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_sub = CreateFontW(-12, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_label = CreateFontW(-13, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());
        let f_btn = CreateFontW(-12, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr());

        SetBkMode(hdc, TRANSPARENT);
        FillRect(hdc, &Rect { l: 0, t: 0, r: UI_W, b: UI_H }, br_bg);
        FillRect(hdc, &Rect { l: 0, t: 0, r: UI_W, b: HEADER_H }, br_hdr);
        FillRect(hdc, &Rect { l: 0, t: HEADER_H, r: UI_W, b: HEADER_H + 1 }, br_border);
        // Subtle 1px outer frame
        FillRect(hdc, &Rect { l: 0, t: 0, r: UI_W, b: 1 }, br_border);
        FillRect(hdc, &Rect { l: 0, t: UI_H - 1, r: UI_W, b: UI_H }, br_border);
        FillRect(hdc, &Rect { l: 0, t: 0, r: 1, b: UI_H }, br_border);
        FillRect(hdc, &Rect { l: UI_W - 1, t: 0, r: UI_W, b: UI_H }, br_border);

        let old_f = SelectObject(hdc, f_title);
        draw_str(hdc, "ViceWide", Rect { l: PAD, t: 7, r: 200, b: 31 }, DT_LEFT | DT_VCENTER, COL_TEXT);
        SelectObject(hdc, f_sub);
        draw_str(hdc, "by Huke", Rect { l: PAD, t: 30, r: 160, b: 48 }, DT_LEFT | DT_VCENTER, COL_MUTED);
        draw_str(hdc, "F10 / Esc", Rect { l: UI_W - 108, t: 12, r: UI_W - 42, b: 38 }, DT_RIGHT | DT_VCENTER, COL_MUTED);

        let cr = close_rect();
        if hover_close {
            SelectObject(hdc, br_btn_hov);
            SelectObject(hdc, pen_none);
            RoundRect(hdc, cr.l, cr.t, cr.r, cr.b, 6, 6);
        }
        SelectObject(hdc, f_label);
        draw_str(hdc, "×", cr, DT_CENTER | DT_VCENTER, if hover_close { COL_TEXT } else { COL_MUTED });

        for (i, d) in SLIDERS.iter().enumerate() {
            let y_lbl = SLIDER_Y0 + (i as i32) * SLIDER_H + 2;
            SelectObject(hdc, f_label);
            draw_str(hdc, d.label, Rect { l: PAD, t: y_lbl, r: 170, b: y_lbl + 20 }, DT_LEFT | DT_VCENTER, COL_TEXT);
            if d.restart {
                SelectObject(hdc, f_sub);
                draw_str(hdc, "(restart)", Rect { l: 148, t: y_lbl, r: 240, b: y_lbl + 20 }, DT_LEFT | DT_VCENTER, COL_TAG);
            }
            SelectObject(hdc, f_label);
            draw_str(hdc, &format!("{:.2}", values[i]), Rect { l: UI_W - 80, t: y_lbl, r: UI_W - PAD, b: y_lbl + 20 }, DT_RIGHT | DT_VCENTER, COL_ACCENT_HOV);

            let tr = slider_track_rect(i);
            SelectObject(hdc, pen_none);
            SelectObject(hdc, br_track);
            RoundRect(hdc, tr.l, tr.t, tr.r, tr.b, 6, 6);
            let frac = ((values[i] - d.min) / (d.max - d.min)).clamp(0.0, 1.0);
            let kx = tr.l + (frac * (tr.r - tr.l) as f32).round() as i32;
            if kx > tr.l + 2 {
                SelectObject(hdc, br_acc);
                RoundRect(hdc, tr.l, tr.t, kx, tr.b, 6, 6);
            }
            SelectObject(hdc, br_acc);
            let cy = (tr.t + tr.b) / 2;
            Ellipse(hdc, kx - 7, cy - 7, kx + 7, cy + 7);
        }

        SelectObject(hdc, f_btn);
        for (i, label) in BUTTONS.iter().enumerate() {
            let r = btn_rect(i);
            SelectObject(hdc, if hover_btn == Some(i) { br_btn_hov } else { br_btn });
            SelectObject(hdc, pen_border);
            RoundRect(hdc, r.l, r.t, r.r, r.b, 8, 8);
            draw_str(hdc, label, r, DT_CENTER | DT_VCENTER, COL_TEXT);
        }

        SelectObject(hdc, f_sub);
        let msg = if status.is_empty() { "Drag header to move  •  Live FOV auto-applies" } else { &status };
        draw_str(hdc, msg, Rect { l: PAD, t: BTN_Y + BTN_H + 14, r: UI_W - PAD, b: UI_H - 10 }, DT_CENTER | DT_VCENTER, COL_MUTED);
        GdiFlush();

        // Convert BGRA DIB -> RGBA8 with frosted alpha (238/255) and rounded corner mask (r=10)
        let n = (UI_W * UI_H) as usize;
        let src = std::slice::from_raw_parts(bits as *const u8, n * 4);
        let mut rgba = vec![0u8; n * 4];
        let corner_r = 10.0f32;
        for y in 0..UI_H {
            for x in 0..UI_W {
                let idx = ((y * UI_W + x) as usize) * 4;
                let b = src[idx];
                let g = src[idx + 1];
                let r = src[idx + 2];
                // Rounded corner distance check
                let dx = if x < 10 { 10 - x } else if x >= UI_W - 10 { x - (UI_W - 11) } else { 0 };
                let dy = if y < 10 { 10 - y } else if y >= UI_H - 10 { y - (UI_H - 11) } else { 0 };
                let dist = ((dx * dx + dy * dy) as f32).sqrt();
                let a = if dist > corner_r + 0.5 { 0u8 } else if dist > corner_r - 0.5 { 120u8 } else { 238u8 };
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = a;
            }
        }

        SelectObject(hdc, old_f);
        DeleteObject(f_title);
        DeleteObject(f_sub);
        DeleteObject(f_label);
        DeleteObject(f_btn);
        DeleteObject(br_bg);
        DeleteObject(br_hdr);
        DeleteObject(br_track);
        DeleteObject(br_acc);
        DeleteObject(br_btn);
        DeleteObject(br_btn_hov);
        DeleteObject(br_border);
        DeleteObject(pen_none);
        DeleteObject(pen_border);
        SelectObject(hdc, old_bmp);
        DeleteObject(dib);
        DeleteDC(hdc);
        Some(rgba)
    }
}