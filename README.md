<div align="center">

# MDM

**Rust 内核 · 字节级分片 · iOS 27 Liquid Glass 皮肤的多线程下载器**

一个 10.4 MB 的单文件桌面应用：把大文件切成 N 段并发拉取、断了能接上、浏览器点下载自动接管，
界面是 2026 年最贵的那种玻璃 —— 不是贴图，是真实的 `backdrop-filter` 实时模糊合成。

[![Rust](https://img.shields.io/badge/Rust-2021%20edition-DEA584?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-2.13-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![Tokio](https://img.shields.io/badge/Tokio-1.x-7B68EE)](https://tokio.rs/)
[![Platform](https://img.shields.io/badge/Windows-10%2F11%20x64-0078D4?logo=windows&logoColor=white)](#)
[![Size](https://img.shields.io/badge/exe-10.4%20MB-success)](#)
[![License](https://img.shields.io/badge/License-MIT-yellow)](#license)

[功能](#核心能力) · [实测](#实测数据) · [架构](#架构) · [实现细节](#三个值得看的实现细节) · [构建](#快速开始) · [路线图](#roadmap)

</div>

![MDM 主界面](docs/img/hero.png)

---

## 为什么又造一个下载器

2026 年最统一的技术叙事，是**用 Rust 把高龄的 IO 密集组件重写一遍** —— 内存安全、零 GC 停顿、
无运行时、单文件分发。浏览器在换内核，数据库在换存储引擎，下载器这类"把字节从 A 搬到 B"的老家伙
其实最吃亏也最受益：瓶颈全在并发调度和磁盘写入，而这两件事恰好是 Rust + Tokio 最擅长的。

MDM 就是这个叙事的一个具体样本，且刻意把三件事做到"能看见"：

- **能并发**：一个文件切成 1–32 段，每段一条独立 TCP 连接，各自独立 `Range` 请求、独立重试、独立回写进度；
- **能续传**：不是"记一个字节数"，而是记**每个分片自己的** `start / end / downloaded`，崩溃、断电、拔网线都能原地接上；
- **能看**：界面不是 Win32 灰框，也不是"深色卡片堆"，而是 iOS 27 那套 **Liquid Glass** —— 磨砂、镜面高光、液态反光描边，全部由 CSS 合成层实时计算。

---

## 核心能力

| 能力 | 技术颗粒度 |
| --- | --- |
| **多线程分片** | `GET + Range: bytes=0-0` 探测 `Content-Range` 拿总长；切成 1–32 段，每段一个 Tokio task、一条独立连接，用 Windows `seek_write`（`WriteFile` + offset）**直接写到文件对应偏移**，全程不产生分片临时文件、不需要合并 |
| **断点续传** | 分片账本 `Seg{start,end,downloaded}` 落盘（包含式 `end`，`len = end - start + 1`），`tmp + rename` 原子写，进程被 kill 也不写坏；恢复时从 `start + downloaded` 续发 `Range` |
| **队列调度** | 全局并发上限 1–16，`Queued → Probing → Downloading → Paused / Completed / Error` 状态机，排队任务在前一个完成/失败的同一 tick 自动补位 |
| **浏览器接管** | 内置 `tiny_http` 本地服务（默认 `127.0.0.1:17800`），`GET /ping`、`GET /add?url=`；配套 Chrome/Edge MV3 扩展，浏览器发起的下载在 `onDeterminingFilename` 阶段被劫持转交 |
| **站点抓取** | `scraper` 解析 HTML，抽 `a / video / audio / source / img` 的 `href/src`，按扩展名与大小过滤，勾选批量入队（`add_batch`） |
| **FTP** | 自研轻量 PASV 客户端（`SIZE / REST / RETR`），不拖入 TLS 依赖链，续传走 REST 偏移 |
| **限速** | 全局 KB/s 上限按"当前活动分片数"均摊到每个连接，暂停中的分片不占额度 |
| **速度 / ETA** | 250 ms 采样一次全量快照，EMA 平滑后推给前端；前端事件驱动重绘，不做轮询 |
| **单流降级** | 服务端不支持 Range（返回 200 / 无 `Accept-Ranges`）时自动降为单连接，不报错不空转 |
| **零依赖前端** | 原生 HTML/CSS/JS，无 npm、无打包器、无 `node_modules`；`frontendDist` 直接指向 `ui/` |

---

## 实测数据

同一台机器、同一网络（深圳 → 清华 TUNA 镜像）：

| 场景 | 结果 |
| --- | --- |
| 46 MB 安装包，8 分片 | **16.5 MB/s** 聚合吞吐，8 段并行，字节数精确匹配 `48119238` |
| 951 MB 大包，跑到 1.5 MB 时强制 `kill` | 重启后各分片从自己的偏移续传，**无重下、无损坏**，一路跑到 24 MB 后手动停 |
| 不支持 Range 的站点 | 自动降级单流，不卡死 |
| 浏览器接管 | 扩展拦下下载 → `POST /add` → 队列里出现 `source: browser` 任务 |
| 冷启动 | 空队列到可交互 < 1 s，常驻内存 ≈ 一个浏览器的零头（10.4 MB 单文件，无运行时） |

> 说明：吞吐取决于源站带宽与延迟，分段数量不是越多越好 —— 单连接被限速在 2 MB/s 的站，切 32 段确实能逼近总带宽；但延迟高的站切太碎反而被握手开销吃掉，MDM 的默认 8 段是折中值。

---

## 架构

```mermaid
flowchart LR
    subgraph UI["WebView2 · 原生 HTML/CSS/JS"]
        A1["任务列表<br/>250ms 事件流"]
        A2["Liquid Glass<br/>backdrop-filter 合成层"]
    end

    subgraph CORE["Rust · Tauri 2 · Tokio"]
        B1["commands.rs<br/>IPC 命令面"]
        B2["Scheduler<br/>并发闸门 + 状态机"]
        B3["Seg Engine<br/>tokio::spawn × N"]
        B4["Probe<br/>Range: bytes=0-0"]
        B5["Store<br/>tasks.json 原子写"]
        B6["Bridge<br/>127.0.0.1:17800"]
        B7["Scraper<br/>HTML → 候选链接"]
    end

    EXT["Chrome / Edge<br/>MV3 扩展"] -->|"GET /add"| B6
    A1 <-->|"invoke / emit"| B1
    B1 --> B2 --> B3
    B3 --> B4
    B3 --> B5
    B1 --> B7
    B6 --> B2
    B3 -->|"seek_write(offset)"| FILE[("目标文件<br/>无临时分片")]
```

目录结构：

```
mdm/
├─ src-tauri/src/
│  ├─ main.rs            进程入口
│  ├─ lib.rs             Tauri 装配 / 调度循环 / 首帧合成层修复
│  ├─ commands.rs        前端 IPC 命令（增删改查、抓取、设置）
│  ├─ models.rs          Task / Seg / TaskView
│  ├─ store.rs           任务表原子落盘
│  ├─ settings.rs        配置持久化
│  ├─ scrape.rs          页面链接抽取
│  ├─ bridge.rs          浏览器接管 HTTP 服务
│  └─ downloader/
│     ├─ mod.rs          分片引擎 + 调度器 + 进度汇总
│     ├─ probe.rs        探测长度 / Range 支持 / 文件名
│     └─ ftp.rs          FTP PASV 客户端
├─ ui/                   index.html · styles.css · app.js
├─ extension/            Chrome / Edge MV3 扩展
└─ docs/                 架构笔记与截图
```

---

## 三个值得看的实现细节

### 1. 分片不是"切完再拼"，是"各写各的偏移"

大部分玩具下载器的做法是：下 `part1`、`part2`……最后 `cat` 起来。代价是 2 倍磁盘写入 + 一次合并等待。
MDM 走的是另一条路 —— 每个分片拿着自己的 `start` 偏移，用平台原生的定位写入直接落盘：

```rust
// Windows: std::os::windows::fs::FileExt::seek_write
let f = file.try_clone()?;
f.seek_write(&buf, abs_offset)?;   // abs_offset = seg.start + seg.downloaded
```

于是"下载完成"就等于"文件已经在那儿了"，不需要合并、不需要额外空间、中途暂停也不留垃圾。

### 2. 断点续传的账本，精确到分片

落盘的 `tasks.json` 里每个任务带一组分片记录：

```json
{ "start": 12582912, "end": 18874367, "downloaded": 4194304 }
```

- `end` 是**包含式**的（`len = end - start + 1`），避免"少一个字节"的经典 off-by-one；
- 暂停 = 让 worker 在下一个 chunk 边界优雅退出并回写 `downloaded`，不是 `abort()` 硬砍；
- 恢复 = 直接 `Range: bytes={start+downloaded}-{end}`，服务端只发剩下的部分；
- 写文件用 `tasks.json.tmp` → `rename` 原子替换，**哪怕在写盘瞬间断电**也不会留下半个 JSON。

实测把 951 MB 的任务在 1.5 MB 处 `kill` 掉，重启后八个分片各自从自己的偏移接着跑，字节数对得上。

### 3. Liquid Glass 为什么在透明窗口上会"首帧丢图层"

这一段是踩出来的，值得单独写：

- 皮肤不是图片，是三层真实合成：`backdrop-filter: blur(46px) saturate(190%)` 磨砂 + 顶部 `radial-gradient` 镜面高光 + `mask-composite: exclude` 抠出来的 1 px 液态反光描边。
- 窗口是 `decorations: false` + `transparent: true`，也就是 DWM 的分层窗口。**WebView2 在这里有个坑**：透明窗口 + `backdrop-filter` 的首次合成，玻璃图层会被整片丢弃 —— 屏幕上只剩背景渐变，卡片、侧栏、标题栏全不见；随手拖一下窗口尺寸，全部回来。
- 修复方式不是加 `requestAnimationFrame` 重绘（没用），而是在 Rust 侧起一个线程，在 700 ms 与 1600 ms 各做一次"尺寸 +1 px 再复原"的抖动，强制 DWM 重建合成层：

```rust
for delay in [700u64, 1600] {
    std::thread::sleep(Duration::from_millis(delay));
    let sz = win.inner_size()?;
    win.set_size(PhysicalSize::new(sz.width + 1, sz.height + 1))?;
    std::thread::sleep(Duration::from_millis(90));
    win.set_size(PhysicalSize::new(sz.width, sz.height))?;
}
```

顺手还修了另一个：`transparent: true` 的窗口在某些环境下创建时不带 `WS_VISIBLE`，表现是"进程活着、任务管理器有它、就是看不见窗口" —— `setup` 里显式 `show()` + `set_focus()` 解决。

### 4. 皮肤本身

| 层 | 做法 |
| --- | --- |
| 底 | `linear-gradient(165deg, #cfe1ff, #ded5ff 44%, #ffdced)` + 4 个 88 px 模糊彩色光团缓慢漂移 + 噪点 overlay + 弱暗角 |
| 玻璃 | 上层白 .52 / 中层 .26 / 下层 .38 的三段渐变 + 46 px 模糊 + 190% 饱和 |
| 描边 | 1 px 渐变边框，用 `mask-composite: exclude` 只留边线，模拟玻璃边缘的折射高光 |
| 控件 | 全胶囊：分段控件、按钮、搜索框、iOS 绿开关、白圆点滑块 |
| 排版 | SF Pro Display → Segoe UI Variable → 苹方 字体栈，负字距，数字等宽 |
| 动效 | 进度条 3 s 流光扫过，分片条 4 px 圆头，状态切换只动 `transform / opacity` |

---

## 截图

| 设置页 | 新建下载 |
| --- | --- |
| ![设置](docs/img/settings.png) | ![新建下载](docs/img/modal.png) |

空队列（125% 缩放下布局无错位）：

![空队列](docs/img/empty.png)

---

## 浏览器接管

1. 启动 MDM，设置页确认「启用本地接管服务」为开（默认 `17800`）。
2. Chrome / Edge 打开 `chrome://extensions` → 开发者模式 → 「加载已解压的扩展程序」→ 选 `extension/`。
3. 之后浏览器里的下载会被扩展拦下转进 MDM；也可以在链接上右键「用 MDM 下载此链接」。

不想装扩展，一行命令推任务：

```powershell
curl "http://127.0.0.1:17800/add?url=https%3A%2F%2Fexample.com%2Fbig.zip"
curl "http://127.0.0.1:17800/ping"   # {"app":"mdm","version":"0.1.0"}
```

---

## 快速开始

**运行**：双击 `mdm.exe`（Windows 10/11 x64，依赖系统 WebView2，Win11 自带）。

**从源码构建**：需要 Rust 1.77+ 与一个 C 链接器。

```powershell
cd src-tauri
cargo build --release      # 产出 target/release/mdm.exe
cargo run --release        # 直接跑起来
```

Windows 上有两条工具链可选：

- **MSVC**（推荐）：装 Visual Studio Build Tools 的「使用 C++ 的桌面开发」，`rustup default stable-x86_64-pc-windows-msvc`。
- **GNU**：`rustup toolchain install stable-x86_64-pc-windows-gnu` + MSYS2 的 `mingw-w64-x86_64-gcc`，并把 `C:\msys64\mingw64\bin` 放进 `PATH`。本项目的产物就是用这条链编的（省掉了几个 GB 的 MSVC）。

> 前端零构建：改完 `ui/` 里的文件重新 `cargo build` 即可，没有 `npm install` 这一步。

---

## Roadmap

- [ ] 深色 Liquid Glass（系统色反转 + 烟灰磨砂）
- [ ] 多语言（中 / 英）
- [ ] 计划任务与时段限速（夜间满速、白天限流）
- [ ] 视频站点嗅探（HLS / DASH 分片合并）
- [ ] FTPS（显式 / 隐式 TLS）
- [ ] macOS / Linux 构建（Tauri 侧代码已基本与平台无关，只差 `seek_write` 的 Unix 分支）

---

## 已知限制

- FTP 只支持明文 PASV，没有 FTPS。
- 单流模式（服务端不支持 Range）中断后只能从头重下。
- 接管服务只监听 `127.0.0.1`，不对局域网开放。
- 抓取只解析静态 HTML，JS 动态渲染的页面需要先拿到真实链接再粘进来。
- 图标还是第一版蓝色下载箭头，没跟上 Liquid Glass 的视觉语言。

---

## License

MIT © 2026 MDM contributors

> MDM 是一个通用的 HTTP/FTP 下载工具，请只用于你有权下载的内容，遵守目标站点的服务条款与当地法律。