use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::bridge;
use crate::downloader::Manager;
use crate::models::{ScrapedItem, TaskView};
use crate::settings::Settings;

#[tauri::command]
pub async fn list_tasks(mgr: State<'_, Arc<Manager>>) -> Result<Vec<TaskView>, String> {
    Ok(mgr.snapshot().await)
}

#[tauri::command]
pub async fn add_download(
    mgr: State<'_, Arc<Manager>>,
    url: String,
    save_dir: Option<String>,
    segments: Option<usize>,
    filename: Option<String>,
) -> Result<TaskView, String> {
    mgr.add(url, save_dir, segments, filename, "manual", Vec::new())
        .await
}

#[tauri::command]
pub async fn add_batch(
    mgr: State<'_, Arc<Manager>>,
    urls: Vec<String>,
    save_dir: Option<String>,
    segments: Option<usize>,
    source: Option<String>,
) -> Result<usize, String> {
    let src = source.unwrap_or_else(|| "scrape".into());
    let mut ok = 0usize;
    for u in urls {
        if mgr
            .add(u, save_dir.clone(), segments, None, &src, Vec::new())
            .await
            .is_ok()
        {
            ok += 1;
        }
    }
    Ok(ok)
}

#[tauri::command]
pub async fn pause_task(mgr: State<'_, Arc<Manager>>, id: String) -> Result<(), String> {
    mgr.pause(&id).await
}

#[tauri::command]
pub async fn resume_task(mgr: State<'_, Arc<Manager>>, id: String) -> Result<(), String> {
    mgr.resume(&id).await
}

#[tauri::command]
pub async fn remove_task(mgr: State<'_, Arc<Manager>>, id: String, delete_file: bool) -> Result<(), String> {
    mgr.remove(&id, delete_file).await
}

#[tauri::command]
pub async fn open_task(mgr: State<'_, Arc<Manager>>, id: String) -> Result<(), String> {
    let tasks = mgr.snapshot().await;
    let t = tasks.into_iter().find(|t| t.id == id).ok_or("任务不存在")?;
    reveal(&t.save_path, false);
    Ok(())
}

#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    reveal(&path, true);
    Ok(())
}

#[tauri::command]
pub async fn get_settings(mgr: State<'_, Arc<Manager>>) -> Result<Settings, String> {
    Ok(mgr.settings().await)
}

#[tauri::command]
pub async fn set_settings(mgr: State<'_, Arc<Manager>>, settings: Settings) -> Result<Settings, String> {
    mgr.apply_settings(settings).await;
    let s = mgr.settings().await;
    if s.bridge_enabled {
        let _ = bridge::start(s.bridge_port, mgr.inner().clone());
    } else {
        bridge::stop();
    }
    Ok(s)
}

#[tauri::command]
pub async fn scrape_page(mgr: State<'_, Arc<Manager>>, url: String, filter: String) -> Result<Vec<ScrapedItem>, String> {
    crate::scrape::scrape(&mgr.client, &url, &filter)
        .await
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub running: bool,
    pub port: u16,
    pub url: String,
}

#[tauri::command]
pub fn bridge_status() -> BridgeStatus {
    match bridge::running_port() {
        Some(p) => BridgeStatus {
            running: true,
            port: p,
            url: format!("http://127.0.0.1:{}/ping", p),
        },
        None => BridgeStatus {
            running: false,
            port: 0,
            url: String::new(),
        },
    }
}

#[tauri::command]
pub async fn restart_bridge(mgr: State<'_, Arc<Manager>>, port: u16) -> Result<BridgeStatus, String> {
    let p = bridge::start(port, mgr.inner().clone())?;
    Ok(BridgeStatus {
        running: true,
        port: p,
        url: format!("http://127.0.0.1:{}/ping", p),
    })
}

#[tauri::command]
pub fn default_dir() -> String {
    crate::settings::default_download_dir()
}

fn reveal(path: &str, select: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .arg(if select {
                format!("/select,\"{}\"", path)
            } else {
                format!("\"{}\"", path)
            })
            .creation_flags(0x08000000)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        let _ = select;
    }
}

#[tauri::command]
pub async fn pick_directory(current: Option<String>) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms | Out-Null; \
             $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
             $d.Description = '选择下载保存目录'; \
             $d.ShowNewFolderButton = $true; \
             if ('{}' -ne '' -and (Test-Path '{}')) {{ $d.SelectedPath = '{}' }}; \
             if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.SelectedPath }}",
            current.clone().unwrap_or_default().replace('\'', ""),
            current.clone().unwrap_or_default().replace('\'', ""),
            current.clone().unwrap_or_default().replace('\'', "")
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(0x08000000)
            .output()
            .map_err(|e| e.to_string())?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            Ok(None)
        } else {
            Ok(Some(s))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = current;
        Ok(None)
    }
}
