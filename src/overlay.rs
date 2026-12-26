//! Floating dark frosted-glass Win32 overlay for ViceWide (Phase 2 / v0.2.0).
//! Uses a topmost layered WS_POPUP window so it never conflicts with LMB's D3D12
//! swapchain, ReShade, or XeSS 2x FG.
#![allow(unsafe_code, non_snake_case)]

use std::ffi::c_void;
use std::sync::Mutex;
use std::time::Duration;

use crate::live;
use crate::log;
use crate::options;
use crate::sys::{wide, Hwnd, Msg, MonitorInfo, Rect};

const W: i32 = 360;
const H: i32 = 432;
const HEADER_H: i32 = 48;
const PAD: i32 = 16;
const SLIDER_H: i32 = 42;
const SLIDER_Y0: i32 = HEADER_H + 10;
const BTN_Y: i32 = SLIDER_Y0 + 6 * SLIDER_H + 14;
const BTN_H: i32 = 30;
const BTN_GAP: i32 = 8;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const LWA_ALPHA: u32 = 0x02;

const SW_HIDE: i32 = 0;
const SW_SHOWNA: i32 = 8;
const HWND_TOPMOST: isize = -1;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const PM_REMOVE: u32 = 1;

const WM_DESTROY: u32 = 0x0002;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_CAPTURECHANGED: u32 = 0x0215;

const VK_F10: i32 = 0x79;
const VK_ESCAPE: i32 = 0x1B;
const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 0x0002;

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_ROUND: u32 = 2;
const DWMWA_BORDER_COLOR: u32 = 34;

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
const SRCCOPY: u32 = 0x00CC_0020;
const IDC_ARROW: usize = 32512;

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

const COL_BG: u32 = 0x0022_1C1A;          // Deep slate #1A1C22
const COL_HEADER: u32 = 0x002B_2320;      // Elevated header #20232B
const COL_BORDER: u32 = 0x0046_3B36;      // Subtle hairline #363B46
const COL_TRACK: u32 = 0x003B_322E;       // Slider track #2E323B
const COL_ACCENT: u32 = 0x00F2_A65A;      // Vice amber-cyan accent #5AA6F2 (warm blue)
const COL_ACCENT_HOV: u32 = 0x00FF_BA75;
const COL_BTN: u32 = 0x0035_2D29;         // Button fill #292D35
const COL_BTN_HOV: u32 = 0x0048_3D37;
const COL_TEXT: u32 = 0x00F5_F2EE;        // Crisp off-white
const COL_MUTED: u32 = 0x00A6_9E96;       // Secondary label
const COL_TAG: u32 = 0x0078_B4F5;         // Restart tag tint

#[repr(C)]
struct WndClassExW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: *mut c_void,
    hIcon: *mut c_void,
    hCursor: *mut c_void,
    hbrBackground: *mut c_void,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: *mut c_void,
}

#[repr(C)]
struct PaintStruct {
    hdc: *mut c_void,
    fErase: i32,
    rcPaint: Rect,
    fRestore: i32,
    fIncUpdate: i32,
    rgbReserved: [u8; 32],
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[cfg_attr(windows, link(name = "user32"))]
unsafe extern "system" {
    fn RegisterClassExW(wc: *const WndClassExW) -> u16;
    fn DefWindowProcW(h: Hwnd, msg: u32, wp: usize, lp: isize) -> isize;
    fn BeginPaint(h: Hwnd, ps: *mut PaintStruct) -> *mut c_void;
    fn EndPaint(h: Hwnd, ps: *const PaintStruct) -> i32;
    fn InvalidateRect(h: Hwnd, r: *const Rect, erase: i32) -> i32;
    fn SetLayeredWindowAttributes(h: Hwnd, key: u32, alpha: u8, flags: u32) -> i32;
    fn SetCapture(h: Hwnd) -> Hwnd;
    fn ReleaseCapture() -> i32;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn GetCursorPos(pt: *mut Point) -> i32;
    fn LoadCursorW(inst: *mut c_void, name: usize) -> *mut c_void;
    fn DrawTextW(hdc: *mut c_void, s: *const u16, n: i32, r: *mut Rect, fmt: u32) -> i32;
    fn FillRect(hdc: *mut c_void, r: *const Rect, br: *mut c_void) -> i32;
    fn OpenClipboard(owner: Hwnd) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(fmt: u32, mem: *mut c_void) -> *mut c_void;
}

#[cfg_attr(windows, link(name = "gdi32"))]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn CreateCompatibleBitmap(hdc: *mut c_void, w: i32, h: i32) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn DeleteObject(obj: *mut c_void) -> i32;
    fn SelectObject(hdc: *mut c_void, obj: *mut c_void) -> *mut c_void;
    fn BitBlt(dst: *mut c_void, x: i32, y: i32, w: i32, h: i32, src: *mut c_void, sx: i32, sy: i32, rop: u32) -> i32;
    fn CreateSolidBrush(col: u32) -> *mut c_void;
    fn CreatePen(style: i32, width: i32, col: u32) -> *mut c_void;
    fn RoundRect(hdc: *mut c_void, l: i32, t: i32, r: i32, b: i32, rw: i32, rh: i32) -> i32;
    fn Ellipse(hdc: *mut c_void, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, col: u32) -> u32;
    fn CreateFontW(
        h: i32, w: i32, esc: i32, ori: i32, weight: i32, italic: u32, ul: u32, strike: u32,
        charset: u32, out_prec: u32, clip_prec: u32, qual: u32, pitch: u32, face: *const u16,
    ) -> *mut c_void;
}

#[cfg_attr(windows, link(name = "kernel32"))]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    fn GlobalLock(mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(mem: *mut c_void) -> i32;
}

#[cfg_attr(windows, link(name = "dwmapi"))]
unsafe extern "system" {
    fn DwmSetWindowAttribute(h: Hwnd, attr: u32, val: *const c_void, size: u32) -> i32;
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

const BUTTONS: [&str; 4] = ["Reload INI", "Save to INI", "Reset", "Copy Diag"];

struct UiState {
    values: [f32; 6],
    visible: bool,
    dragging_window: bool,
    drag_off_x: i32,
    drag_off_y: i32,
    dragging_slider: Option<usize>,
    hover_btn: Option<usize>,
    hover_close: bool,
    status: String,
    win_x: i32,
    win_y: i32,
}

static STATE: Mutex<UiState> = Mutex::new(UiState {
    values: [1.0, 1.0, 1.0, 0.93, 0.93, 1.0],
    visible: false,
    dragging_window: false,
    drag_off_x: 0,
    drag_off_y: 0,
    dragging_slider: None,
    hover_btn: None,
    hover_close: false,
    status: String::new(),
    win_x: 48,
    win_y: 48,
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
    if let Some(x) = options::read_key_i32("menu_x") {
        st.win_x = x;
    }
    if let Some(y) = options::read_key_i32("menu_y") {
        st.win_y = y;
    }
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
        ("menu_x", st.win_x.to_string()),
        ("menu_y", st.win_y.to_string()),
    ];
    match options::save_keys(&pairs) {
        Ok(()) => st.status = "Saved to vicewide.ini".to_string(),
        Err(e) => st.status = format!("Save failed: {e}"),
    }
}

fn copy_to_clipboard(text: &str) -> bool {
    let utf16 = wide(text);
    let bytes = utf16.len() * 2;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if mem.is_null() {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(mem) as *mut u16;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
            GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, mem);
        }
        CloseClipboard();
    }
    true
}

fn slider_track_rect(i: usize) -> Rect {
    let y = SLIDER_Y0 + (i as i32) * SLIDER_H + 24;
    Rect { l: PAD, t: y, r: W - PAD, b: y + 6 }
}

fn btn_rect(i: usize) -> Rect {
    let total_w = W - 2 * PAD;
    let bw = (total_w - 3 * BTN_GAP) / 4;
    let l = PAD + (i as i32) * (bw + BTN_GAP);
    Rect { l, t: BTN_Y, r: l + bw, b: BTN_Y + BTN_H }
}

fn close_rect() -> Rect {
    Rect { l: W - 36, t: 10, r: W - 10, b: 36 }
}

fn in_rect(x: i32, y: i32, r: Rect) -> bool {
    x >= r.l && x <= r.r && y >= r.t && y <= r.b
}

fn clamp_pos(hwnd: Hwnd, x: i32, y: i32) -> (i32, i32) {
    let mut mi = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, monitor: Rect::default(), work: Rect::default(), flags: 0 };
    let ok = unsafe {
        let mon = crate::sys::MonitorFromWindow(hwnd, 2); // MONITOR_DEFAULTTONEAREST
        !mon.is_null() && crate::sys::GetMonitorInfoW(mon, &mut mi) != 0
    };
    if ok {
        let cx = x.clamp(mi.work.l, (mi.work.r - W).max(mi.work.l));
        let cy = y.clamp(mi.work.t, (mi.work.b - H).max(mi.work.t));
        (cx, cy)
    } else {
        (x.max(0), y.max(0))
    }
}

fn apply_slider_value(i: usize, v: f32) {
    match i {
        0 => { let _ = live::set_tp_fov(v); }
        1 => { let _ = live::set_fp_fov(v); }
        2 => { let _ = live::set_cutscene_fov(v); }
        _ => {}
    }
}

fn update_slider_from_x(st: &mut UiState, i: usize, mx: i32) {
    let r = slider_track_rect(i);
    let t = ((mx - r.l) as f32 / (r.r - r.l) as f32).clamp(0.0, 1.0);
    let d = SLIDERS[i];
    let v = d.min + t * (d.max - d.min);
    let rounded = (v * 100.0).round() / 100.0;
    st.values[i] = rounded;
    apply_slider_value(i, rounded);
    st.status = if d.restart {
        "Restart required for this setting".to_string()
    } else {
        String::new()
    };
}

unsafe fn draw_str(hdc: *mut c_void, text: &str, mut r: Rect, fmt: u32, color: u32) {
    let w = wide(text);
    unsafe {
        SetTextColor(hdc, color);
        DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut r, fmt | DT_SINGLELINE);
    }
}

unsafe fn paint(hwnd: Hwnd) {
    let mut ps = unsafe { std::mem::zeroed::<PaintStruct>() };
    let hdc_win = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc_win.is_null() {
        return;
    }
    let hdc = unsafe { CreateCompatibleDC(hdc_win) };
    let bmp = unsafe { CreateCompatibleBitmap(hdc_win, W, H) };
    let old_bmp = unsafe { SelectObject(hdc, bmp) };

    let (values, hover_btn, hover_close, status) = {
        let st = STATE.lock().unwrap();
        (st.values, st.hover_btn, st.hover_close, st.status.clone())
    };

    let br_bg = unsafe { CreateSolidBrush(COL_BG) };
    let br_hdr = unsafe { CreateSolidBrush(COL_HEADER) };
    let br_track = unsafe { CreateSolidBrush(COL_TRACK) };
    let br_acc = unsafe { CreateSolidBrush(COL_ACCENT) };
    let br_btn = unsafe { CreateSolidBrush(COL_BTN) };
    let br_btn_hov = unsafe { CreateSolidBrush(COL_BTN_HOV) };
    let br_border = unsafe { CreateSolidBrush(COL_BORDER) };
    let pen_none = unsafe { CreatePen(5, 0, 0) }; // PS_NULL = 5
    let pen_border = unsafe { CreatePen(0, 1, COL_BORDER) };

    let face = wide("Segoe UI");
    let f_title = unsafe { CreateFontW(-19, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr()) };
    let f_sub = unsafe { CreateFontW(-12, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr()) };
    let f_label = unsafe { CreateFontW(-13, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr()) };
    let f_btn = unsafe { CreateFontW(-12, 0, 0, 0, FW_SEMIBOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face.as_ptr()) };

    unsafe {
        SetBkMode(hdc, TRANSPARENT);
        FillRect(hdc, &Rect { l: 0, t: 0, r: W, b: H }, br_bg);
        FillRect(hdc, &Rect { l: 0, t: 0, r: W, b: HEADER_H }, br_hdr);
        FillRect(hdc, &Rect { l: 0, t: HEADER_H, r: W, b: HEADER_H + 1 }, br_border);

        // Title + subtitle
        let old_f = SelectObject(hdc, f_title);
        draw_str(hdc, "ViceWide", Rect { l: PAD, t: 8, r: 160, b: 34 }, DT_LEFT | DT_VCENTER, COL_TEXT);
        SelectObject(hdc, f_sub);
        draw_str(hdc, "by Huke  •  F10 / Esc", Rect { l: 108, t: 11, r: W - 44, b: 34 }, DT_LEFT | DT_VCENTER, COL_MUTED);

        // Close button
        let cr = close_rect();
        if hover_close {
            SelectObject(hdc, br_btn_hov);
            SelectObject(hdc, pen_none);
            RoundRect(hdc, cr.l, cr.t, cr.r, cr.b, 6, 6);
        }
        SelectObject(hdc, f_label);
        draw_str(hdc, "×", cr, DT_CENTER | DT_VCENTER, if hover_close { COL_TEXT } else { COL_MUTED });

        // Sliders
        for (i, d) in SLIDERS.iter().enumerate() {
            let y_lbl = SLIDER_Y0 + (i as i32) * SLIDER_H + 2;
            SelectObject(hdc, f_label);
            draw_str(hdc, d.label, Rect { l: PAD, t: y_lbl, r: 170, b: y_lbl + 20 }, DT_LEFT | DT_VCENTER, COL_TEXT);
            if d.restart {
                SelectObject(hdc, f_sub);
                draw_str(hdc, "(restart)", Rect { l: 148, t: y_lbl, r: 240, b: y_lbl + 20 }, DT_LEFT | DT_VCENTER, COL_TAG);
            }
            SelectObject(hdc, f_label);
            draw_str(
                hdc,
                &format!("{:.2}", values[i]),
                Rect { l: W - 80, t: y_lbl, r: W - PAD, b: y_lbl + 20 },
                DT_RIGHT | DT_VCENTER,
                COL_ACCENT_HOV,
            );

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
            // Knob
            SelectObject(hdc, br_acc);
            let cy = (tr.t + tr.b) / 2;
            Ellipse(hdc, kx - 7, cy - 7, kx + 7, cy + 7);
        }

        // Buttons
        SelectObject(hdc, f_btn);
        for (i, label) in BUTTONS.iter().enumerate() {
            let r = btn_rect(i);
            let hov = hover_btn == Some(i);
            SelectObject(hdc, if hov { br_btn_hov } else { br_btn });
            SelectObject(hdc, pen_border);
            RoundRect(hdc, r.l, r.t, r.r, r.b, 8, 8);
            draw_str(hdc, label, r, DT_CENTER | DT_VCENTER, COL_TEXT);
        }

        // Status line
        SelectObject(hdc, f_sub);
        let msg = if status.is_empty() {
            "Drag header to move  •  Live FOV auto-applies"
        } else {
            &status
        };
        draw_str(hdc, msg, Rect { l: PAD, t: BTN_Y + BTN_H + 14, r: W - PAD, b: H - 10 }, DT_CENTER | DT_VCENTER, COL_MUTED);

        BitBlt(hdc_win, 0, 0, W, H, hdc, 0, 0, SRCCOPY);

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
        DeleteObject(bmp);
        DeleteDC(hdc);
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wp: usize, lp: isize) -> isize {
    let mx = (lp & 0xFFFF) as i16 as i32;
    let my = ((lp >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            unsafe { paint(hwnd) };
            0
        }
        WM_LBUTTONDOWN => {
            let mut handled = false;
            let mut save_clicked = false;
            {
                let mut st = STATE.lock().unwrap();
                if in_rect(mx, my, close_rect()) {
                    st.visible = false;
                    unsafe { crate::sys::ShowWindow(hwnd, SW_HIDE) };
                    return 0;
                }
                for i in 0..SLIDERS.len() {
                    let r = slider_track_rect(i);
                    if mx >= r.l - 8 && mx <= r.r + 8 && my >= r.t - 10 && my <= r.b + 10 {
                        st.dragging_slider = Some(i);
                        update_slider_from_x(&mut st, i, mx);
                        unsafe { SetCapture(hwnd) };
                        handled = true;
                        break;
                    }
                }
                if !handled {
                    for i in 0..BUTTONS.len() {
                        if in_rect(mx, my, btn_rect(i)) {
                            match i {
                                0 => {
                                    load_from_ini(&mut st);
                                    for j in 0..3 { apply_slider_value(j, st.values[j]); }
                                    st.status = "Reloaded vicewide.ini".to_string();
                                }
                                1 => save_clicked = true,
                                2 => {
                                    for (j, d) in SLIDERS.iter().enumerate() {
                                        st.values[j] = d.default;
                                        apply_slider_value(j, d.default);
                                    }
                                    st.status = "Reset to defaults (Save to keep)".to_string();
                                }
                                3 => {
                                    let snap = log::snapshot();
                                    st.status = if copy_to_clipboard(&snap) {
                                        "Diagnostics copied to clipboard".to_string()
                                    } else {
                                        "Clipboard busy; try again".to_string()
                                    };
                                }
                                _ => {}
                            }
                            handled = true;
                            break;
                        }
                    }
                }
                if save_clicked {
                    save_all(&mut st);
                }
                if !handled && my <= HEADER_H {
                    let mut pt = Point { x: 0, y: 0 };
                    unsafe { GetCursorPos(&mut pt) };
                    st.dragging_window = true;
                    st.drag_off_x = pt.x - st.win_x;
                    st.drag_off_y = pt.y - st.win_y;
                    unsafe { SetCapture(hwnd) };
                }
            }
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            0
        }
        WM_MOUSEMOVE => {
            let mut need_paint = false;
            let mut move_to = None;
            {
                let mut st = STATE.lock().unwrap();
                if st.dragging_window {
                    let mut pt = Point { x: 0, y: 0 };
                    unsafe { GetCursorPos(&mut pt) };
                    let (nx, ny) = clamp_pos(hwnd, pt.x - st.drag_off_x, pt.y - st.drag_off_y);
                    st.win_x = nx;
                    st.win_y = ny;
                    move_to = Some((nx, ny));
                } else if let Some(i) = st.dragging_slider {
                    update_slider_from_x(&mut st, i, mx);
                    need_paint = true;
                } else {
                    let hc = in_rect(mx, my, close_rect());
                    let hb = (0..BUTTONS.len()).find(|&i| in_rect(mx, my, btn_rect(i)));
                    if hc != st.hover_close || hb != st.hover_btn {
                        st.hover_close = hc;
                        st.hover_btn = hb;
                        need_paint = true;
                    }
                }
            }
            if let Some((nx, ny)) = move_to {
                unsafe {
                    crate::sys::SetWindowPos(hwnd, HWND_TOPMOST as Hwnd, nx, ny, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            if need_paint {
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let mut pos_to_save = None;
            {
                let mut st = STATE.lock().unwrap();
                if st.dragging_window {
                    st.dragging_window = false;
                    pos_to_save = Some((st.win_x, st.win_y));
                }
                st.dragging_slider = None;
            }
            if msg == WM_LBUTTONUP {
                unsafe { ReleaseCapture() };
            }
            if let Some((x, y)) = pos_to_save {
                save_pos(x, y);
            }
            0
        }
        WM_DESTROY => 0,
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub fn spawn() {
    std::thread::spawn(|| unsafe {
        let cls = wide("ViceWideOverlay");
        let wc = WndClassExW {
            cbSize: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            lpfnWndProc: wnd_proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: std::ptr::null_mut(),
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let (init_x, init_y) = {
            let mut st = STATE.lock().unwrap();
            load_from_ini(&mut st);
            (st.win_x, st.win_y)
        };

        let title = wide("ViceWide");
        let hwnd = crate::sys::CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            init_x,
            init_y,
            W,
            H,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            log::info("overlay: CreateWindowExW failed");
            return;
        }
        SetLayeredWindowAttributes(hwnd, 0, 236, LWA_ALPHA);
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const u32 as *const c_void, 4);
        let border = rgb(54, 59, 70);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const u32 as *const c_void, 4);

        log::info("overlay: ready (press F10 to toggle, Esc to close)");

        let mut f10_was_down = false;
        let mut esc_was_down = false;
        let mut msg = std::mem::zeroed::<Msg>();
        loop {
            let f10_down = (GetAsyncKeyState(VK_F10) as u16 & 0x8000) != 0;
            let esc_down = (GetAsyncKeyState(VK_ESCAPE) as u16 & 0x8000) != 0;

            if f10_down && !f10_was_down {
                let (show, x, y) = {
                    let mut st = STATE.lock().unwrap();
                    st.visible = !st.visible;
                    if st.visible {
                        load_from_ini(&mut st);
                        let (cx, cy) = clamp_pos(hwnd, st.win_x, st.win_y);
                        st.win_x = cx;
                        st.win_y = cy;
                    }
                    (st.visible, st.win_x, st.win_y)
                };
                if show {
                    crate::sys::SetWindowPos(hwnd, HWND_TOPMOST as Hwnd, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    crate::sys::ShowWindow(hwnd, SW_SHOWNA);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                } else {
                    crate::sys::ShowWindow(hwnd, SW_HIDE);
                }
            } else if esc_down && !esc_was_down {
                let hide = {
                    let mut st = STATE.lock().unwrap();
                    if st.visible { st.visible = false; true } else { false }
                };
                if hide {
                    crate::sys::ShowWindow(hwnd, SW_HIDE);
                }
            }
            f10_was_down = f10_down;
            esc_was_down = esc_down;

            while crate::sys::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                crate::sys::TranslateMessage(&msg);
                crate::sys::DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    });
}