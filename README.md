# aw-watcher-herdr

[English](README.md) | [中文](README_ZH.md)

An [ActivityWatch](https://activitywatch.net/) watcher for [Herdr](https://herdr.dev/) (`herdr-app` + `herdr-core` / `hc`) written in Rust.

Because `herdr-app` exposes a static OS window title (`"Herdr"`), standard OS window watchers cannot tell which workspace, tab, or AI coding agent you are actually looking at, nor what background agents are doing. `aw-watcher-herdr` bridges `herdr-app` and ActivityWatch with two lightweight buckets.

## What It Tracks

`aw-watcher-herdr` polls `herdr-app status` and `herdr-app ls` and sends merged heartbeats to your local ActivityWatch server:

### 1. Focus Bucket — `aw-watcher-herdr-focus_<hostname>` (`herdr.focus`)

Recorded **only while `herdr-app` is the active OS window** (verified against `aw-watcher-window_<hostname>`, unless `--always-focus` is enabled).

| Field | Example | Description |
| :--- | :--- | :--- |
| `title` | `dotfiles / 1 · opencode (working)` | Human-readable summary shown in ActivityWatch Timeline |
| `space_id` / `space_name` | `sp1` / `dotfiles` | Focused Herdr space |
| `machine` | `local` / `gem` | Machine hosting the space (`local` for this host) |
| `folder` | `/home/user/dotfiles` | Space working directory |
| `tab_id` / `tab_name` | `tb1` / `1` | Focused tab |
| `settled` | `false` | Whether the tab is settled |
| `pane_id` / `pane_name` | `p1` / `""` | Focused pane |
| `terminal` | `t5z` | `herdr-core` terminal address |
| `app` | `opencode` / `codex` / `shell` | Agent or shell running in the pane |
| `status` | `working` / `blocked` / `done` / `idle` / `none` | Agent status at that moment |

### 2. Global State Bucket — `aw-watcher-herdr-state_<hostname>` (`herdr.state`)

Recorded **continuously while `herdr-app` is running**, even when you switch to another OS window (identical heartbeats are automatically merged by ActivityWatch).

| Field | Example | Description |
| :--- | :--- | :--- |
| `title` | `W:2 B:1 D:0 I:14` | Live concurrency summary |
| `working_count` | `2` | Agents currently working across all connected machines |
| `blocked_count` | `1` | Agents waiting for approval or user input |
| `done_count` | `0` | Agents finished while unfocused |
| `idle_count` | `14` | Idle agents |
| `agents` | `[{terminal, space_name, machine, tab_name, app, status}, ...]` | Deterministically sorted list of active (`working` / `blocked` / `done`) agents |

### Behavioral Patterns Enabled

Combining these two buckets with your OS window and web buckets lets you measure:

- **Time per workspace / agent session**
- **Waiting-on-`working` time** (staring at a running agent instead of switching cleanly)
- **Agent concurrency & overload threshold**
- **Takeover latency** (time between an agent entering `blocked`/`done` and you focusing it)
- **Wait-escape destinations** (where your attention goes when an agent starts working)
- **Compulsive polling** (brief `< 15s` check-ins on still-`working` agents)

## Requirements

- [ActivityWatch](https://activitywatch.net/) (`aw-server-rust` or `aw-server`)
- `herdr-app` running locally (and optionally `awatcher` / `aw-watcher-window` for OS focus filtering)

## Installation

### Nix Flake

```bash
nix run github:Lysanleo/aw-watcher-herdr -- --no-server
```

Or add it as a flake input:

```nix
{
  inputs.aw-watcher-herdr.url = "github:Lysanleo/aw-watcher-herdr";
}
```

### Cargo

```bash
cargo install --git https://github.com/Lysanleo/aw-watcher-herdr.git
```

### Prebuilt Releases

Download archives from the [GitHub Releases](https://github.com/Lysanleo/aw-watcher-herdr/releases) page.

## Usage

```bash
# Dry-run: print derived focus and state JSON without talking to ActivityWatch
aw-watcher-herdr --no-server

# Normal run against local ActivityWatch server
aw-watcher-herdr --host 127.0.0.1 --port 5600 --poll-time 2
```

### CLI Options

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--host <HOST>` | `127.0.0.1` | ActivityWatch server host |
| `--port <PORT>` | `5600` | ActivityWatch server port |
| `--poll-time <SECS>` | `2.0` | Polling interval in seconds |
| `--pulsetime <SECS>` | `poll_time * 2.5 + 1.0` | Heartbeat merge window in seconds |
| `--herdr-app <BIN>` | `herdr-app` | Path or binary name of `herdr-app` |
| `--window-bucket <ID>` | `aw-watcher-window_<hostname>` | Window watcher bucket used to check OS focus |
| `--window-app <NAME>` | `herdr-app` | Case-insensitive substring matched against window `app` |
| `--always-focus` | `false` | Send focus heartbeats without checking the OS window watcher |
| `--no-server` | `false` | Print JSON to stdout without connecting to ActivityWatch |

### Home Manager Example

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

### Custom Visualization

`visualization/index.html` is a zero-dependency ActivityWatch custom visualization showing Herdr focus time, waiting-on-`working` ratio, concurrency curve, takeover latency, brief polling count, and wait-escape destinations.

Add it to `aw-server-rust`'s `config.toml`:

```toml
[custom_static]
aw-watcher-herdr = "/path/to/aw-watcher-herdr/visualization"
```

Then in ActivityWatch WebUI: **Activity → Edit View → Add Visualization → Custom Visualization**, and enter `aw-watcher-herdr`.

## Development

This repository uses [devenv](https://devenv.sh/) + `direnv`:

```bash
direnv allow
# or enter manually:
devenv shell

# Run formatting, clippy, and unit tests
devenv test
```

You can also run checks with standard Nix or Cargo:

```bash
nix flake check
cargo test --locked
```

## License

MIT — see [LICENSE](LICENSE).
