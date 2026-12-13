use std::process::Command;
use std::thread;
use std::time::Duration;

use aw_client_rust::blocking::AwClient;
use aw_models::Event;
use chrono::{DateTime, TimeDelta, Utc};
use clap::Parser;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const CLIENT_NAME: &str = "aw-watcher-herdr";
const FOCUS_BUCKET_TYPE: &str = "herdr.focus";
const STATE_BUCKET_TYPE: &str = "herdr.state";

#[derive(Debug, Parser)]
#[command(name = CLIENT_NAME, version, about)]
struct Args {
    /// ActivityWatch server host.
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// ActivityWatch server port.
    #[arg(long, default_value_t = 5600)]
    port: u16,

    /// Polling interval in seconds.
    #[arg(long, default_value_t = 2.0)]
    poll_time: f64,

    /// Heartbeat merge pulsetime in seconds (defaults to poll_time * 2.5 + 1.0).
    #[arg(long)]
    pulsetime: Option<f64>,

    /// Path or executable name for `herdr-app`.
    #[arg(long, default_value = "herdr-app")]
    herdr_app: String,

    /// Path or executable name for `herdr-core` (`hc`), used to fetch live session titles.
    #[arg(long, default_value = "herdr-core")]
    herdr_core: String,

    /// Window watcher bucket ID used to verify that Herdr is the active OS window.
    #[arg(long)]
    window_bucket: Option<String>,

    /// Substring matched case-insensitively against the window watcher's `app` field.
    #[arg(long, default_value = "herdr-app")]
    window_app: String,

    /// Always send focus heartbeats without checking the OS window watcher bucket.
    #[arg(long)]
    always_focus: bool,

    /// Print derived focus and state payloads to stdout without connecting to ActivityWatch.
    #[arg(long)]
    no_server: bool,
}

#[derive(Debug, Deserialize)]
struct HerdrStatus {
    space: Option<String>,
    tab: Option<String>,
    focused_pane: Option<String>,
    agent: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HerdrLs {
    #[serde(default)]
    spaces: Vec<HerdrSpace>,
}

#[derive(Debug, Deserialize)]
struct HerdrSpace {
    id: String,
    name: String,
    #[serde(default)]
    folder: String,
    machine: Option<String>,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    tabs: Vec<HerdrTab>,
}

#[derive(Debug, Deserialize)]
struct HerdrTab {
    id: String,
    name: String,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    settled: bool,
    #[serde(default)]
    terminals: Vec<HerdrTerminal>,
}

#[derive(Debug, Deserialize)]
struct HerdrTerminal {
    terminal: String,
    pane: Option<String>,
    status: Option<String>,
    app: Option<String>,
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HerdrCoreTerminalInfo {
    title: Option<String>,
    status: Option<HerdrCoreStatus>,
}

#[derive(Debug, Deserialize)]
struct HerdrCoreStatus {
    title: Option<String>,
}

fn fetch_session_title(herdr_core: &str, terminal: &str) -> String {
    if terminal.is_empty() {
        return String::new();
    }
    let Ok(output) = Command::new(herdr_core)
        .args(["get", terminal, "--json"])
        .output()
    else {
        return String::new();
    };
    if !output.status.success() {
        return String::new();
    }
    let Ok(info) = serde_json::from_slice::<HerdrCoreTerminalInfo>(&output.stdout) else {
        return String::new();
    };
    info.status
        .and_then(|s| s.title)
        .filter(|s| !s.trim().is_empty())
        .or(info.title)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct ActiveAgentSummary {
    terminal: String,
    space_name: String,
    machine: String,
    tab_name: String,
    app: String,
    status: String,
}

fn run_herdr_json<T: for<'de> Deserialize<'de>>(
    herdr_app: &str,
    subcommand: &str,
) -> Result<T, String> {
    let output = Command::new(herdr_app)
        .arg(subcommand)
        .output()
        .map_err(|err| format!("failed to run `{herdr_app} {subcommand}`: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "`{herdr_app} {subcommand}` exited with {}: {}",
            output.status,
            stderr.trim()
        ));
    }

    serde_json::from_slice(&output.stdout)
        .map_err(|err| format!("failed to parse `{herdr_app} {subcommand}` JSON: {err}"))
}

fn build_focus_data(
    status: &HerdrStatus,
    ls: &HerdrLs,
    session_title: &str,
) -> Option<Map<String, Value>> {
    let space = status
        .space
        .as_deref()
        .and_then(|id| ls.spaces.iter().find(|sp| sp.id == id))
        .or_else(|| ls.spaces.iter().find(|sp| sp.active))?;

    let tab = status
        .tab
        .as_deref()
        .and_then(|id| space.tabs.iter().find(|tb| tb.id == id))
        .or_else(|| space.tabs.iter().find(|tb| tb.active));

    let terminal = tab.and_then(|tb| {
        status
            .focused_pane
            .as_deref()
            .and_then(|pane_id| {
                tb.terminals
                    .iter()
                    .find(|tm| tm.pane.as_deref() == Some(pane_id))
            })
            .or_else(|| {
                status
                    .agent
                    .as_deref()
                    .and_then(|addr| tb.terminals.iter().find(|tm| tm.terminal == addr))
            })
            .or_else(|| tb.terminals.first())
    });

    let machine = space.machine.as_deref().unwrap_or("local");
    let tab_id = tab.map(|tb| tb.id.as_str()).unwrap_or("");
    let tab_name = tab.map(|tb| tb.name.as_str()).unwrap_or("");
    let settled = tab.map(|tb| tb.settled).unwrap_or(false);

    let pane_id = terminal
        .and_then(|tm| tm.pane.as_deref())
        .or(status.focused_pane.as_deref())
        .unwrap_or("");
    let terminal_addr = terminal
        .map(|tm| tm.terminal.as_str())
        .or(status.agent.as_deref())
        .unwrap_or("");
    let app = terminal.and_then(|tm| tm.app.as_deref()).unwrap_or("shell");
    let agent_status = terminal
        .and_then(|tm| tm.status.as_deref())
        .unwrap_or("none");
    let pane_name = terminal.and_then(|tm| tm.name.as_deref()).unwrap_or("");

    let title = if agent_status == "none" {
        format!("{} / {} · {}", space.name, tab_name, app)
    } else {
        format!("{} / {} · {} ({})", space.name, tab_name, app, agent_status)
    };

    let mut data = Map::new();
    data.insert("title".to_string(), json!(title));
    data.insert("space_id".to_string(), json!(space.id));
    data.insert("space_name".to_string(), json!(space.name));
    data.insert("machine".to_string(), json!(machine));
    data.insert("folder".to_string(), json!(space.folder));
    data.insert("tab_id".to_string(), json!(tab_id));
    data.insert("tab_name".to_string(), json!(tab_name));
    data.insert("settled".to_string(), json!(settled));
    data.insert("pane_id".to_string(), json!(pane_id));
    data.insert("pane_name".to_string(), json!(pane_name));
    data.insert("terminal".to_string(), json!(terminal_addr));
    data.insert("app".to_string(), json!(app));
    data.insert("status".to_string(), json!(agent_status));
    data.insert("session_title".to_string(), json!(session_title));
    Some(data)
}

fn build_state_data(ls: &HerdrLs) -> Map<String, Value> {
    let mut working_count: u64 = 0;
    let mut blocked_count: u64 = 0;
    let mut done_count: u64 = 0;
    let mut idle_count: u64 = 0;
    let mut active_agents: Vec<ActiveAgentSummary> = Vec::new();

    for space in &ls.spaces {
        let machine = space.machine.as_deref().unwrap_or("local");
        for tab in &space.tabs {
            for tm in &tab.terminals {
                let Some(st) = tm.status.as_deref() else {
                    continue;
                };
                match st {
                    "working" => working_count += 1,
                    "blocked" => blocked_count += 1,
                    "done" => done_count += 1,
                    "idle" => idle_count += 1,
                    _ => {}
                }
                if matches!(st, "working" | "blocked" | "done") {
                    active_agents.push(ActiveAgentSummary {
                        terminal: tm.terminal.clone(),
                        space_name: space.name.clone(),
                        machine: machine.to_string(),
                        tab_name: tab.name.clone(),
                        app: tm.app.clone().unwrap_or_else(|| "agent".to_string()),
                        status: st.to_string(),
                    });
                }
            }
        }
    }

    // Deterministic ordering ensures ActivityWatch merges identical heartbeats cleanly.
    active_agents.sort_by(|a, b| {
        (
            &a.machine,
            &a.space_name,
            &a.tab_name,
            &a.terminal,
            &a.status,
        )
            .cmp(&(
                &b.machine,
                &b.space_name,
                &b.tab_name,
                &b.terminal,
                &b.status,
            ))
    });

    let title = format!("W:{working_count} B:{blocked_count} D:{done_count} I:{idle_count}");
    let mut data = Map::new();
    data.insert("title".to_string(), json!(title));
    data.insert("working_count".to_string(), json!(working_count));
    data.insert("blocked_count".to_string(), json!(blocked_count));
    data.insert("done_count".to_string(), json!(done_count));
    data.insert("idle_count".to_string(), json!(idle_count));
    data.insert(
        "agents".to_string(),
        serde_json::to_value(&active_agents).unwrap_or_else(|_| json!([])),
    );
    data
}

fn is_window_event_matching(
    event: &Event,
    window_app: &str,
    now: DateTime<Utc>,
    max_staleness: TimeDelta,
) -> bool {
    let Some(app) = event.data.get("app").and_then(Value::as_str) else {
        return false;
    };
    if !app.to_lowercase().contains(&window_app.to_lowercase()) {
        return false;
    }
    let event_end = event.timestamp + event.duration;
    now - event_end <= max_staleness
}

fn is_herdr_window_focused(
    client: &AwClient,
    window_bucket: &str,
    window_app: &str,
    max_staleness: TimeDelta,
) -> bool {
    let Ok(events) = client.get_events(window_bucket, None, None, Some(1)) else {
        return false;
    };
    let Some(latest) = events.first() else {
        return false;
    };
    is_window_event_matching(latest, window_app, Utc::now(), max_staleness)
}

fn make_event(data: Map<String, Value>) -> Event {
    Event {
        id: None,
        timestamp: Utc::now(),
        duration: TimeDelta::zero(),
        data,
    }
}

fn main() {
    let args = Args::parse();
    let poll_time = args.poll_time.max(0.5);
    let pulsetime = args.pulsetime.unwrap_or(poll_time * 2.5 + 1.0);
    let poll_duration = Duration::from_secs_f64(poll_time);
    let max_staleness = TimeDelta::milliseconds(((poll_time * 3.0).max(10.0) * 1000.0) as i64);

    if args.no_server {
        loop {
            match (
                run_herdr_json::<HerdrStatus>(&args.herdr_app, "status"),
                run_herdr_json::<HerdrLs>(&args.herdr_app, "ls"),
            ) {
                (Ok(status), Ok(ls)) => {
                    let preview_focus = build_focus_data(&status, &ls, "");
                    let term = preview_focus
                        .as_ref()
                        .and_then(|f| f.get("terminal"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let session_title = fetch_session_title(&args.herdr_core, term);
                    let focus = build_focus_data(&status, &ls, &session_title);
                    let state = build_state_data(&ls);
                    println!(
                        "{}",
                        serde_json::to_string(&json!({ "focus": focus, "state": state }))
                            .unwrap_or_default()
                    );
                }
                (Err(err), _) | (_, Err(err)) => {
                    eprintln!("[{CLIENT_NAME}] herdr-app unavailable: {err}");
                }
            }
            thread::sleep(poll_duration);
        }
    }

    let client = AwClient::new(&args.host, args.port, CLIENT_NAME)
        .unwrap_or_else(|err| panic!("failed to initialize AwClient: {err}"));

    if let Err(err) = client.wait_for_start() {
        eprintln!("[{CLIENT_NAME}] ActivityWatch server did not respond: {err}");
        std::process::exit(1);
    }

    let focus_bucket = format!("aw-watcher-herdr-focus_{}", client.hostname);
    let state_bucket = format!("aw-watcher-herdr-state_{}", client.hostname);
    let window_bucket = args
        .window_bucket
        .unwrap_or_else(|| format!("aw-watcher-window_{}", client.hostname));

    if let Err(err) = client.create_bucket_simple(&focus_bucket, FOCUS_BUCKET_TYPE) {
        eprintln!("[{CLIENT_NAME}] failed to create bucket {focus_bucket}: {err}");
        std::process::exit(1);
    }
    if let Err(err) = client.create_bucket_simple(&state_bucket, STATE_BUCKET_TYPE) {
        eprintln!("[{CLIENT_NAME}] failed to create bucket {state_bucket}: {err}");
        std::process::exit(1);
    }

    let mut herdr_available = true;
    loop {
        match (
            run_herdr_json::<HerdrStatus>(&args.herdr_app, "status"),
            run_herdr_json::<HerdrLs>(&args.herdr_app, "ls"),
        ) {
            (Ok(status), Ok(ls)) => {
                if !herdr_available {
                    eprintln!("[{CLIENT_NAME}] reconnected to herdr-app");
                    herdr_available = true;
                }

                let state_event = make_event(build_state_data(&ls));
                if let Err(err) = client.heartbeat(&state_bucket, &state_event, pulsetime) {
                    eprintln!("[{CLIENT_NAME}] failed to send state heartbeat: {err}");
                }

                let should_send_focus = args.always_focus
                    || is_herdr_window_focused(
                        &client,
                        &window_bucket,
                        &args.window_app,
                        max_staleness,
                    );

                if should_send_focus {
                    if let Some(preview) = build_focus_data(&status, &ls, "") {
                        let term = preview
                            .get("terminal")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let session_title = fetch_session_title(&args.herdr_core, term);
                        if let Some(focus_data) = build_focus_data(&status, &ls, &session_title) {
                            let focus_event = make_event(focus_data);
                            if let Err(err) =
                                client.heartbeat(&focus_bucket, &focus_event, pulsetime)
                            {
                                eprintln!("[{CLIENT_NAME}] failed to send focus heartbeat: {err}");
                            }
                        }
                    }
                }
            }
            (Err(err), _) | (_, Err(err)) => {
                if herdr_available {
                    eprintln!("[{CLIENT_NAME}] herdr-app unavailable (will retry): {err}");
                    herdr_available = false;
                }
            }
        }
        thread::sleep(poll_duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ls() -> HerdrLs {
        serde_json::from_value(json!({
            "spaces": [
                {
                    "id": "sp1",
                    "name": "dotfiles",
                    "folder": "/home/lyus/configs/dotfiles",
                    "machine": null,
                    "active": true,
                    "tabs": [
                        {
                            "id": "tb1",
                            "name": "1",
                            "active": true,
                            "settled": false,
                            "terminals": [
                                {
                                    "terminal": "t3t",
                                    "pane": "p1",
                                    "status": "working",
                                    "app": "opencode",
                                    "name": null
                                },
                                {
                                    "terminal": "t4t",
                                    "pane": "p2",
                                    "status": null,
                                    "app": null,
                                    "name": "shell"
                                }
                            ]
                        }
                    ]
                },
                {
                    "id": "gem/sp2",
                    "name": "Cerebrum Extra",
                    "folder": "/home/lyus/NOTE",
                    "machine": "gem",
                    "active": false,
                    "tabs": [
                        {
                            "id": "gem/tb2",
                            "name": "2",
                            "active": true,
                            "settled": true,
                            "terminals": [
                                {
                                    "terminal": "gem/t9",
                                    "pane": "gem/p9",
                                    "status": "blocked",
                                    "app": "codex",
                                    "name": null
                                },
                                {
                                    "terminal": "gem/t10",
                                    "pane": "gem/p10",
                                    "status": "idle",
                                    "app": "opencode",
                                    "name": null
                                }
                            ]
                        }
                    ]
                }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn builds_focus_data_from_focused_pane() {
        let ls = sample_ls();
        let status = HerdrStatus {
            space: Some("sp1".to_string()),
            tab: Some("tb1".to_string()),
            focused_pane: Some("p1".to_string()),
            agent: Some("t3t".to_string()),
        };

        let data = build_focus_data(&status, &ls, "Fix aw-sync packaging").expect("focus data");
        assert_eq!(data["title"], json!("dotfiles / 1 · opencode (working)"));
        assert_eq!(data["space_name"], json!("dotfiles"));
        assert_eq!(data["machine"], json!("local"));
        assert_eq!(data["terminal"], json!("t3t"));
        assert_eq!(data["status"], json!("working"));
        assert_eq!(data["session_title"], json!("Fix aw-sync packaging"));
    }

    #[test]
    fn builds_focus_data_for_plain_shell_pane() {
        let ls = sample_ls();
        let status = HerdrStatus {
            space: Some("sp1".to_string()),
            tab: Some("tb1".to_string()),
            focused_pane: Some("p2".to_string()),
            agent: None,
        };

        let data = build_focus_data(&status, &ls, "").expect("focus data");
        assert_eq!(data["title"], json!("dotfiles / 1 · shell"));
        assert_eq!(data["app"], json!("shell"));
        assert_eq!(data["status"], json!("none"));
    }

    #[test]
    fn builds_deterministic_state_summary() {
        let ls = sample_ls();
        let data = build_state_data(&ls);

        assert_eq!(data["title"], json!("W:1 B:1 D:0 I:1"));
        assert_eq!(data["working_count"], json!(1));
        assert_eq!(data["blocked_count"], json!(1));
        assert_eq!(data["done_count"], json!(0));
        assert_eq!(data["idle_count"], json!(1));

        let agents = data["agents"].as_array().expect("agents array");
        assert_eq!(agents.len(), 2);
        // Sorted by machine ("gem" < "local")
        assert_eq!(agents[0]["machine"], json!("gem"));
        assert_eq!(agents[0]["terminal"], json!("gem/t9"));
        assert_eq!(agents[1]["machine"], json!("local"));
        assert_eq!(agents[1]["terminal"], json!("t3t"));
    }

    #[test]
    fn matches_fresh_herdr_window_event() {
        let now = Utc::now();
        let mut data = Map::new();
        data.insert("app".to_string(), json!("herdr-app"));
        let fresh = Event {
            id: None,
            timestamp: now - TimeDelta::seconds(5),
            duration: TimeDelta::seconds(4),
            data: data.clone(),
        };
        assert!(is_window_event_matching(
            &fresh,
            "herdr-app",
            now,
            TimeDelta::seconds(10)
        ));

        let stale = Event {
            id: None,
            timestamp: now - TimeDelta::seconds(30),
            duration: TimeDelta::seconds(5),
            data,
        };
        assert!(!is_window_event_matching(
            &stale,
            "herdr-app",
            now,
            TimeDelta::seconds(10)
        ));
    }
}
