#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop_layer;

use desktop_layer::AnchorPosition;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    Manager, WebviewWindow, WindowEvent,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use vinyl_player_backend::{core::config::AppConfig, server::run_server};

static ALWAYS_ON_TOP: AtomicBool = AtomicBool::new(false);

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
            if let Some(win) = app.get_webview_window("main") {
                desktop_layer::init_desktop_layer(&win, AnchorPosition::Center);

                let win_clone = win.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        desktop_layer::send_to_bottom_if_needed(
                            &win_clone,
                            ALWAYS_ON_TOP.load(Ordering::Relaxed),
                        );
                    }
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
            let _ = tray_builder.build(app)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Vinyl Player Widget");
}
