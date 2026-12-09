#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    LogicalSize, Manager, WebviewWindow,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use vinyl_player_backend::{core::config::AppConfig, server::run_server};

static ALWAYS_ON_TOP: AtomicBool = AtomicBool::new(false);

#[tauri::command]
fn start_drag(window: WebviewWindow) -> Result<(), String> {
    window.start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
fn resize_widget(window: WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    window
        .set_size(LogicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_always_on_top(window: WebviewWindow) -> Result<bool, String> {
    let next = !ALWAYS_ON_TOP.load(Ordering::Relaxed);
    window.set_always_on_top(next).map_err(|e| e.to_string())?;
    ALWAYS_ON_TOP.store(next, Ordering::Relaxed);
    Ok(next)
}

#[tauri::command]
fn hide_widget(window: WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|e| e.to_string())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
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

fn spawn_embedded_backend() {
    let config = AppConfig::load();
    let addr = format!("{}:{}", config.host, config.port);

    // If standalone daemon is already running on 127.0.0.1:8888, reuse it cleanly
    if std::net::TcpStream::connect(&addr).is_ok() {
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

    // Brief wait so port 8888 is listening before WebView navigates
    for _ in 0..30 {
        if std::net::TcpStream::connect(&addr).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

fn main() {
    spawn_embedded_backend();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            start_drag,
            resize_widget,
            toggle_always_on_top,
            hide_widget,
            open_external_url,
        ])
        .setup(|app| {
            let toggle_item =
                MenuItem::with_id(app, "toggle", "Mostrar / Ocultar Widget", true, None::<&str>)?;
            let pin_item =
                MenuItem::with_id(app, "pin", "Alternar Siempre Encima", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle_item, &pin_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Vinyl Player Widget")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let visible = win.is_visible().unwrap_or(false);
                            if visible {
                                let _ = win.hide();
                            } else {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                    }
                    "pin" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let next = !ALWAYS_ON_TOP.load(Ordering::Relaxed);
                            let _ = win.set_always_on_top(next);
                            ALWAYS_ON_TOP.store(next, Ordering::Relaxed);
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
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
                                let _ = win.set_focus();
                            }
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Vinyl Player Widget");
}
