use std::collections::HashSet;

use anyhow::{anyhow, Result};
use scraper::{Html, Selector};

use crate::models::ScrapedItem;

fn kind_of(ext: &str) -> &'static str {
    match ext {
        "mp4" | "mkv" | "avi" | "mov" | "flv" | "webm" | "m3u8" | "ts" | "wmv" => "video",
        "mp3" | "flac" | "wav" | "aac" | "m4a" | "ogg" | "opus" => "audio",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "avif" => "image",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" => "archive",
        "pdf" | "epub" | "mobi" | "azw3" => "doc",
        "apk" | "exe" | "msi" | "dmg" | "deb" | "rpm" => "app",
        "srt" | "ass" | "vtt" | "json" | "txt" | "csv" => "text",
        _ => "other",
    }
}

/// 抓取页面里所有可下载链接（a[href] / video / audio / source），按扩展名过滤后去重返回
pub async fn scrape(client: &reqwest::Client, page: &str, filter: &str) -> Result<Vec<ScrapedItem>> {
    let url = page.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(anyhow!("请输入以 http(s):// 开头的页面地址"));
    }

    let resp = client
        .get(url)
        .header("Accept", "text/html,application/xhtml+xml")
        .send()
        .await?;

    if !resp.status().is_success() {
        return Err(anyhow!("页面返回 HTTP {}", resp.status().as_u16()));
    }

    let base = url::Url::parse(url)?;
    let html = resp.text().await?;
    if html.len() > 16 * 1024 * 1024 {
        return Err(anyhow!("页面体积过大，不适合抓取"));
    }

    let doc = Html::parse_document(&html);

    let exts: Vec<String> = filter
        .split(|c| c == ',' || c == ' ' || c == ';')
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let selectors = [
        "a[href]",
        "video[src]",
        "audio[src]",
        "source[src]",
        "img[src]",
    ];

    let mut out: Vec<ScrapedItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for sel_str in selectors {
        let sel = match Selector::parse(sel_str) {
            Ok(s) => s,
            Err(_) => continue,
        };
        for el in doc.select(&sel) {
            let raw = el
                .value()
                .attr("href")
                .or_else(|| el.value().attr("src"))
                .unwrap_or("");
            if raw.is_empty()
                || raw.starts_with('#')
                || raw.starts_with("javascript:")
                || raw.starts_with("mailto:")
                || raw.starts_with("data:")
            {
                continue;
            }
            let abs = match base.join(raw) {
                Ok(u) => u,
                Err(_) => continue,
            };
            if abs.scheme() != "http" && abs.scheme() != "https" {
                continue;
            }
            let full = abs.to_string();
            if !seen.insert(full.clone()) {
                continue;
            }

            let last = abs
                .path_segments()
                .and_then(|s| s.last())
                .map(|s| s.to_string())
                .unwrap_or_default();
            let name = percent_encoding::percent_decode_str(&last)
                .decode_utf8_lossy()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let ext = name
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .unwrap_or_default();

            if !exts.is_empty() && !exts.iter().any(|e| e == &ext) {
                continue;
            }
            // 过滤掉明显的页面链接（无扩展名又命中了文字链接）
            if ext.is_empty() && sel_str == "a[href]" {
                continue;
            }

            out.push(ScrapedItem {
                url: full,
                name,
                ext: ext.clone(),
                kind: kind_of(&ext).to_string(),
            });

            if out.len() >= 800 {
                return Ok(out);
            }
        }
    }

    Ok(out)
}