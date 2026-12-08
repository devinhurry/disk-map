<div align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="72" height="72" alt="Disk Map 图标" />
  <h1>Disk Map</h1>
  <p>支持全量与 FSEvents 增量扫描的 macOS 磁盘空间地图。</p>
  <p>
    <a href="README.md">English</a> · <strong>简体中文</strong>
  </p>
  <p>
    <img src="https://img.shields.io/badge/platform-macOS-221F1C?style=flat-square" alt="macOS" />
    <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-B3553B?style=flat-square" alt="Rust + Tauri" />
    <img src="https://img.shields.io/badge/license-MIT-686259?style=flat-square" alt="MIT License" />
  </p>
</div>

<br />

<p align="center">
  <img src="docs/screenshot.png" alt="Disk Map 空间地图界面" width="100%" />
</p>

## 特性

- **扫描一次，直接打开最新地图。** 通过 `getattrlistbulk` 多线程扫描，只保留最新结果。打开应用不自动扫描；点击刷新时结合 macOS `FSEvents` 更新变化目录。
- **为深目录而生。** 自动深度按方块面积动态展开至多 6 层，自动合并单主导路径（`dev / github.com / fancive`），并在侧边栏列出「深层大户」一键直达。
- **删除由你决定。** 可移到废纸篓或永久删除，目录须输入完整名称确认。删除前重新核对目标；删除后直接扣减缓存占用，不重扫父目录。
- **共享 CLI 引擎。** 同源编译 `disk-map` 命令行工具，复用同一份增量缓存，方便脚本或 Agent 直接调用。

## 性能基准

测试环境：Apple M5（10 核），目标目录 **40,458 个目录 / 269,239 个文件（18.64 GB）**，热缓存下 5 轮交替运行（含进程启动耗时，各方案统计体积均为 18.64 GB、0 报错；可通过 `python3 scripts/bench_scan.py <目录>` 复现）：

| 方案 | 中位数 | 波动区间 | 对比 Python |
|---|---:|---:|---:|
| Python `os.scandir` + `lstat`（单线程） | 5.92 s | 5.62 s ~ 6.40 s | 1.0× |
| macOS `du -skx`（C `fts`/`lstat`，单线程） | 3.16 s | 2.96 s ~ 3.88 s | 1.9× |
| **Disk Map 全量**（`getattrlistbulk`，多线程） | **745 ms** | 688 ms ~ 782 ms | **7.9×** |
| **Disk Map 增量**（本地快照 + `FSEvents`） | **102 ms** | 67 ms ~ 199 ms | **58.1×** |

## 安装

双击项目根目录的 `run.command`，即可从当前本地源码启动应用。脚本自动安装前端依赖，通过 Tauri 开发模式编译运行；源码修改后会自动更新。需要 Rust、Node.js 和 `pnpm`，按 Ctrl+C 停止。

开发构建和测试不生成调试符号，只生成 macOS 主程序需要的 Rust 库；保留增量编译，方便后续从源码快速启动。

### 小文件目录汇总

默认将 `.git`、`node_modules`、Python 依赖与常见索引缓存合并为一个目录。其他目录直接包含至少 1,000 个文件，且至少 95% 不超过 128 KiB 时，也会合并。保留总占用、文件数和子目录数。已知的小文件目录暂不保存内部明细，进入时再展开；其他密集目录在地图中折叠展示。

首次测量仍需读取子树元数据，采用同一个多线程原生扫描引擎，不额外运行 `du`。未变化时复用缓存；内部变化只更新所属汇总目录。权限错误仍标为不完整。此版缓存布局有变化，旧缓存需在下次刷新时重新扫描一次。

CLI 加 `--no-summarize-small` 可保留完整目录明细，例如 `disk-map scan ~/Downloads --no-summarize-small`。

### 应用与命令行

本 fork 的功能请从源码构建（需要 macOS、Rust、Node.js 20+ 与 `pnpm`）。上游原版预编译包见 [GitHub Releases](https://github.com/fancive/disk-map/releases)。

```bash
pnpm install
pnpm tauri build --bundles app
ditto "target/release/bundle/macos/Disk Map.app" "/Applications/Disk Map.app"
```

如需同时安装命令行工具：

```bash
cargo build --release -p disk-map-cli
ln -sf "$(pwd)/target/release/disk-map" ~/.local/bin/disk-map
```

> **完全磁盘访问：** 使用 `run.command` 时，在 macOS「隐私与安全 → 完全磁盘访问」添加 `/System/Applications/Utilities/Terminal.app`，然后重新启动脚本。安装版则授权 Disk Map 应用。授权后刷新，以重新测量此前无权限的目录。

[移植功能与限制](docs/FEATURE_PARITY.md) 包含 mac-treemap 功能移植及本地报告说明。上面的性能数据来自上游，并非本 fork 的新测试结果。

## 致谢

界面与空间地图设计灵感源自 [devinhurry/mac-treemap](https://github.com/devinhurry/mac-treemap)。

## License

MIT
