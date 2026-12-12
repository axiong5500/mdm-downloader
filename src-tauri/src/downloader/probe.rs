use anyhow::{anyhow, Result};

#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub total: u64,
    pub ranges: bool,
    pub filename: Option<String>,
    pub etag: Option<String>,
    pub content_type: Option<String>,
}

/// 轻量探测：用 `Range: bytes=0-0` 发一个 GET，只读响应头就丢弃连接。
/// - 返回 206 说明服务器支持分段（Range），总大小从 Content-Range 里取
/// - 返回 200 说明单流下载，总大小取 Content-Length
pub async fn probe(client: &reqwest::Client, url: &str, headers: &[(String, String)]) -> Result<Probe> {
    let mut req = client
        .get(url)
        .header(reqwest::header::RANGE, "bytes=0-0")
        .header(reqwest::header::ACCEPT, "*/*");

    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }

    let resp = req.send().await?;
    let status = resp.status();

    if status == reqwest::StatusCode::PROXY_AUTHENTICATION_REQUIRED {
        return Err(anyhow!("需要代理认证"));
    }
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(anyhow!("需要鉴权（{}），可在请求头里补 Cookie/Referer", status.as_u16()));
    }
    if !status.is_success() {
        return Err(anyhow!("服务器返回 HTTP {}", status.as_u16()));
    }

    let h = resp.headers().to_owned();

    let mut out = Probe::default();

    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        out.ranges = true;
        if let Some(cr) = h.get("content-range").and_then(|v| v.to_str().ok()) {
            if let Some(idx) = cr.rfind('/') {
                out.total = cr[idx + 1..].trim().parse::<u64>().unwrap_or(0);
            }
        }
    } else {
        out.total = h
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        out.ranges = h
            .get("accept-ranges")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.eq_ignore_ascii_case("bytes"))
            .unwrap_or(false);
    }

    // 有些服务端对 0-0 请求返回 200 但依然支持 Range，这里做一次保守校正：
    // 只要 Content-Length 大于实际请求的 1 字节，就认为它忽略了 Range，此时无法分段。
    if !out.ranges && out.total <= 1 {
        out.total = 0;
    }

    out.etag = h
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim_matches('"').to_string());

    out.content_type = h
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    if let Some(cd) = h
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
    {
        out.filename = parse_content_disposition(&cd);
    }

    Ok(out)
}

fn parse_content_disposition(cd: &str) -> Option<String> {
    // filename*=UTF-8''%E4%B8%AD%E6%96%87.zip
    if let Some(pos) = cd.to_ascii_lowercase().find("filename*=") {
        let rest = &cd[pos + "filename*=".len()..];
        let val = rest.split(';').next().unwrap_or(rest).trim().trim_matches('"');
        let val = match val.find("''") {
            Some(i) => &val[i + 2..],
            None => val,
        };
        let decoded = percent_encoding::percent_decode_str(val)
            .decode_utf8_lossy()
            .to_string();
        if !decoded.is_empty() {
            return Some(sanitize(&decoded));
        }
    }
    if let Some(pos) = cd.to_ascii_lowercase().find("filename=") {
        let rest = &cd[pos + "filename=".len()..];
        let val = rest.split(';').next().unwrap_or(rest).trim().trim_matches('"').trim();
        if !val.is_empty() {
            return Some(sanitize(val));
        }
    }
    None
}

/// 去掉文件名里的非法字符（Windows）
pub fn sanitize(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let cleaned: String = name
        .chars()
        .map(|c| if invalid.contains(&c) || (c as u32) < 32 { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "download.bin".to_string()
    } else if trimmed.chars().count() > 160 {
        trimmed.chars().take(160).collect()
    } else {
        trimmed
    }
}

/// 从 URL 里猜文件名
pub fn name_from_url(url: &str) -> String {
    if let Ok(u) = url::Url::parse(url) {
        let last = u
            .path_segments()
            .and_then(|s| s.last())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let last = percent_encoding::percent_decode_str(&last)
            .decode_utf8_lossy()
            .to_string();
        if !last.is_empty() && last.contains('.') {
            return sanitize(&last);
        }
        if !last.is_empty() {
            return sanitize(&last);
        }
        if let Some(host) = u.host_str() {
            return sanitize(host);
        }
    }
    "download.bin".to_string()
}