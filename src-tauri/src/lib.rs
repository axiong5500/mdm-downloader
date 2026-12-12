mod bridge;
mod commands;
mod downloader;
mod models;
mod scrape;
mod settings;
mod store;

use std::sync::Arc;

use tauri::Manager as _;

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let mgr = downloader::Manager::new(handle);
            app.manage(mgr.clone());
            mgr.start_loops();

            let m = mgr.clone();
            tauri::async_runtime::spawn(async move {
                let s = m.settings().await;
                if s.bridge_enabled {
                    let _ = bridge::start(s.bridge_port, m.clone());
                }
            });

            // 透明无边框窗口在某些环境下创建时未置 WS_VISIBLE，显式显示一次
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.set_focus();

                // WebView2 + 透明窗口首次合成会丢 backdrop-filter 图层（玻璃卡片整片消失），
                // 启动后抖动 1px 尺寸可强制重建合成层。
                let w = win.clone();
                std::thread::spawn(move || {
                    for delay in [700u64, 1600] {
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                        if let Ok(sz) = w.inner_size() {
                            let _ = w.set_size(tauri::PhysicalSize::new(sz.width + 1, sz.height + 1));
                            std::thread::sleep(std::time::Duration::from_millis(90));
                            let _ = w.set_size(tauri::PhysicalSize::new(sz.width, sz.height));
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_tasks,
            commands::add_download,
            commands::add_batch,
            commands::pause_task,
            commands::resume_task,
            commands::remove_task,
            commands::open_task,
            commands::reveal_path,
            commands::get_settings,
            commands::set_settings,
            commands::scrape_page,
            commands::bridge_status,
            commands::restart_bridge,
            commands::default_dir,
            commands::pick_directory,
        ])
        .run(tauri::generate_context!())
        .expect("FluxDL 启动失败");
}

#[allow(dead_code)]
fn _assert_send_sync() {
    fn check<T: Send + Sync>() {}
    check::<Arc<downloader::Manager>>();
}