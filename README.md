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
  <img src="docs/screenshot-en.png" alt="Disk Map Space Map" width="100%" />
</p>

## Highlights

- **Seconds to scan, instant to reopen.** Multi-threaded `getattrlistbulk` scanning builds a local snapshot; subsequent opens and refreshes replay macOS `FSEvents` and rescan only changed directories.
- **Built for deep trees.** Area-adaptive auto depth expands up to 6 levels where space allows, folds single-dominant directory chains (`dev / github.com / fancive`), and surfaces deep hotspots in the sidebar for one-click navigation.
- **Safe by default.** Supports Reveal in Finder and recoverable Move to Trash with confirmation and system-path guards. Never deletes permanently, and lists permission-blocked paths transparently.
- **Shared CLI engine.** Ships a standalone `disk-map` binary backed by the same incremental cache for scripts and coding agents.

## Benchmark

Measured on Apple M5 (10 cores) over **40,458 directories / 269,239 files (18.64 GB)**, 5 interleaved warm runs including process startup (all methods matched 18.64 GB with 0 errors; reproduce via `python3 scripts/bench_scan.py <dir>`):

| Method | Median | Range | vs Python |
|---|---:|---:|---:|
| Python `os.scandir` + `lstat` (1 thread) | 5.92 s | 5.62 s to 6.40 s | 1.0× |
| macOS `du -skx` (C `fts`/`lstat`, 1 thread) | 3.16 s | 2.96 s to 3.88 s | 1.9× |
| **Disk Map full** (`getattrlistbulk`, multi-thread) | **745 ms** | 688 ms to 782 ms | **7.9×** |
| **Disk Map incremental** (snapshot + `FSEvents`) | **102 ms** | 67 ms to 199 ms | **58.1×** |

## Install

Double-click `run.command` in the project root to run the current local source. It installs frontend dependencies and starts Tauri development mode, rebuilding as the source changes. Requires Rust, Node.js, and `pnpm`. Press Ctrl+C to stop.

### Small-file directory grouping

By default, `.git`, `node_modules`, Python dependencies and common index caches are measured as single directories. Other directories are grouped when they directly contain at least 1,000 files and at least 95% are no larger than 128 KiB. Totals and file/directory counts are retained; internal records are omitted until you open that directory.

The first measurement still reads subtree metadata using the same parallel native scanner, without a second `du` traversal. Unchanged groups reuse the cache; nested changes update their owning group. Permission errors remain incomplete. This version changes the cache layout, so older snapshots are automatically scanned once again.

Use `disk-map scan ~/Downloads --no-summarize-small` to retain full directory detail from the CLI.

### App and CLI

Build this fork from source for small-file grouping (requires macOS, Rust, Node.js 20+, and `pnpm`). Original upstream app and CLI packages remain available at [GitHub Releases](https://github.com/fancive/disk-map/releases).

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

## Credits

Interface and space map design inspired by [devinhurry/mac-treemap](https://github.com/devinhurry/mac-treemap).

## License

MIT
