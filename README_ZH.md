# aw-watcher-herdr

[English](README.md) | [中文](README_ZH.md)

面向 [Herdr](https://herdr.dev/)（`herdr-app` + `herdr-core` / `hc`）的 [ActivityWatch](https://activitywatch.net/) 探针，使用 Rust 编写。

由于 `herdr-app` 的系统窗口标题固定为 `"Herdr"`，常规窗口探针无法分辨你当前停留在哪个 workspace、tab 或 AI Agent 上，也无法获知后台并发 Agent 的状态变化。`aw-watcher-herdr` 通过两个轻量 Bucket 补齐这一层的观测数据。

## 采集内容

`aw-watcher-herdr` 定期调用 `herdr-app status` 与 `herdr-app ls`，向本地 ActivityWatch 服务写入两个独立 Bucket：

### 1. 焦点桶 — `aw-watcher-herdr-focus_<hostname>`（`herdr.focus`）

**仅当 `herdr-app` 是当前聚焦的系统窗口时上报**（通过查询 `aw-watcher-window_<hostname>` 校验，除非显式传入 `--always-focus`），确保在 ActivityWatch Timeline 中反映的是真实停留时间。

| 字段 | 示例 | 说明 |
| :--- | :--- | :--- |
| `title` | `dotfiles / 1 · opencode (working)` | ActivityWatch Timeline 直接显示的可读摘要 |
| `space_id` / `space_name` | `sp1` / `dotfiles` | 当前聚焦的 workspace |
| `machine` | `local` / `gem` | 该 workspace 所在机器（本机为 `local`） |
| `folder` | `/home/user/dotfiles` | workspace 目录 |
| `tab_id` / `tab_name` | `tb1` / `1` | 当前聚焦的 tab |
| `settled` | `false` | 该 tab 是否已收纳（settled） |
| `pane_id` / `pane_name` | `p1` / `""` | 当前聚焦的 pane |
| `terminal` | `t5z` | `herdr-core` 终端地址 |
| `app` | `opencode` / `codex` / `shell` | 当前运行的 Agent 或 shell |
| `status` | `working` / `blocked` / `done` / `idle` / `none` | 当前 Agent 状态 |

### 2. 全局状态桶 — `aw-watcher-herdr-state_<hostname>`（`herdr.state`）

只要 `herdr-app` 在运行就**持续上报**（即使你切去浏览器或其他软件）；状态未变化时由 ActivityWatch 自动合并为单条事件，几乎不占存储空间。

| 字段 | 示例 | 说明 |
| :--- | :--- | :--- |
| `title` | `W:2 B:1 D:0 I:14` | 实时并发状态摘要 |
| `working_count` | `2` | 所有已连机器中正在运行的 Agent 数 |
| `blocked_count` | `1` | 正在等待审批或输入的 Agent 数 |
| `done_count` | `0` | 后台已完成、尚未查看的 Agent 数 |
| `idle_count` | `14` | 空闲 Agent 数 |
| `agents` | `[{terminal, space_name, machine, tab_name, app, status}, ...]` | 按确定顺序排列的活跃（`working` / `blocked` / `done`）Agent 列表 |

### 可支持的行为模式分析

将以上两个 Bucket 与现有的系统窗口、AFK、浏览器 Bucket 对齐后，可以量化：

- **单个 workspace / Agent session 的真实停留时长**
- **干等 `working` 时长**（停在正在运行的 Agent 上等待的时间）
- **多 Agent 并发数与过载拐点**
- **接管延迟**（后台 Agent 变为 `blocked`/`done` 到你切回去处理的耗时）
- **等待期逃逸去向**（Agent 开始 `working` 后你切去了哪里）
- **焦虑轮询频率**（短于 15 秒切入仍在 `working` 的 pane 又离开的次数）

## 依赖环境

- [ActivityWatch](https://activitywatch.net/)（`aw-server-rust` 或 `aw-server`）
- 本机运行的 `herdr-app`（建议同时运行 `awatcher` 或 `aw-watcher-window` 以启用窗口焦点校验）

## 安装

### Nix Flake

```bash
nix run github:Lysanleo/aw-watcher-herdr -- --no-server
```

或作为 flake input 引入：

```nix
{
  inputs.aw-watcher-herdr.url = "github:Lysanleo/aw-watcher-herdr";
}
```

### Cargo

```bash
cargo install --git https://github.com/Lysanleo/aw-watcher-herdr.git
```

### 预编译二进制

可在 [GitHub Releases](https://github.com/Lysanleo/aw-watcher-herdr/releases) 下载对应平台的压缩包。

## 使用方法

```bash
# 仅本地试运行，向 stdout 输出解析结果（不连接 ActivityWatch）
aw-watcher-herdr --no-server

# 连接本地 ActivityWatch 服务
aw-watcher-herdr --host 127.0.0.1 --port 5600 --poll-time 2
```

### 命令行参数

| 参数 | 默认值 | 说明 |
| :--- | :--- | :--- |
| `--host <HOST>` | `127.0.0.1` | ActivityWatch 服务地址 |
| `--port <PORT>` | `5600` | ActivityWatch 服务端口 |
| `--poll-time <SECS>` | `2.0` | 轮询间隔（秒） |
| `--pulsetime <SECS>` | `poll_time * 2.5 + 1.0` | 心跳合并窗口（秒） |
| `--herdr-app <BIN>` | `herdr-app` | `herdr-app` 可执行文件名或绝对路径 |
| `--window-bucket <ID>` | `aw-watcher-window_<hostname>` | 用于校验系统窗口焦点的 Bucket ID |
| `--window-app <NAME>` | `herdr-app` | 与窗口 `app` 字段匹配的忽略大小写子串 |
| `--always-focus` | `false` | 跳过系统窗口校验，始终上报焦点心跳 |
| `--no-server` | `false` | 仅打印 JSON，不连接 ActivityWatch |

### Home Manager 配置示例

```nix
services.activitywatch = {
  settings.custom_static = {
    aw-watcher-herdr = "${inputs.aw-watcher-herdr.packages.${pkgs.stdenv.hostPlatform.system}.default}/share/aw-watcher-herdr/visualization";
  };
  watchers.herdr = {
    package = inputs.aw-watcher-herdr.packages.${pkgs.stdenv.hostPlatform.system}.default;
    executable = "aw-watcher-herdr";
    extraOptions = [
      "--poll-time"
      "2"
    ];
  };
};
```

### 自定义视图（Custom Visualization）

`visualization/index.html` 是零外部依赖的 ActivityWatch 自定义可视化页面，展示 Herdr 停留时长、干等 `working` 占比、并发曲线、接管延迟、焦虑轮询次数与等待期逃逸去向。

在 `aw-server-rust` 的 `config.toml` 中挂载：

```toml
[custom_static]
aw-watcher-herdr = "/path/to/aw-watcher-herdr/visualization"
```

然后在 ActivityWatch 网页端：**Activity → Edit View → Add Visualization → Custom Visualization**，填入 `aw-watcher-herdr` 即可。

## 本地开发

本仓库使用 [devenv](https://devenv.sh/) + `direnv` 维护开发环境：

```bash
direnv allow
# 或手动进入：
devenv shell

# 运行格式检查、clippy 与单元测试
devenv test
```

也可以直接使用 Nix 或 Cargo 验证：

```bash
nix flake check
cargo test --locked
```

## 许可证

MIT — 详见 [LICENSE](LICENSE)。
