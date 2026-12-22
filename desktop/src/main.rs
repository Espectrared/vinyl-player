#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop_layer;

use desktop_layer::AnchorPosition;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    Manager, WebviewWindow, WindowEvent,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use vinyl_player_backend::{core::config::AppConfig, server::run_server};

static ALWAYS_ON_TOP: AtomicBool = AtomicBool::new(false);

fn log_line(msg: &str) {
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(desktop_layer::log_file_path())
    {
        let _ = writeln!(f, "{msg}");
    }
}

#[cfg(target_os = "windows")]
fn show_windows_error_box(title: &str, body: &str) {
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, utype: u32) -> i32;
    }
    let mut t: Vec<u16> = title.encode_utf16().collect();
    t.push(0);
    let mut b: Vec<u16> = body.encode_utf16().collect();
    b.push(0);
    unsafe {
        MessageBoxW(0, b.as_ptr(), t.as_ptr(), 0x10); // MB_ICONERROR
    }
}

#[cfg(not(target_os = "windows"))]
fn show_windows_error_box(_title: &str, body: &str) {
    eprintln!("{body}");
}

#[tauri::command]
fn is_layer_shell() -> bool {
    desktop_layer::is_layer_shell_active()
}

#[tauri::command]
fn nudge_widget(window: WebviewWindow, dx: i32, dy: i32) {
    desktop_layer::nudge(&window, dx, dy);
}

#[tauri::command]
fn save_widget_position(window: WebviewWindow) {
    desktop_layer::persist_current_position(&window);
}

#[tauri::command]
fn start_drag(window: WebviewWindow) -> Result<(), String> {
    if desktop_layer::is_layer_shell_active() {
        return Ok(());
    }
    window.start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
fn resize_widget(window: WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    desktop_layer::resize(&window, width, height)
}

#[tauri::command]
fn toggle_always_on_top(window: WebviewWindow) -> Result<bool, String> {
    let next = !ALWAYS_ON_TOP.load(Ordering::Relaxed);
    desktop_layer::set_on_top(&window, next);
    ALWAYS_ON_TOP.store(next, Ordering::Relaxed);
    desktop_layer::save_always_on_top(next);
    Ok(next)
}

#[tauri::command]
fn hide_widget(window: WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|e| e.to_string())
}

fn is_safe_external_url(url: &str) -> bool {
    let allowed_scheme = url.starts_with("http://127.0.0.1") || url.starts_with("https://");
    let has_forbidden = url
        .chars()
        .any(|c| matches!(c, '&' | '|' | ';' | '\n' | '\r' | '"'));
    allowed_scheme && !has_forbidden
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !is_safe_external_url(&url) {
        return Err("URL externa no permitida".to_string());
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn check_existing_daemon(addr: &str) -> bool {
    use std::io::{Read, Write};
    let Ok(mut stream) = std::net::TcpStream::connect(addr) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(800)));
    let req = format!("GET /api/health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        log_line(&format!("Puerto {addr} ocupado, no se pudo consultar /api/health."));
        return false;
    }
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    if buf.contains("vinyl-player-daemon") {
        true
    } else {
        log_line(&format!(
            "Error: el puerto {addr} está ocupado por otro servicio (no es vinyl-player-daemon)."
        ));
        false
    }
}

fn spawn_embedded_backend() {
    let config = AppConfig::load();
    let addr = format!("{}:{}", config.host, config.port);

    // If port already responds, verify it's actually vinyl-player-daemon before reusing
    if std::net::TcpStream::connect(&addr).is_ok() {
        let _ = check_existing_daemon(&addr);
        return;
    }

    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to build embedded tokio runtime");
        rt.block_on(async move {
            if let Err(e) = run_server(config).await {
                eprintln!("Embedded backend notice: {e}");
            }
        });
    });

    for _ in 0..30 {
        if std::net::TcpStream::connect(&addr).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("Vinyl Player Widget panic: {info}");
        log_line(&msg);
        show_windows_error_box("Vinyl Player Widget - Error", &msg);
    }));

    log_line("Starting Vinyl Player Widget...");
    spawn_embedded_backend();
    log_line("Embedded backend ready on http://127.0.0.1:8888");

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            is_layer_shell,
            nudge_widget,
            save_widget_position,
            start_drag,
            resize_widget,
            toggle_always_on_top,
            hide_widget,
            open_external_url,
        ])
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                let saved_on_top = desktop_layer::load_always_on_top();
                ALWAYS_ON_TOP.store(saved_on_top, Ordering::Relaxed);
                desktop_layer::init_desktop_layer(&win, AnchorPosition::Center);
                if saved_on_top {
                    desktop_layer::set_on_top(&win, true);
                }

                let win_clone = win.clone();
                win.on_window_event(move |event| match event {
                    WindowEvent::Focused(false) => {
                        desktop_layer::send_to_bottom_if_needed(
                            &win_clone,
                            ALWAYS_ON_TOP.load(Ordering::Relaxed),
                        );
                    }
                    WindowEvent::Moved(_) => {
                        desktop_layer::persist_current_position(&win_clone);
                    }
                    _ => {}
                });
            }

            let toggle_item =
                MenuItem::with_id(app, "toggle", "Mostrar / Ocultar Widget", true, None::<&str>)?;
            let layer_item = MenuItem::with_id(
                app,
                "pin",
                "Alternar Fondo / Encima",
                true,
                None::<&str>,
            )?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let pos_center =
                MenuItem::with_id(app, "pos_center", "Posición: Centro", true, None::<&str>)?;
            let pos_br = MenuItem::with_id(
                app,
                "pos_br",
                "Posición: Abajo-Derecha",
                true,
                None::<&str>,
            )?;
            let pos_bl = MenuItem::with_id(
                app,
                "pos_bl",
                "Posición: Abajo-Izquierda",
                true,
                None::<&str>,
            )?;
            let pos_tr = MenuItem::with_id(
                app,
                "pos_tr",
                "Posición: Arriba-Derecha",
                true,
                None::<&str>,
            )?;
            let pos_tl = MenuItem::with_id(
                app,
                "pos_tl",
                "Posición: Arriba-Izquierda",
                true,
                None::<&str>,
            )?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit_item = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[
                    &toggle_item,
                    &layer_item,
                    &sep1,
                    &pos_center,
                    &pos_br,
                    &pos_bl,
                    &pos_tr,
                    &pos_tl,
                    &sep2,
                    &quit_item,
                ],
            )?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Vinyl Player Widget")
                .on_menu_event(|app, event| {
                    let Some(win) = app.get_webview_window("main") else {
                        if event.id.as_ref() == "quit" {
                            app.exit(0);
                        }
                        return;
                    };
                    match event.id.as_ref() {
                        "toggle" => {
                            let visible = win.is_visible().unwrap_or(false);
                            if visible {
                                let _ = win.hide();
                            } else {
                                let _ = win.show();
                                desktop_layer::send_to_bottom_if_needed(
                                    &win,
                                    ALWAYS_ON_TOP.load(Ordering::Relaxed),
                                );
                            }
                        }
                        "pin" => {
                            let next = !ALWAYS_ON_TOP.load(Ordering::Relaxed);
                            desktop_layer::set_on_top(&win, next);
                            ALWAYS_ON_TOP.store(next, Ordering::Relaxed);
                            desktop_layer::save_always_on_top(next);
                        }
                        "pos_center" => desktop_layer::set_anchor(&win, AnchorPosition::Center),
                        "pos_br" => desktop_layer::set_anchor(&win, AnchorPosition::BottomRight),
                        "pos_bl" => desktop_layer::set_anchor(&win, AnchorPosition::BottomLeft),
                        "pos_tr" => desktop_layer::set_anchor(&win, AnchorPosition::TopRight),
                        "pos_tl" => desktop_layer::set_anchor(&win, AnchorPosition::TopLeft),
                        "quit" => app.exit(0),
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            let visible = win.is_visible().unwrap_or(false);
                            if visible {
                                let _ = win.hide();
                            } else {
                                let _ = win.show();
                                desktop_layer::send_to_bottom_if_needed(
                                    &win,
                                    ALWAYS_ON_TOP.load(Ordering::Relaxed),
                                );
                            }
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            if let Err(e) = tray_builder.build(app) {
                log_line(&format!("Tray icon warning (non-fatal): {e}"));
            }

            log_line("Widget window & tray setup complete.");
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            let msg = format!(
                "No se pudo iniciar Vinyl Player Widget:\n{e}\n\nSi estás en Windows, verifica que tengas Microsoft Edge WebView2 Runtime instalado."
            );
            log_line(&msg);
            show_windows_error_box("Vinyl Player Widget - Error", &msg);
        });
}
