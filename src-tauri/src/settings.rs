use std::path::PathBuf;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub save_dir: String,
    /// 同时下载的任务数
    pub max_concurrent: usize,
    /// 每个任务的默认分片数（线程数）
    pub max_segments: usize,
    /// 全局限速，单位 KB/s，0 表示不限速
    pub speed_limit_kb: u32,
    /// 浏览器接管本地桥接服务
    pub bridge_enabled: bool,
    pub bridge_port: u16,
    /// 单连接超时秒数
    pub timeout_secs: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_dir: default_download_dir(),
            max_concurrent: 3,
            max_segments: 8,
            speed_limit_kb: 0,
            bridge_enabled: true,
            bridge_port: 17800,
            timeout_secs: 30,
        }
    }
}

pub fn default_download_dir() -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(&profile).join("Downloads");
        if p.exists() {
            return p.to_string_lossy().to_string();
        }
        return profile;
    }
    std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| ".".into())
}

impl Settings {
    pub fn load() -> Self {
        let path = crate::store::data_dir().join("settings.json");
        match std::fs::read_to_string(&path) {
            Ok(s) => serde_json::from_str::<Settings>(&s).unwrap_or_default(),
            Err(_) => {
                let s = Settings::default();
                let _ = s.save();
                s
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = crate::store::data_dir();
        std::fs::create_dir_all(&dir)?;
        let text = serde_json::to_string_pretty(self).unwrap_or_default();
        std::fs::write(dir.join("settings.json"), text)
    }

    pub fn normalized(mut self) -> Self {
        self.max_concurrent = self.max_concurrent.clamp(1, 16);
        self.max_segments = self.max_segments.clamp(1, 32);
        self.bridge_port = if self.bridge_port < 1024 { 17800 } else { self.bridge_port };
        if self.save_dir.trim().is_empty() {
            self.save_dir = default_download_dir();
        }
        self
    }
}