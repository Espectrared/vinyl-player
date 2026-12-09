#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorPosition {
    Center,
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

#[cfg(target_os = "linux")]
mod platform {
    use super::AnchorPosition;
    use gtk::prelude::*;
    use libloading::{Library, Symbol};
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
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

    fn lib() -> Option<&'static Library> {
        LAYER_LIB
            .get_or_init(|| unsafe { Library::new("libgtk-layer-shell.so.0").ok() })
            .as_ref()
    }

    pub fn is_layer_shell_active() -> bool {
        LAYER_ACTIVE.load(Ordering::Relaxed)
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

            // Must initialize before GtkWindow is realized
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
        set_anchor(win, pos);
        gtk_win.set_size_request(660, 445);
        gtk_win.resize(1, 1);
        gtk_win.show_all();
        true
    }

    pub fn set_anchor(win: &WebviewWindow, pos: AnchorPosition) {
        if !is_layer_shell_active() {
            return;
        }
        let Ok(gtk_win) = win.gtk_window() else { return };
        let Some(library) = lib() else { return };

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
            let (left, right, top, bottom) = match pos {
                AnchorPosition::Center => (0, 0, 0, 0),
                AnchorPosition::BottomRight => (0, 1, 0, 1),
                AnchorPosition::BottomLeft => (1, 0, 0, 1),
                AnchorPosition::TopRight => (0, 1, 1, 0),
                AnchorPosition::TopLeft => (1, 0, 1, 0),
            };

            set_edge(ptr, EDGE_LEFT, left);
            set_edge(ptr, EDGE_RIGHT, right);
            set_edge(ptr, EDGE_TOP, top);
            set_edge(ptr, EDGE_BOTTOM, bottom);

            set_margin(ptr, EDGE_LEFT, if left == 1 { EDGE_MARGIN } else { 0 });
            set_margin(ptr, EDGE_RIGHT, if right == 1 { EDGE_MARGIN } else { 0 });
            set_margin(ptr, EDGE_TOP, if top == 1 { EDGE_MARGIN } else { 0 });
            set_margin(ptr, EDGE_BOTTOM, if bottom == 1 { EDGE_MARGIN } else { 0 });
        }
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
        if is_layer_shell_active() {
            let gtk_win = win.gtk_window().map_err(|e| e.to_string())?;
            gtk_win.set_size_request(width as i32, height as i32);
            gtk_win.resize(1, 1);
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
    use super::AnchorPosition;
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

    /// Places the widget behind all normal application windows, while strictly staying
    /// ABOVE the Windows Desktop shell (`Progman` / `WorkerW`) so all clicks & hovers work.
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
        set_anchor(win, pos);
        let _ = win.show();
        let _ = win.set_focus();
        true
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
        let _ = win.set_position(LogicalPosition::new(x.max(0.0), y.max(0.0)));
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
    init_desktop_layer, is_layer_shell_active, resize, send_to_bottom_if_needed, set_anchor,
    set_on_top,
};
