<div align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="72" height="72" alt="Disk Map icon" />
  <h1>Disk Map</h1>
  <p>A fast macOS disk space map with full and FSEvents incremental scanning.</p>
  <p>
    <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
  </p>
  <p>
    <img src="https://img.shields.io/badge/platform-macOS-221F1C?style=flat-square" alt="macOS" />
    <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-B3553B?style=flat-square" alt="Rust + Tauri" />
    <img src="https://img.shields.io/badge/license-MIT-686259?style=flat-square" alt="MIT License" />
  </p>
</div>

<br />

<p align="center">
  <img src="docs/screenshot.png" alt="Disk Map Space Map" width="100%" />
</p>

## Highlights

- **Seconds to scan, instant to reopen.** Multi-threaded `getattrlistbulk` scanning builds a local snapshot; subsequent opens and refreshes replay macOS `FSEvents` and rescan only changed directories.
- **Built for deep trees.** Area-adaptive auto depth expands up to 6 levels where space allows, folds single-dominant directory chains (`dev / github.com / fancive`), and surfaces deep hotspots in the sidebar for one-click navigation.
- **Safe by default.** Supports Reveal in Finder and recoverable Move to Trash with confirmation and system-path guards. Never deletes permanently, and lists permission-blocked paths transparently.
- **Shared CLI engine.** Ships a standalone `disk-map` binary backed by the same incremental cache for scripts and coding agents.

## Install

Requires macOS, Rust, Node.js 20+, and `pnpm`.

```bash
pnpm install
pnpm tauri build --bundles app
ditto "target/release/bundle/macos/Disk Map.app" "/Applications/Disk Map.app"
```

Optional CLI binary:

```bash
cargo build --release -p disk-map-cli
ln -sf "$(pwd)/target/release/disk-map" ~/.local/bin/disk-map
```

> **Full Disk Access:** To inspect protected macOS locations (Mail, Messages, system containers) when scanning `/System/Volumes/Data`, grant Disk Map Full Disk Access via the top-right `⋯` menu, then run a full rescan.

## License

MIT
