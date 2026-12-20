# Detector

Desktop telemetry, context-window anatomy, model-routing inspector, local API proxy sniffer, and always-on-top HUD bar for AI coding harnesses — built with **Tauri 2**, **Rust**, **React 18**, **TypeScript**, and **Tailwind CSS**.

## Supported Harnesses

- **Antigravity (`AGY`)**
- **OpenAI Codex (`CDX`)**
- **DeepSeek Harness (`DSH`)** — including live `/models` badge/version resolution via optional `storages/model_sniffer.json`
- **Claude Code (`CLC`)**
- **Gemini CLI (`GEM`)**

## Key Features

- **Always-on-top HUD Bar**: Tracks the active coding harness session with real-time context waterline (`tokens / context window`), fill percentage, cache-hit rate, cost estimate, route-mismatch / orchestration relay badges, and optional click-through ghost mode.
- **Context Anatomy Breakdown**: Inspects token composition across system base prompt, tool definitions, tool results, messages, and thinking/reasoning blocks.
- **Routing Timeline & Diagnostics**: Flags model switches, route mismatches between requested and actual routed models, cache-cliff drops, and context spikes.
- **Local Pass-through Proxy Sniffer**: Optional local HTTP/SSE proxy (`axum` + `reqwest`) that captures token usage, latency, and routed model metadata for OpenAI, Anthropic, Gemini, and DeepSeek compatible endpoints without modifying upstream responses.
- **Analytics & Model Catalog**: Aggregates token usage and estimated costs by harness, model, project, and day with an editable pricing & context-window catalog stored locally in SQLite.

## Tech Stack

- **Desktop / Backend**: Tauri 2, Rust, Tokio, Axum, Reqwest, SQLite (`rusqlite` bundled), `ruzstd`, `tiktoken-rs`
- **Frontend**: React 18, TypeScript, Vite, Tailwind CSS, Lucide Icons

## Development & Build

### Prerequisites

- Node.js 18+ and npm
- Rust toolchain (see `rust-toolchain.toml`)
- Tauri 2 platform prerequisites (WebView2 / MSVC Build Tools on Windows)

### Commands

```bash
# Install frontend dependencies
npm install

# Run frontend dev server
npm run dev

# Run full Tauri desktop app in dev mode
npx tauri dev

# Build production executable & bundle
npx tauri build

# Run Rust unit & integration tests
cargo test --manifest-path src-tauri/Cargo.toml
```

### Local Data & Privacy

All telemetry, session indexes, proxy logs, and settings are stored locally on your machine (in SQLite inside the application's local data directory) and are read directly from your configured local harness directories. No telemetry is uploaded to external servers.

## License

No license file has been added yet. All rights reserved unless otherwise specified by the author.
