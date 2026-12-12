//! 极简 FTP 客户端（被动模式 PASV + REST 断点续传）。
//! 只依赖 std 的 TcpStream，避免为一条 FTP 链接引入整条 TLS 依赖链。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Result};

pub struct FtpTarget {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pass: String,
    pub path: String,
}

pub fn parse_url(url: &str) -> Result<FtpTarget> {
    let u = url::Url::parse(url)?;
    if u.scheme() != "ftp" {
        return Err(anyhow!("不是 ftp 链接"));
    }
    let host = u.host_str().ok_or_else(|| anyhow!("缺少主机名"))?.to_string();
    let user = if u.username().is_empty() { "anonymous".to_string() } else { u.username().to_string() };
    let pass = u.password().unwrap_or("anonymous@").to_string();
    let path = percent_encoding::percent_decode_str(u.path())
        .decode_utf8_lossy()
        .to_string();
    Ok(FtpTarget {
        host,
        port: u.port().unwrap_or(21),
        user,
        pass,
        path,
    })
}

struct Ctrl {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Ctrl {
    fn connect(host: &str, port: u16, timeout: Duration) -> Result<Self> {
        let addr = format!("{}:{}", host, port);
        let stream = TcpStream::connect(addr)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let reader = BufReader::new(stream.try_clone()?);
        Ok(Ctrl { stream, reader })
    }

    fn read_reply(&mut self) -> Result<(u16, String)> {
        let mut all = String::new();
        let mut code = 0u16;
        loop {
            let mut line = String::new();
            let n = self.reader.read_line(&mut line)?;
            if n == 0 {
                return Err(anyhow!("FTP 连接被关闭"));
            }
            all.push_str(&line);
            if code == 0 && line.len() >= 3 {
                code = line[..3].parse().unwrap_or(0);
            }
            // 多行响应：'123-xxx' 表示后面还有，'123 xxx' 表示结束
            let is_multiline_start = line.len() > 3 && line.as_bytes()[3] == b'-';
            if !is_multiline_start && line.len() >= 4 {
                break;
            }
        }
        Ok((code, all))
    }

    fn cmd(&mut self, c: &str) -> Result<(u16, String)> {
        self.stream.write_all(format!("{}\r\n", c).as_bytes())?;
        self.stream.flush()?;
        self.read_reply()
    }

    fn expect(&mut self, c: &str, codes: &[u16]) -> Result<String> {
        let (code, msg) = self.cmd(c)?;
        if !codes.contains(&code) {
            return Err(anyhow!("FTP 命令 {} 失败: {}", c, msg.trim()));
        }
        Ok(msg)
    }
}

/// 下载 FTP 文件到 `dest`，从 `offset` 字节开始（断点续传）。
/// 返回文件总大小（可能为 0，表示服务器未提供 SIZE）。
pub fn download(
    t: &FtpTarget,
    dest: &Path,
    offset: u64,
    timeout: Duration,
    on_size: impl Fn(u64),
    mut on_bytes: impl FnMut(u64) -> bool,
) -> Result<u64> {
    let mut ctrl = Ctrl::connect(&t.host, t.port, timeout)?;
    let (code, _) = ctrl.read_reply()?;
    if code != 220 {
        return Err(anyhow!("FTP 握手失败: {}", code));
    }

    ctrl.expect(&format!("USER {}", t.user), &[230, 331])?;
    // 230 表示匿名即可登录，无需 PASS
    let (c2, _) = ctrl.cmd(&format!("PASS {}", t.pass))?;
    if c2 != 230 && c2 != 202 {
        return Err(anyhow!("FTP 登录失败: {}", c2));
    }
    ctrl.expect("TYPE I", &[200])?;

    let total = match ctrl.cmd(&format!("SIZE {}", t.path)) {
        Ok((213, msg)) => msg
            .split_whitespace()
            .last()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0),
        _ => 0,
    };

    if total > 0 {
        on_size(total);
    }

    // PASV 拿数据端口
    let (pc, pmsg) = ctrl.cmd("PASV")?;
    if pc != 227 {
        return Err(anyhow!("服务器不支持 PASV 模式: {}", pc));
    }
    let data_addr = parse_pasv(&pmsg)?;
    let mut data = TcpStream::connect(&data_addr)?;
    data.set_read_timeout(Some(Duration::from_secs(60)))?;

    if offset > 0 {
        ctrl.expect(&format!("REST {}", offset), &[350])?;
    }

    let (rc, _rmsg) = ctrl.cmd(&format!("RETR {}", t.path))?;
    if rc != 125 && rc != 150 {
        return Err(anyhow!("RETR 失败: {}", rc));
    }

    let file = std::fs::OpenOptions::new().create(true).write(true).read(true).open(dest)?;
    let mut pos = offset;
    let mut buf = vec![0u8; 128 * 1024];

    loop {
        let n = match data.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(e.into()),
        };
        write_at(&file, &buf[..n], pos)?;
        pos += n as u64;
        if !on_bytes(n as u64) {
            break;
        }
    }

    drop(data);
    let _ = ctrl.cmd("QUIT");
    Ok(total)
}

fn parse_pasv(msg: &str) -> Result<String> {
    // 227 Entering Passive Mode (127,0,0,1,19,15).
    let start = msg.find('(').ok_or_else(|| anyhow!("PASV 响应异常"))?;
    let end = msg[start..].find(')').ok_or_else(|| anyhow!("PASV 响应异常"))? + start;
    let nums: Vec<u64> = msg[start + 1..end]
        .split(',')
        .filter_map(|s| s.trim().parse::<u64>().ok())
        .collect();
    if nums.len() < 6 {
        return Err(anyhow!("PASV 端口解析失败"));
    }
    let port = nums[4] * 256 + nums[5];
    Ok(format!("{}.{}.{}.{}:{}", nums[0], nums[1], nums[2], nums[3], port))
}

#[cfg(windows)]
pub fn write_at(file: &std::fs::File, buf: &[u8], offset: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut written = 0usize;
    while written < buf.len() {
        let n = file.seek_write(&buf[written..], offset + written as u64)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "写入 0 字节"));
        }
        written += n;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn write_at(file: &std::fs::File, buf: &[u8], offset: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    let mut written = 0usize;
    while written < buf.len() {
        let n = file.write_at(&buf[written..], offset + written as u64)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "写入 0 字节"));
        }
        written += n;
    }
    Ok(())
}