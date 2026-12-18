#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod config;
mod cv_engine;
mod server;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, RwLock};
use std::thread;

use tauri::{LogicalPosition, LogicalSize, Position, Size, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

use crate::capture::{spawn_capture_loop, SharedTracker};
use crate::config::{is_valid_datapack, load_config, save_config, AppConfig};
use crate::cv_engine::CvEngine;
use crate::server::{start_local_server, UiCommand};

const HK_TOGGLE_VISIBLE: i32 = 1; // Alt + M
const HK_TOGGLE_THROUGH: i32 = 2; // Alt + T
const HK_TOGGLE_EXPAND: i32 = 3;  // Alt + F
const HK_FORCE_RELOC: i32 = 4;    // Alt + R

const PREVIEW_W: f64 = 276.0;
const PREVIEW_H: f64 = 256.0;

#[derive(Debug)]
enum MainEvent {
    Ui(UiCommand),
    ToggleVisible,
}

fn pick_valid_datapack(initial: &PathBuf) -> Option<PathBuf> {
    if !initial.as_os_str().is_empty() && is_valid_datapack(initial) {
        return Some(initial.clone());
    }
    rfd::FileDialog::new()
        .set_title("请选择 Gucia Library 地图数据包文件夹 (需包含 index.html 与 assets/map.webp)")
        .pick_folder()
        .filter(|p| is_valid_datapack(p))
}

fn spawn_hotkey_thread(tx: Sender<MainEvent>) {
    thread::spawn(move || unsafe {
        let _ = RegisterHotKey(None, HK_TOGGLE_VISIBLE, MOD_ALT, 'M' as u32);
        let _ = RegisterHotKey(None, HK_TOGGLE_THROUGH, MOD_ALT, 'T' as u32);
        let _ = RegisterHotKey(None, HK_TOGGLE_EXPAND, MOD_ALT, 'F' as u32);
        let _ = RegisterHotKey(None, HK_FORCE_RELOC, MOD_ALT, 'R' as u32);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                match msg.wParam.0 as i32 {
                    HK_TOGGLE_VISIBLE => {
                        let _ = tx.send(MainEvent::ToggleVisible);
                    }
                    HK_TOGGLE_THROUGH => {
                        let _ = tx.send(MainEvent::Ui(UiCommand::ToggleClickThrough));
                    }
                    HK_TOGGLE_EXPAND => {
                        let _ = tx.send(MainEvent::Ui(UiCommand::ToggleExpand));
                    }
                    HK_FORCE_RELOC => {
                        let _ = tx.send(MainEvent::Ui(UiCommand::ForceRelocate));
                    }
                    _ => {}
                }
            }
        }
    });
}

fn dock_preview_window(main_win: &tauri::WebviewWindow, preview_win: &tauri::WebviewWindow) {
    let Ok(pos) = main_win.outer_position() else { return };
    let Ok(size) = main_win.outer_size() else { return };
    let sf = main_win.scale_factor().unwrap_or(1.0);

    let mx = pos.x as f64 / sf;
    let my = pos.y as f64 / sf;
    let mw = size.width as f64 / sf;

    let mut mon_w = 1920.0;
    let mut mon_x = 0.0;
    if let Ok(Some(mon)) = main_win.current_monitor() {
        mon_w = mon.size().width as f64 / sf;
        mon_x = mon.position().x as f64 / sf;
    }

    // Place on right if enough room, otherwise on left
    let space_right = (mon_x + mon_w) - (mx + mw);
    let target_x = if space_right >= PREVIEW_W + 16.0 {
        mx + mw + 8.0
    } else {
        (mx - PREVIEW_W - 8.0).max(mon_x + 8.0)
    };
    let target_y = my.max(8.0);
    let _ = preview_win.set_position(Position::Logical(LogicalPosition::new(target_x, target_y)));
}

fn main() {
    let mut cfg: AppConfig = load_config();
    let initial_dir = PathBuf::from(&cfg.datapack_dir);
    let Some(datapack_dir) = pick_valid_datapack(&initial_dir) else {
        return;
    };
    cfg.datapack_dir = datapack_dir.to_string_lossy().to_string();
    save_config(&cfg);

    let datapack_root = Arc::new(RwLock::new(datapack_dir.clone()));
    let shared = Arc::new(SharedTracker::new(
        cfg.datapack_dir.clone(),
        cfg.target_window_keyword.clone(),
        (cfg.roi_cx_ratio, cfg.roi_cy_ratio, cfg.roi_r_ratio),
        false,
        cfg.opacity,
    ));

    {
        let shared_clone = Arc::clone(&shared);
        let dir_clone = datapack_dir.clone();
        thread::spawn(move || {
            let map_path = dir_clone.join("assets").join("map.webp");
            if let Ok(engine) = CvEngine::from_map_file(&map_path) {
                shared_clone.set_engine(Arc::new(engine), dir_clone.to_string_lossy().to_string());
            }
        });
    }

    let (ui_tx, ui_rx) = mpsc::channel::<UiCommand>();
    let (main_tx, main_rx) = mpsc::channel::<MainEvent>();

    {
        let tx = main_tx.clone();
        thread::spawn(move || {
            while let Ok(cmd) = ui_rx.recv() {
                if tx.send(MainEvent::Ui(cmd)).is_err() {
                    break;
                }
            }
        });
    }

    let port = start_local_server(Arc::clone(&datapack_root), Arc::clone(&shared), ui_tx);
    spawn_capture_loop(Arc::clone(&shared));
    spawn_hotkey_thread(main_tx);

    let start_url: tauri::Url = format!("http://127.0.0.1:{}/", port).parse().unwrap();
    let preview_url: tauri::Url = format!("http://127.0.0.1:{}/preview.html", port).parse().unwrap();

    tauri::Builder::default()
        .setup(move |app| {
            let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(start_url))
                .title("SilverMapTools")
                .decorations(false)
                .always_on_top(true)
                .transparent(true)
                .resizable(true)
                .inner_size(430.0, 440.0)
                .min_inner_size(320.0, 320.0)
                .build()?;

            let preview_win = WebviewWindowBuilder::new(app, "preview", WebviewUrl::External(preview_url))
                .title("SilverMapPreview")
                .decorations(false)
                .always_on_top(true)
                .transparent(true)
                .skip_taskbar(true)
                .focused(false)
                .visible(false)
                .inner_size(PREVIEW_W, PREVIEW_H)
                .build()?;

            if let Ok(Some(monitor)) = win.current_monitor() {
                let sf = monitor.scale_factor();
                let mw = monitor.size().width as f64 / sf;
                let x = (mw - 430.0 - 24.0).max(20.0);
                let _ = win.set_position(Position::Logical(LogicalPosition::new(x, 24.0)));
            }

            let app_handle = app.handle().clone();
            let shared_ev = Arc::clone(&shared);
            let root_ev = Arc::clone(&datapack_root);
            let mut cfg_ev = cfg.clone();

            thread::spawn(move || {
                while let Ok(ev) = main_rx.recv() {
                    match ev {
                        MainEvent::ToggleVisible => {
                            if win.is_visible().unwrap_or(true) {
                                let _ = preview_win.hide();
                                let _ = win.hide();
                            } else {
                                let _ = win.show();
                            }
                        }
                        MainEvent::Ui(UiCommand::Minimize) => {
                            let _ = preview_win.hide();
                            let _ = win.minimize();
                        }
                        MainEvent::Ui(UiCommand::ToggleExpand) => {
                            let expanded = {
                                let mut st = shared_ev.state.write().unwrap();
                                st.expanded = !st.expanded;
                                st.expanded
                            };
                            if expanded {
                                if let Ok(mut st) = shared_ev.state.write() {
                                    st.click_through = false;
                                }
                                let _ = win.set_ignore_cursor_events(false);
                                let _ = win.set_size(Size::Logical(LogicalSize::new(980.0, 680.0)));
                            } else {
                                let _ = win.set_size(Size::Logical(LogicalSize::new(430.0, 440.0)));
                            }
                        }
                        MainEvent::Ui(UiCommand::ToggleClickThrough) => {
                            let next = {
                                let mut st = shared_ev.state.write().unwrap();
                                st.click_through = !st.click_through;
                                st.click_through
                            };
                            if next {
                                let _ = preview_win.hide();
                            }
                            let _ = win.set_ignore_cursor_events(next);
                        }
                        MainEvent::Ui(UiCommand::ForceRelocate) => {
                            shared_ev.force_relocate.store(true, Ordering::Relaxed);
                        }
                        MainEvent::Ui(UiCommand::StartDrag) => {
                            let _ = win.start_dragging();
                        }
                        MainEvent::Ui(UiCommand::UpdatePreview(mode)) => {
                            if mode == "hide" {
                                let _ = preview_win.hide();
                            } else {
                                dock_preview_window(&win, &preview_win);
                                let _ = preview_win.set_ignore_cursor_events(mode == "hover");
                                let _ = preview_win.show();
                            }
                        }
                        MainEvent::Ui(UiCommand::PickDatapack) => {
                            if let Some(folder) = rfd::FileDialog::new()
                                .set_title("选择 Gucia Library 数据包文件夹")
                                .pick_folder()
                            {
                                if is_valid_datapack(&folder) {
                                    let dir_str = folder.to_string_lossy().to_string();
                                    *root_ev.write().unwrap() = folder.clone();
                                    cfg_ev.datapack_dir = dir_str.clone();
                                    save_config(&cfg_ev);

                                    let map_path = folder.join("assets").join("map.webp");
                                    if let Ok(engine) = CvEngine::from_map_file(&map_path) {
                                        shared_ev.set_engine(Arc::new(engine), dir_str);
                                    }
                                    let _ = win.eval("window.location.reload()");
                                }
                            }
                        }
                        MainEvent::Ui(UiCommand::Quit) => {
                            let _ = preview_win.hide();
                            app_handle.exit(0);
                            break;
                        }
                    }
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running SilverMapTools");
}
