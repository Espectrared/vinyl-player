use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use vinyl_player_backend::core::config::AppConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorPosition {
    Center,
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SavedPosition {
    pub x: i32,
    pub y: i32,
    #[serde(default)]
    pub always_on_top: bool,
}

static CONFIG_DIR: OnceLock<PathBuf> = OnceLock::new();
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static POS_PATH: OnceLock<PathBuf> = OnceLock::new();

fn config_dir() -> &'static PathBuf {
    CONFIG_DIR.get_or_init(|| AppConfig::load().config_dir)
}

pub fn log_file_path() -> &'static PathBuf {
    LOG_PATH.get_or_init(|| config_dir().join("widget.log"))
}

fn pos_file_path() -> &'static PathBuf {
    POS_PATH.get_or_init(|| config_dir().join("widget-pos.json"))
}

pub fn load_saved_position() -> Option<SavedPosition> {
    let raw = fs::read_to_string(pos_file_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_position(mut pos: SavedPosition) {
    if let Some(prev) = load_saved_position() {
        pos.always_on_top = prev.always_on_top;
    }
    if let Ok(data) = serde_json::to_string_pretty(&pos) {
        let _ = fs::write(pos_file_path(), data);
    }
}

pub fn load_always_on_top() -> bool {
    load_saved_position().map(|p| p.always_on_top).unwrap_or(false)
}

pub fn save_always_on_top(on_top: bool) {
    let mut pos = load_saved_position().unwrap_or(SavedPosition {
        x: 200,
        y: 140,
        always_on_top: on_top,
    });
    pos.always_on_top = on_top;
    if let Ok(data) = serde_json::to_string_pretty(&pos) {
        let _ = fs::write(pos_file_path(), data);
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{AnchorPosition, SavedPosition, load_saved_position, save_position};
    use gtk::prelude::*;
    use libloading::{Library, Symbol};
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicI32, Ordering},
    };
    use tauri::WebviewWindow;

    const LAYER_BOTTOM: c_int = 1;
    const LAYER_TOP: c_int = 2;

    const EDGE_LEFT: c_int = 0;
    const EDGE_RIGHT: c_int = 1;
    const EDGE_TOP: c_int = 2;
    const EDGE_BOTTOM: c_int = 3;

    const KEYBOARD_ON_DEMAND: c_int = 2;
    const EDGE_MARGIN: c_int = 28;

    static LAYER_LIB: OnceLock<Option<Library>> = OnceLock::new();
    static LAYER_ACTIVE: AtomicBool = AtomicBool::new(false);
    static POS_X: AtomicI32 = AtomicI32::new(200);
    static POS_Y: AtomicI32 = AtomicI32::new(140);
    static CUR_W: AtomicI32 = AtomicI32::new(660);
    static CUR_H: AtomicI32 = AtomicI32::new(445);

    fn lib() -> Option<&'static Library> {
        LAYER_LIB
            .get_or_init(|| unsafe { Library::new("libgtk-layer-shell.so.0").ok() })
            .as_ref()
    }

    pub fn is_layer_shell_active() -> bool {
        LAYER_ACTIVE.load(Ordering::Relaxed)
    }

    fn monitor_work_size(win: &WebviewWindow) -> (i32, i32) {
        let mon = win
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| win.primary_monitor().ok().flatten())
            .or_else(|| win.available_monitors().ok().and_then(|m| m.into_iter().next()));
        if let Some(mon) = mon {
            let scale = mon.scale_factor();
            return (
                (mon.size().width as f64 / scale).round() as i32,
                (mon.size().height as f64 / scale).round() as i32,
            );
        }
        (1920, 1080)
    }

    fn apply_xy_margins(win: &WebviewWindow, x: i32, y: i32) {
        let Ok(gtk_win) = win.gtk_window() else { return };
        let Some(library) = lib() else { return };

        let (mw, mh) = monitor_work_size(win);
        let w = CUR_W.load(Ordering::Relaxed);
        let h = CUR_H.load(Ordering::Relaxed);
        let cx = x.clamp(0, (mw - w).max(0));
        let cy = y.clamp(0, (mh - h).max(0));

        POS_X.store(cx, Ordering::Relaxed);
        POS_Y.store(cy, Ordering::Relaxed);

        unsafe {
            let Ok(set_edge): Result<Symbol<unsafe extern "C" fn(*mut c_void, c_int, c_int)>, _> =
                library.get(b"gtk_layer_set_anchor\0")
            else {
                return;
            };
            let Ok(set_margin): Result<Symbol<unsafe extern "C" fn(*mut c_void, c_int, c_int)>, _> =
                library.get(b"gtk_layer_set_margin\0")
            else {
                return;
            };

            let ptr: *mut c_void = gtk_win.as_ptr() as *mut c_void;
            set_edge(ptr, EDGE_LEFT, 1);
            set_edge(ptr, EDGE_TOP, 1);
            set_edge(ptr, EDGE_RIGHT, 0);
            set_edge(ptr, EDGE_BOTTOM, 0);

            set_margin(ptr, EDGE_LEFT, cx);
            set_margin(ptr, EDGE_TOP, cy);
            set_margin(ptr, EDGE_RIGHT, 0);
            set_margin(ptr, EDGE_BOTTOM, 0);

            if let Ok(force_commit) =
                library.get::<unsafe extern "C" fn(*mut c_void)>(b"gtk_layer_try_force_commit\0")
            {
                force_commit(ptr);
            }
        }
    }

    pub fn init_desktop_layer(win: &WebviewWindow, pos: AnchorPosition) -> bool {
        let Ok(gtk_win) = win.gtk_window() else {
            return false;
        };

        let Some(library) = lib() else {
            let _ = win.show();
            return false;
        };

        unsafe {
            let is_supported: Symbol<unsafe extern "C" fn() -> c_int> =
                match library.get(b"gtk_layer_is_supported\0") {
                    Ok(f) => f,
                    Err(_) => {
                        let _ = win.show();
                        return false;
                    }
                };

            if is_supported() == 0 {
                let _ = win.show();
                return false;
            }

            let init_fn: Symbol<unsafe extern "C" fn(*mut c_void)> =
                match library.get(b"gtk_layer_init_for_window\0") {
                    Ok(f) => f,
                    Err(_) => {
                        let _ = win.show();
                        return false;
                    }
                };
            let set_ns: Symbol<unsafe extern "C" fn(*mut c_void, *const c_char)> =
                match library.get(b"gtk_layer_set_namespace\0") {
                    Ok(f) => f,
                    Err(_) => {
                        let _ = win.show();
                        return false;
                    }
                };
            let set_layer: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
                match library.get(b"gtk_layer_set_layer\0") {
                    Ok(f) => f,
                    Err(_) => {
                        let _ = win.show();
                        return false;
                    }
                };
            let set_exclusive: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
                match library.get(b"gtk_layer_set_exclusive_zone\0") {
                    Ok(f) => f,
                    Err(_) => {
                        let _ = win.show();
                        return false;
                    }
                };
            let set_kb: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
                match library.get(b"gtk_layer_set_keyboard_mode\0") {
                    Ok(f) => f,
                    Err(_) => {
                        let _ = win.show();
                        return false;
                    }
                };

            if gtk_win.is_realized() {
                gtk_win.unrealize();
            }

            let ptr: *mut c_void = gtk_win.as_ptr() as *mut c_void;
            init_fn(ptr);
            set_ns(ptr, c"vinyl-player-widget".as_ptr());
            set_layer(ptr, LAYER_BOTTOM);
            set_exclusive(ptr, 0);
            set_kb(ptr, KEYBOARD_ON_DEMAND);
        }

        LAYER_ACTIVE.store(true, Ordering::Relaxed);
        gtk_win.set_size_request(660, 445);
        gtk_win.resize(1, 1);

        if let Some(saved) = load_saved_position() {
            apply_xy_margins(win, saved.x, saved.y);
        } else {
            set_anchor(win, pos);
        }

        gtk_win.show_all();
        true
    }

    pub fn set_anchor(win: &WebviewWindow, pos: AnchorPosition) {
        if !is_layer_shell_active() {
            return;
        }
        let (mw, mh) = monitor_work_size(win);
        let w = CUR_W.load(Ordering::Relaxed);
        let h = CUR_H.load(Ordering::Relaxed);
        let (x, y) = match pos {
            AnchorPosition::Center => ((mw - w) / 2, (mh - h) / 2),
            AnchorPosition::BottomRight => (mw - w - EDGE_MARGIN, mh - h - EDGE_MARGIN),
            AnchorPosition::BottomLeft => (EDGE_MARGIN, mh - h - EDGE_MARGIN),
            AnchorPosition::TopRight => (mw - w - EDGE_MARGIN, EDGE_MARGIN),
            AnchorPosition::TopLeft => (EDGE_MARGIN, EDGE_MARGIN),
        };
        apply_xy_margins(win, x, y);
        save_position(SavedPosition {
            x: POS_X.load(Ordering::Relaxed),
            y: POS_Y.load(Ordering::Relaxed),
            always_on_top: false,
        });
    }

    pub fn nudge(win: &WebviewWindow, dx: i32, dy: i32) {
        if !is_layer_shell_active() {
            return;
        }
        let nx = POS_X.load(Ordering::Relaxed) + dx;
        let ny = POS_Y.load(Ordering::Relaxed) + dy;
        let win_clone = win.clone();
        let _ = win.run_on_main_thread(move || {
            apply_xy_margins(&win_clone, nx, ny);
        });
    }

    pub fn persist_current_position(_win: &WebviewWindow) {
        if !is_layer_shell_active() {
            return;
        }
        save_position(SavedPosition {
            x: POS_X.load(Ordering::Relaxed),
            y: POS_Y.load(Ordering::Relaxed),
            always_on_top: false,
        });
    }

    pub fn set_on_top(win: &WebviewWindow, on_top: bool) {
        if is_layer_shell_active() {
            let Ok(gtk_win) = win.gtk_window() else { return };
            let Some(library) = lib() else { return };
            unsafe {
                if let Ok(set_layer) =
                    library.get::<unsafe extern "C" fn(*mut c_void, c_int)>(b"gtk_layer_set_layer\0")
                {
                    let ptr: *mut c_void = gtk_win.as_ptr() as *mut c_void;
                    set_layer(ptr, if on_top { LAYER_TOP } else { LAYER_BOTTOM });
                }
            }
        } else {
            let _ = win.set_always_on_top(on_top);
        }
    }

    pub fn resize(win: &WebviewWindow, width: f64, height: f64) -> Result<(), String> {
        let w = width as i32;
        let h = height as i32;
        CUR_W.store(w, Ordering::Relaxed);
        CUR_H.store(h, Ordering::Relaxed);
        if is_layer_shell_active() {
            let gtk_win = win.gtk_window().map_err(|e| e.to_string())?;
            gtk_win.set_size_request(w, h);
            gtk_win.resize(1, 1);
            // Keep inside monitor bounds when expanding (e.g. CoverFlow / Themes drawer)
            apply_xy_margins(win, POS_X.load(Ordering::Relaxed), POS_Y.load(Ordering::Relaxed));
            Ok(())
        } else {
            win.set_size(tauri::LogicalSize::new(width, height))
                .map_err(|e| e.to_string())
        }
    }

    pub fn send_to_bottom_if_needed(_win: &WebviewWindow, _on_top: bool) {}
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{AnchorPosition, SavedPosition, load_saved_position, save_position};
    use tauri::{LogicalPosition, LogicalSize, WebviewWindow};

    const GW_HWNDNEXT: u32 = 2;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOACTIVATE: u32 = 0x0010;

    unsafe extern "system" {
        fn GetTopWindow(hwnd: isize) -> isize;
        fn GetWindow(hwnd: isize, ucmd: u32) -> isize;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetClassNameW(hwnd: isize, lpclassname: *mut u16, nmaxcount: i32) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    pub fn is_layer_shell_active() -> bool {
        false
    }

    fn window_class_name(hwnd: isize) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn push_behind_apps_above_desktop(win: &WebviewWindow) {
        let Ok(hwnd_wrapper) = win.hwnd() else {
            return;
        };
        let my_hwnd = hwnd_wrapper.0 as isize;
        unsafe {
            let mut target_after: isize = 0;
            let mut cur = GetTopWindow(0);
            let mut guard = 0;
            while cur != 0 && guard < 512 {
                guard += 1;
                if cur != my_hwnd && IsWindowVisible(cur) != 0 {
                    let cls = window_class_name(cur);
                    if cls == "Progman" || cls == "WorkerW" {
                        break;
                    }
                    if !cls.is_empty()
                        && cls != "Shell_TrayWnd"
                        && cls != "Shell_SecondaryTrayWnd"
                        && cls != "NotifyIconOverflowWindow"
                    {
                        target_after = cur;
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
            if target_after != 0 {
                SetWindowPos(
                    my_hwnd,
                    target_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn init_desktop_layer(win: &WebviewWindow, pos: AnchorPosition) -> bool {
        let _ = win.set_always_on_top(false);
        if let Some(saved) = load_saved_position() {
            let (cx, cy) = clamp_to_monitors(win, saved.x, saved.y);
            let _ = win.set_position(LogicalPosition::new(cx as f64, cy as f64));
        } else {
            set_anchor(win, pos);
        }
        let _ = win.show();
        let _ = win.set_focus();
        true
    }

    fn clamp_to_monitors(win: &WebviewWindow, x: i32, y: i32) -> (i32, i32) {
        if let Ok(monitors) = win.available_monitors() {
            for mon in monitors {
                let scale = mon.scale_factor();
                let mx = (mon.position().x as f64 / scale).round() as i32;
                let my = (mon.position().y as f64 / scale).round() as i32;
                let mw = (mon.size().width as f64 / scale).round() as i32;
                let mh = (mon.size().height as f64 / scale).round() as i32;
                if x >= mx && x < mx + mw && y >= my && y < my + mh {
                    return (
                        x.clamp(mx, (mx + mw - 120).max(mx)),
                        y.clamp(my, (my + mh - 120).max(my)),
                    );
                }
            }
        }
        (x.max(0), y.max(0))
    }

    pub fn set_anchor(win: &WebviewWindow, pos: AnchorPosition) {
        let Ok(Some(monitor)) = win.current_monitor() else {
            return;
        };
        let scale = monitor.scale_factor();
        let mon_w = monitor.size().width as f64 / scale;
        let mon_h = monitor.size().height as f64 / scale;
        let win_size = win
            .outer_size()
            .map(|s| (s.width as f64 / scale, s.height as f64 / scale))
            .unwrap_or((660.0, 445.0));
        let margin = 28.0;

        let (x, y) = match pos {
            AnchorPosition::Center => ((mon_w - win_size.0) / 2.0, (mon_h - win_size.1) / 2.0),
            AnchorPosition::BottomRight => (mon_w - win_size.0 - margin, mon_h - win_size.1 - margin - 40.0),
            AnchorPosition::BottomLeft => (margin, mon_h - win_size.1 - margin - 40.0),
            AnchorPosition::TopRight => (mon_w - win_size.0 - margin, margin),
            AnchorPosition::TopLeft => (margin, margin),
        };
        let lx = x.max(0.0);
        let ly = y.max(0.0);
        let _ = win.set_position(LogicalPosition::new(lx, ly));
        save_position(SavedPosition {
            x: lx.round() as i32,
            y: ly.round() as i32,
            always_on_top: false,
        });
    }

    pub fn nudge(_win: &WebviewWindow, _dx: i32, _dy: i32) {}

    pub fn persist_current_position(win: &WebviewWindow) {
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        static LAST_WRITE: Mutex<Option<Instant>> = Mutex::new(None);
        if let Ok(mut guard) = LAST_WRITE.lock() {
            if let Some(prev) = *guard {
                if prev.elapsed() < Duration::from_millis(250) {
                    return;
                }
            }
            *guard = Some(Instant::now());
        }
        let Ok(pos) = win.outer_position() else { return };
        let scale = win
            .current_monitor()
            .ok()
            .flatten()
            .map(|m| m.scale_factor())
            .unwrap_or(1.0);
        save_position(SavedPosition {
            x: (pos.x as f64 / scale).round() as i32,
            y: (pos.y as f64 / scale).round() as i32,
            always_on_top: false,
        });
    }

    pub fn set_on_top(win: &WebviewWindow, on_top: bool) {
        let _ = win.set_always_on_top(on_top);
        if !on_top {
            push_behind_apps_above_desktop(win);
        }
    }

    pub fn resize(win: &WebviewWindow, width: f64, height: f64) -> Result<(), String> {
        win.set_size(LogicalSize::new(width, height))
            .map_err(|e| e.to_string())
    }

    pub fn send_to_bottom_if_needed(win: &WebviewWindow, on_top: bool) {
        if !on_top {
            push_behind_apps_above_desktop(win);
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use super::AnchorPosition;
    use tauri::{LogicalSize, WebviewWindow};

    pub fn is_layer_shell_active() -> bool {
        false
    }
    pub fn init_desktop_layer(win: &WebviewWindow, _pos: AnchorPosition) -> bool {
        let _ = win.show();
        false
    }
    pub fn set_anchor(_win: &WebviewWindow, _pos: AnchorPosition) {}
    pub fn nudge(_win: &WebviewWindow, _dx: i32, _dy: i32) {}
    pub fn persist_current_position(_win: &WebviewWindow) {}
    pub fn set_on_top(win: &WebviewWindow, on_top: bool) {
        let _ = win.set_always_on_top(on_top);
    }
    pub fn resize(win: &WebviewWindow, width: f64, height: f64) -> Result<(), String> {
        win.set_size(LogicalSize::new(width, height))
            .map_err(|e| e.to_string())
    }
    pub fn send_to_bottom_if_needed(_win: &WebviewWindow, _on_top: bool) {}
}

pub use platform::{
    init_desktop_layer, is_layer_shell_active, nudge, persist_current_position, resize,
    send_to_bottom_if_needed, set_anchor, set_on_top,
};
