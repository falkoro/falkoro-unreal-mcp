# Falkoro Unreal MCP

A small native Windows taskbar app in Rust that shows the local Unreal Engine MCP servers on this PC and how to stop them, so a running editor MCP server is never forgotten.

The first entry is the Unreal Editor's own MCP server on `127.0.0.1:8013` (`-ModelContextProtocolPort=8013`). More servers are added by one `[[server]]` entry in `config.toml`.

![Ink & Paper design board](design/mockup.png)

## Run

Double-click `falkoro-unreal-mcp.exe` (or build it, see below). `config.toml` and `falkoro-unreal-mcp.log` live next to the exe. Copy `config.example.toml` to `config.toml` and adjust the editor and project paths for your machine. The window sits in the taskbar.

## Design — Ink & Paper

Calm editorial list: paper background, hairline rows, no cards, no pills, no badges. Running is shown by the green dot icon alone; only STOPPED and CONFIG PROBLEM carry a word. One ink button per row, everything else is type. Title Segoe UI Semibold 27px, server name 17px, metadata in Cascadia Mono, small tracked uppercase labels. Secondary text is `#282F38` (12.4:1 on paper) and tertiary `#3A424C` (9.3:1), measured on the rendered window; the two promises in the subtitle, **loopback only** and **starts nothing by itself**, are set in ink semibold (16.4:1), and the caption under the stop button ("Never closes the editor") uses the 12.4:1 secondary tone. Brick red appears only in the confirmed stop panel of an independent test process. Design board: `design/mockup.png` (+ `mockup.html`). Patterns translated from 21st.dev: shadcn Item, corr Key Value List, Origin UI table without heavy dividers, minimal status dot.

## Updates

The app checks the public GitHub releases of `github.com/falkoro/falkoro-unreal-mcp` over HTTPS on start and every 6 hours (and with **Check for updates**). The line under the subtitle says `Version 0.2.0 · up to date` or `Update available: vX.Y.Z` with an **Install update** button. Install downloads `falkoro-unreal-mcp.exe` and its `.sha256` file from the release, verifies the SHA-256 with Windows BCrypt and that the file is a Windows executable, and stages it next to the app. **Restart to update** then renames the running exe to `.old.exe`, puts the verified exe in place, starts it with `--after-update` and exits; the new instance logs `updated to vX.Y.Z at HH:MM` and removes `.old.exe`. Any failure (no network, wrong checksum, rename or start error) leaves the running app and its exe untouched and shows the reason. An update replaces only this app, never an editor. This is the only outbound connection the app makes; status checks stay on loopback.

## Refresh and flicker

## App icon

`assets/app.ico` is the Ink & Paper mark: an ink rounded tile with a paper console prompt `>_` and the green status dot, so the icon says the same thing as the window. It is drawn at 1024 px and exported at 16, 20, 24, 32, 40, 48, 64 and 256 px (`design/icon-preview.png` shows each size on paper and on a dark taskbar). `build.rs` compiles `resources.rc` with the Windows SDK `rc.exe` and links the icon into the exe (Explorer file icon); `src/main.rs` loads resource id 1 for the window class and sends `WM_SETICON` for the title bar and taskbar button. If `rc.exe` is missing the build still succeeds, only the exe resource is skipped.

## Stopping

- **Unreal Editor entry — manual, never terminates.** The MCP server lives inside the editor. The entry has `allow_terminate = false`, so the app has no control that ends the editor. **Stop MCP only** (caption: "Stops only the MCP server. Editor stays open.") opens an inline panel with the editor console command `ModelContextProtocol.StopServer`, a **Copy command** button, and the restart command `ModelContextProtocol.StartServer 8013`. You run it in the Unreal Editor console (`~`); the editor stays open and unsaved work is untouched. The app never reads tokens or credentials and never expands access.
- **Independent test processes** (entries without `mcp_stop_command`, `allow_terminate` default true) keep their own stop: Stop → one confirmation (Confirm … / Cancel) → process check against `stop_process` + `stop_match` → stop → port closed → log line `stopped by Falkoro Unreal MCP at HH:MM` in `falkoro-unreal-mcp.log` and LAST ACTION.
- **Start** (optional): only when `start` is configured, only after its own confirmation. Nothing is ever started by itself.

## config.toml

```toml
poll_seconds = 2

[[server]]
name = "Unreal Editor MCP"
host = "127.0.0.1"            # loopback only: 127.0.0.1, localhost, ::1. Anything else is refused.
port = 8013
start = ["C:/Program Files/Epic Games/UE_5.9/Engine/Binaries/Win64/UnrealEditor.exe", "C:/Projects/MyGame/MyGame.uproject", "-nosound", "-nosplash", "-ModelContextProtocolPort=8013"]
stop_process = "UnrealEditor.exe"
stop_match = "MyGame.uproject"
mcp_stop_command = "ModelContextProtocol.StopServer"
mcp_restart_command = "ModelContextProtocol.StartServer 8013"
allow_terminate = false       # this app never ends the editor
```

A plain test entry:

```toml
[[server]]
name = "Dummy test listener"
host = "127.0.0.1"
port = 8099
stop_process = "pythonw.exe"      # exe the owning process must have
stop_match = "dummy_mcp.py"       # optional substring of its command line
stop_button = "Stop dummy"
stop_side_effect = "Ends the test process"
stop_warning = "This ends the dummy test listener process. Unsaved work in it will be lost."
```

The file is re-read automatically when it changes (or with **Reload**).

## Status

The app watches exactly the `[[server]]` entries in `config.toml`: explicit loopback ports, no port scanning and no auto-discovery, so a server shows up only after it is listed. Every 2 s, Win32 only (`GetExtendedTcpTable` for the listening socket, `NtQueryInformationProcess` for the process command line): running icon, project name and endpoint (the `.uproject` path, exe name and pid are no longer shown). Loopback only; never reads tokens or session files; no network beyond the local listening-port table, except the HTTPS update check against the public GitHub releases described above.

## Memory

- No helper processes (no PowerShell, netstat or tasklist); every check is a direct Win32 call and handles are closed each tick.
- Poll buffers are small and freed per tick; the log file is capped at 256 KB (trimmed to 128 KB); the config is refused above 256 KB; the window keeps only the last action line in memory.
- Measured on Windows 11 (150% scaling): about 1.8–2.1 MB private memory and 12–14 MB working set, flat over a minute of polling; about 147 handles.
- The footer shows the app's own working set and private memory.

## Build

```
set PATH=%PATH%;%USERPROFILE%\.cargo\bin
cargo build --release --offline
copy target\release\falkoro-unreal-mcp.exe .
```

Dependencies: `windows-sys` (Win32 FFI), `toml` + `serde` (config only). Release exe about 370 KB (about 320 KB of code plus the icon resource).

## License

MIT — see [LICENSE](LICENSE). Third-party crates: `windows-sys`, `serde`, `toml` (MIT / Apache-2.0).
