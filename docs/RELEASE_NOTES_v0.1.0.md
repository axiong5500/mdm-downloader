## MDM v0.1.0 — 第一个公开版本

Windows 10/11 x64 单文件，下载即用（依赖系统 WebView2，Win11 自带）。

### 下载引擎

- **多线程分片**：1–32 段并发，`Range: bytes=0-0` 探测总长，`seek_write` 直写文件偏移，零临时文件、零合并
- **断点续传**：分片级账本（`start / end / downloaded`），`tmp + rename` 原子落盘，进程被 kill 也能续
- **单流降级**：服务端不支持 Range 时自动回落，不报错不空转
- **队列调度**：全局并发上限 1–16，状态机 `Queued → Probing → Downloading → Paused / Completed / Error`
- **限速与速度估算**：全局 KB/s 按活动分片均摊，250 ms 采样 + EMA 平滑

### 功能

- **浏览器接管**：本地 HTTP 服务（`127.0.0.1:17800`）+ Chrome/Edge MV3 扩展
- **站点抓取**：静态 HTML 抽取 `a/video/audio/source/img`，勾选批量入队
- **FTP**：明文 PASV + REST 续传

### 界面

- iOS 27 Liquid Glass：46 px 磨砂 + 镜面高光 + `mask-composite` 液态反光描边
- 无边框透明窗口、全胶囊控件，125% 缩放下布局无错位
- 修复 WebView2 透明窗口 + `backdrop-filter` 首帧丢合成层的问题

### 实测

| 场景 | 结果 |
| --- | --- |
| 46 MB 安装包 / 8 分片 | 16.5 MB/s 聚合，字节数精确匹配 |
| 951 MB 大包 / 1.5 MB 处 kill | 八个分片各自续传，无重下无损坏 |
| 不支持 Range 的站点 | 自动降级单流 |

### 已知限制

- 仅 Windows x64；FTP 无 TLS；抓取不支持 JS 渲染页面；单流模式中断只能重下。

**完整校验值**

```
sha256: (见附件旁的 SHA256 文件)
```

MIT License。