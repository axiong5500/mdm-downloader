use std::path::PathBuf;

use crate::models::Task;

pub fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| {
        std::env::temp_dir().to_string_lossy().to_string()
    });
    PathBuf::from(base).join("MDM")
}

pub fn tasks_file() -> PathBuf {
    data_dir().join("tasks.json")
}

pub fn load_tasks() -> Vec<Task> {
    match std::fs::read_to_string(tasks_file()) {
        Ok(text) => serde_json::from_str::<Vec<Task>>(&text).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// 原子写入：先写临时文件再重命名，避免进程被杀导致任务表损坏
pub fn save_tasks(tasks: &[Task]) -> std::io::Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let file = tasks_file();
    let tmp = file.with_extension("json.tmp");
    let text = serde_json::to_string(tasks).unwrap_or_else(|_| "[]".into());
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &file)
}