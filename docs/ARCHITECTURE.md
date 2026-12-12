# 架构笔记

这份文档记录 MDM 的几个核心决定，以及为什么这么定。适合想照着改一份的人看。

## 1. 为什么是 Tauri 而不是 egui / slint

「玻璃质感」不是画四层半透明矩形就能骗过去的 —— 关键在**背后那层东西必须是实时模糊的真实桌面**。
纯 GPU 自绘（egui、slint、iced）里做模糊，要么自己写 shader 抓屏幕，要么放弃真正的背景取样；
WebView2 里一行 `backdrop-filter: blur(46px) saturate(190%)` 就是系统级的合成结果。

代价是打进去一个 WebView2 依赖（Win11 自带，Win10 需要装 Evergreen Runtime），换来的是：

- UI 代码 = 原生 HTML/CSS/JS，没有 npm、没有 bundler、没有 `node_modules`；
- Rust 侧只暴露十几个 `#[tauri::command]`，前后端边界干净；
- 单文件 exe 10.4 MB。

## 2. 分片模型

```
total = 48119238, segments = 8, chunk = total / 8
seg[i] = { start: i*chunk, end: (i==7 ? total-1 : (i+1)*chunk - 1), downloaded: 0 }
```

- `end` 是**包含式**的，`len = end - start + 1`，最后一段吃掉除法余数，不会漏字节；
- 每个分片对应一个 `tokio::spawn(seg_worker(ctx, i))`，互不共享可变状态，只共享
  `Arc<Prog>`（内部 `Mutex<Vec<Seg>>`）和一个 `Arc<File>`；
- 落盘用 `seek_write(buf, start + downloaded)`，**天然并发安全**：每个分片的写区间不重叠，
  不需要一把锁保护整个文件，也不需要合并临时文件。

代价是文件在下载中就是"稀疏"的 —— 没下到的区间是文件系统意义上的空洞。这没关系，
因为总长在探测阶段就 `set_len` 定好了，界面上的百分比按 `sum(downloaded)/total` 算。

## 3. 探测

```
GET <url>  Range: bytes=0-0
  → 206 + Content-Range: bytes 0-0/12345   ⇒ 多段模式，total=12345
  → 200（忽略 Range）/ 无 Accept-Ranges     ⇒ 单流模式
```

文件名优先级：`Content-Disposition: filename*=UTF-8''…` > `filename="…"` > URL 路径最后一段 >
`download`。重名时 `unique_path()` 追加 ` (1)`、` (2)`。

## 4. 状态机与调度

```
Queued ──scheduler 放行──▶ Probing ──▶ Downloading ──┬─▶ Completed
   ▲                          │                      ├─▶ Paused   (用户暂停)
   └──────── resume ──────────┴──────────────────────┴─▶ Error    (重试耗尽)
```

- `scheduler` 是一个常驻 async task，每 300 ms 扫一遍队列：统计 `Downloading` 数量，
  未达 `max_concurrent` 就把最早的 `Queued` 拉起来；
- `pause` 不是 `abort()`：置 `stopped` 标志，worker 在下一个 chunk 边界退出，
  退出前把 `downloaded` 写回 `Prog`，再落盘；
- `resume` 校验 `segs_valid()`（总长变了 / 分片越界就重建分片），然后从 `next_offset()` 续发；
- 进度推送：250 ms 一次全量快照 `emit("tasks", Vec<TaskView>)`，前端整表重绘（任务量小，
  比 diff 更省心）；速度用 EMA 平滑，避免数字乱跳。

## 5. 重试

每个分片自己有 `attempt` 计数：连接错误退避 `400ms × attempt`，最多 5 次；HTTP 非 2xx
最多 4 次；`416 Range Not Satisfiable` 直接视为该分片已完成（服务端认为越界）。
服务端在 `offset > 0` 时返回 `200` 说明它忽略了 Range —— 这是"续传不可用"的硬信号，
直接报错让上层回落到单流，而不是傻乎乎地把整个文件从头读一遍。

## 6. 浏览器接管

```
Chrome/Edge 扩展 (MV3)                    MDM (Rust)
  chrome.downloads.onDeterminingFilename
        │  取消浏览器下载
        └──▶ fetch http://127.0.0.1:17800/add?url=…&referer=…&name=…
                                              │
                                    bridge.rs (tiny_http)
                                              └──▶ Engine::add(source = browser)
```

- 服务只绑 `127.0.0.1`，带 `Access-Control-Allow-Origin: *`（扩展的 background 是独立 origin）；
- `referer` 会被塞进下载请求头 —— 不少站点靠它防盗链；
- `/ping` 返回 `{"app":"mdm","version":…}`，扩展用它判断"MDM 是否在跑"，没跑就不拦。

## 7. 透明窗口的两个坑

**坑一：窗口不显示。** `transparent: true` + `decorations: false` 的窗口在某些环境下创建后
不带 `WS_VISIBLE`，进程活着、任务管理器有它、就是看不见。修法：`setup` 里显式
`win.show()` + `win.set_focus()`。

**坑二：首帧丢玻璃层。** 透明窗口 + `backdrop-filter` 的首次合成，WebView2 会把带模糊的
图层整片丢弃 —— 截图里只剩背景渐变，卡片、侧栏、标题栏全不见；随手拖一下窗口尺寸全部回来。
`requestAnimationFrame` 重绘无效，必须让 DWM 重建合成层：启动后 700 ms 与 1600 ms
各做一次「尺寸 +1 px 再复原」的抖动。

## 8. 数据落盘

```
%APPDATA%\MDM\tasks.json     任务表（含每个分片的 start/end/downloaded）
%APPDATA%\MDM\settings.json  并发数、分片数、默认目录、限速、接管端口
```

写盘统一走 `tmp + rename`：先写 `tasks.json.tmp`，`fsync` 后原子替换。断电最多丢最后一次
进度，不会留下半个 JSON 把任务表整片读挂。

## 9. 前端

`ui/` 三个文件，无构建：

- `index.html` 结构：`.titlebar` / `.rail` / `.content` / `.statusbar`；
- `styles.css` 设计系统：`--glass-top/mid/bot`、`--blur`、`--radius-*`、`.blob` 光团、
  `.card` 玻璃层；
- `app.js` 只做三件事：`invoke` 调命令、监听 `tasks` 事件重绘、少量本地状态（当前筛选、搜索词）。

想在浏览器里直接看样式：打开 `ui/index.html`，会走内置 mock 数据（有假任务与假进度动画），
真机运行走真实 IPC —— 这个 mock 分支在正式 exe 里不会触发。