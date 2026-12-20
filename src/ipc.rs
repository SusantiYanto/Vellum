use crate::config::Config;
use crate::hotkey_spec::HotkeyAction;
use crate::platform::{self, AutoPauseReason, MonitorInfo};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcEndpointInfo {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcCommand {
    Ping,
    GetStatus,
    OpenSettings,
    ReloadConfig,
    ApplyConfig(Box<Config>),
    SetWallpaper {
        path: PathBuf,
        monitor_id: Option<String>,
    },
    NextWallpaper {
        monitor_id: Option<String>,
    },
    PrevWallpaper {
        monitor_id: Option<String>,
    },
    RandomWallpaper {
        monitor_id: Option<String>,
    },
    TogglePause,
    ToggleMute,
    SetVolume(f32),
    SetActivePlaylist(Option<String>),
    PreviewTransition,
    RescanFolders,
    Quit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub config: Config,
    pub monitors: Vec<MonitorInfo>,
    pub user_paused: bool,
    pub auto_pause_reason: Option<AutoPauseReason>,
    pub ffmpeg_available: bool,
    pub portable_mode: bool,
    pub hotkey_warnings: Vec<(HotkeyAction, String)>,
    #[serde(default)]
    pub wallpaper_hotkey_warnings: Vec<(PathBuf, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcResponse {
    Ok,
    Status(Box<DaemonStatus>),
    Error(String),
}

#[derive(Debug, Serialize, Deserialize)]
struct WireRequest {
    token: String,
    command: IpcCommand,
}

fn endpoint_file() -> PathBuf {
    platform::cache_dir().join("daemon.ipc.json")
}

pub struct IpcServerGuard {
    path: PathBuf,
}

impl Drop for IpcServerGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub struct IncomingIpc {
    pub command: IpcCommand,
    pub reply: Sender<IpcResponse>,
}

/// Start the daemon's local IPC listener on `127.0.0.1:0` with a random per-session auth token.
pub fn start_ipc_server(
    tx: Sender<IncomingIpc>,
    wake: Box<dyn Fn() + Send + Sync>,
) -> Result<IpcServerGuard, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind local IPC listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to get IPC port: {e}"))?
        .port();

    let mut rng = rand::rng();
    let token: String = (0..16)
        .map(|_| format!("{:02x}", rng.random::<u8>()))
        .collect();

    let info = IpcEndpointInfo {
        port,
        token: token.clone(),
        pid: std::process::id(),
    };
    let path = endpoint_file();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let json = serde_json::to_string(&info).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| format!("Failed to write IPC endpoint info: {e}"))?;

    std::thread::Builder::new()
        .name("vellum-ipc-server".to_string())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                handle_client(stream, &token, &tx, &*wake);
            }
        })
        .map_err(|e| format!("Failed to spawn IPC thread: {e}"))?;

    Ok(IpcServerGuard { path })
}

fn handle_client(
    mut stream: TcpStream,
    expected_token: &str,
    tx: &Sender<IncomingIpc>,
    wake: &(dyn Fn() + Send + Sync),
) {
    let mut line = String::new();
    {
        let mut reader = BufReader::new(&stream);
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            return;
        }
    }

    let response = match serde_json::from_str::<WireRequest>(line.trim()) {
        Ok(req) if req.token == expected_token => {
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            if tx
                .send(IncomingIpc {
                    command: req.command,
                    reply: reply_tx,
                })
                .is_ok()
            {
                wake();
                reply_rx
                    .recv_timeout(Duration::from_secs(4))
                    .unwrap_or_else(|_| IpcResponse::Error("Daemon timeout".to_string()))
            } else {
                IpcResponse::Error("Daemon shutting down".to_string())
            }
        }
        Ok(_) => IpcResponse::Error("Unauthorized IPC token".to_string()),
        Err(e) => IpcResponse::Error(format!("Invalid IPC payload: {e}")),
    };

    if let Ok(encoded) = serde_json::to_string(&response) {
        let _ = writeln!(stream, "{encoded}");
        let _ = stream.flush();
    }
}

/// Send a single synchronous command to the running Vellum daemon.
pub fn send_command(command: IpcCommand) -> Result<IpcResponse, String> {
    let path = endpoint_file();
    let content = fs::read_to_string(&path).map_err(|_| "Daemon is not running".to_string())?;
    let info: IpcEndpointInfo =
        serde_json::from_str(&content).map_err(|e| format!("Corrupt IPC info: {e}"))?;

    let mut stream = TcpStream::connect(("127.0.0.1", info.port))
        .map_err(|e| format!("Could not connect to daemon: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));

    let req = WireRequest {
        token: info.token,
        command,
    };
    let encoded = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    writeln!(stream, "{encoded}").map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut line = String::new();
    let mut reader = BufReader::new(&stream);
    reader
        .read_line(&mut line)
        .map_err(|e| format!("Failed reading daemon reply: {e}"))?;
    serde_json::from_str::<IpcResponse>(line.trim())
        .map_err(|e| format!("Invalid daemon reply: {e}"))
}
