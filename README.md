# Quota Monitor

Local-first macOS desktop application for monitoring Antigravity CLI (`agy`) usage quotas across accounts, designed with a provider-agnostic adapter layer so Claude Code (`claude`), Codex (`codex`), and other CLIs can be added later without changing the core data model or UI.

Built with **Tauri 2 (Rust)**, **React 19 + TypeScript**, **Tailwind CSS**, and **SQLite** (`rusqlite` bundled).

## Security Guarantees

- **Zero credential access:** Never reads `~/.gemini`, Apple Keychain, browser cookies, refresh tokens, or authentication databases.
- **Zero credential storage:** SQLite stores only non-secret metadata (display name, verified email identifier, provider ID, remaining percentages, UTC reset timestamps, poll timestamps, settings).
- **Zero AI quota consumption:** Only invokes `agy --version`, `agy login --status`, and `agy usage --json`. Never starts AI sessions or passes prompt/chat flags.
- **Bracketed identity verification:** Every `agy usage --json` poll runs `agy login --status` before and after. If the signed-in email changes mid-poll or `agy` signs out, the snapshot is discarded and never written to SQLite.
- **No shell execution:** Subprocesses are spawned directly via `tokio::process::Command` with strict timeouts (5s status, 15s usage) and a 256 KB stdout/stderr cap.
- **Local-only:** Zero cloud backend, zero telemetry, zero listening network ports.

## Honest Multi-Account Behavior (`agy 1.5.x`)

`agy 1.5.x` stores one active Google OAuth session in macOS Apple Keychain and provides no `--profile` or `--account` flags. Rather than compromising security or automating account switching:

- Quota Monitor live-polls whichever account is currently signed in via `agy`, matching or auto-registering it by lowercased verified email.
- Inactive registered accounts stay on the dashboard with their last verified snapshots, live local reset countdowns, and clear `Inactive` / `Stale data` badges.
- When an inactive account's recorded reset timestamp passes, the UI displays **`Reset passed — switch to verify`** and never fabricates `100%`.

## Features

- **Dashboard:** Top summary strip (Monitored, Available, Waiting for reset, Next upcoming reset, Last sync) and compact account cards.
- **Independent model groups:** Separate rows for each model group (e.g., `Gemini Models`, `Claude and GPT models`) with independent 5-hour and 7-day progress bars, monospaced local countdowns, and local-timezone reset timestamps.
- **Account Management:** Register, edit, pause, or delete accounts and configure all 6 per-account notification triggers (`5h reset`, `weekly reset`, `becomes available`, `quota < 20%`, `monitoring error`, `stale data`).
- **Desktop Shell:** macOS system tray icon with live summary, `Refresh Now`, `Open Dashboard`, and `Quit`; closing the window hides to tray so background monitoring continues; native macOS notifications with SQLite deduplication; Start at login (`tauri-plugin-autostart`).
- **Settings:** Configurable polling interval (default 60s, min 15s, exponential backoff up to 15m), stale threshold, optional custom `agy` binary path, Dark / Light / System theme, autostart, and global notification toggle.

## Development & Verification

```bash
# Install frontend dependencies
npm install

# Run frontend unit tests (Vitest)
npm test

# Build frontend
npm run build

# Run Rust unit & integration tests
cd src-tauri && cargo test

# Run live read-only check against the local agy binary
cd src-tauri && cargo test --test quota_monitor_tests live_agy_cli_read_only_poll -- --ignored --nocapture

# Launch desktop app in dev mode
npm run tauri dev
```
