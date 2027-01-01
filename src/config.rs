use serde::Deserialize;
use std::net::IpAddr;
use std::path::PathBuf;

pub const MAX_CONFIG_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone)]
pub struct ServerCfg {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub ipv6: bool,
    pub start: Option<Vec<String>>,
    pub stop_process: Option<String>,
    pub stop_match: Option<String>,
    pub stop_button: String,
    pub stop_side_effect: String,
    pub stop_warning: String,
    pub mcp_stop_command: Option<String>,
    pub mcp_restart_command: Option<String>,
    pub allow_terminate: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub poll_seconds: u64,
    pub servers: Vec<ServerCfg>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
struct RawConfig {
    poll_seconds: Option<u64>,
    #[serde(default)]
    server: Vec<RawServer>,
}

#[derive(Deserialize)]
struct RawServer {
    name: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    start: Option<Vec<String>>,
    stop_process: Option<String>,
    stop_match: Option<String>,
    stop_button: Option<String>,
    stop_side_effect: Option<String>,
    stop_warning: Option<String>,
    mcp_stop_command: Option<String>,
    mcp_restart_command: Option<String>,
    allow_terminate: Option<bool>,
}

fn is_loopback(host: &str) -> Option<(bool, String)> {
    match host.to_ascii_lowercase().as_str() {
        "localhost" => return Some((false, "127.0.0.1".into())),
        "::1" => return Some((true, "::1".into())),
        _ => {}
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(v)) if v.is_loopback() => Some((false, v.to_string())),
        Ok(IpAddr::V6(v)) if v.is_loopback() => Some((true, "[::1]".into())),
        _ => None,
    }
}

pub fn parse(text: &str) -> Config {
    let raw: RawConfig = match toml::from_str(text) {
        Ok(r) => r,
        Err(e) => {
            return Config {
                poll_seconds: 2,
                servers: Vec::new(),
                error: Some(format!("config.toml: {}", e.message())),
            }
        }
    };
    let poll_seconds = raw.poll_seconds.unwrap_or(2).clamp(1, 60);
    let mut servers = Vec::with_capacity(raw.server.len());
    for (i, r) in raw.server.into_iter().enumerate() {
        let mut error = None;
        let name = r.name.unwrap_or_default().trim().to_string();
        let name = if name.is_empty() {
            error = Some("missing name".to_string());
            format!("server {}", i + 1)
        } else {
            name
        };
        let host_raw = r.host.unwrap_or_else(|| "127.0.0.1".to_string());
        let (ipv6, host) = match is_loopback(host_raw.trim()) {
            Some(v) => v,
            None => {
                error = Some(format!("host '{}' refused: loopback only", host_raw));
                (false, host_raw)
            }
        };
        let port = match r.port {
            Some(p) if p > 0 => p,
            _ => {
                error = Some("missing or invalid port".to_string());
                0
            }
        };
        let stop_process = r
            .stop_process
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let stop_match = r
            .stop_match
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let start = r
            .start
            .map(|v| v.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>())
            .filter(|v: &Vec<String>| !v.is_empty());
        let clean = |o: Option<String>| -> Option<String> {
            o.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        };
        let allow_terminate = r.allow_terminate.unwrap_or(true);
        let mcp_stop_command = clean(r.mcp_stop_command);
        let mcp_restart_command = clean(r.mcp_restart_command);
        if stop_process.is_none() && mcp_stop_command.is_none() && error.is_none() {
            error = Some("no stop_process or mcp_stop_command configured: nothing to stop".to_string());
        }
        let stop_button = clean(r.stop_button).unwrap_or_else(|| "Stop".to_string());
        let stop_side_effect = clean(r.stop_side_effect).unwrap_or_default();
        let stop_warning = clean(r.stop_warning)
            .unwrap_or_else(|| "This ends the process and its MCP server.".to_string());
        servers.push(ServerCfg {
            name,
            host,
            port,
            ipv6,
            start,
            stop_process,
            stop_match,
            stop_button,
            stop_side_effect,
            stop_warning,
            mcp_stop_command,
            mcp_restart_command,
            allow_terminate,
            error,
        });
    }
    Config {
        poll_seconds,
        servers,
        error: None,
    }
}

pub fn load(path: &PathBuf) -> Config {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => {
            return Config {
                poll_seconds: 2,
                servers: Vec::new(),
                error: Some(format!("config not found: {}", path.display())),
            }
        }
    };
    if meta.len() > MAX_CONFIG_BYTES {
        return Config {
            poll_seconds: 2,
            servers: Vec::new(),
            error: Some(format!(
                "config.toml is larger than {} KB, refused",
                MAX_CONFIG_BYTES / 1024
            )),
        };
    }
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) => Config {
            poll_seconds: 2,
            servers: Vec::new(),
            error: Some(format!("config.toml unreadable: {}", e)),
        },
    }
}

pub const DEFAULT_CONFIG: &str = r#"# Falkoro Unreal MCP - local MCP servers this app watches and can stop.
# Add another server by adding one [[server]] entry. Loopback hosts only.
# Nothing is started automatically; Start is a button you press.

poll_seconds = 2

[[server]]
name = "Unreal Editor MCP"
host = "127.0.0.1"
port = 8013
start = ["C:/Program Files/Epic Games/UE_5.9/Engine/Binaries/Win64/UnrealEditor.exe", "C:/Projects/MyGame/MyGame.uproject", "-nosound", "-nosplash", "-ModelContextProtocolPort=8013"]
stop_process = "UnrealEditor.exe"
stop_match = "MyGame.uproject"
# The MCP server lives inside the editor. Stop MCP only never ends the editor: it copies the
# editor console command so you can run it in the editor yourself (the app never reads tokens
# or expands access). allow_terminate = false means this app will never end the editor process.
mcp_stop_command = "ModelContextProtocol.StopServer"
mcp_restart_command = "ModelContextProtocol.StartServer 8013"
allow_terminate = false
"#;
