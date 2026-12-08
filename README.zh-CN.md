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

- **秒级全量，毫秒增量。** 首次通过 `getattrlistbulk` 多线程快扫并缓存本地快照；再次打开或刷新时结合 macOS `FSEvents` 仅重扫变动目录。
- **为深目录而生。** 自动深度按方块面积动态展开至多 6 层，自动合并单主导路径（`dev / github.com / fancive`），并在侧边栏列出「深层大户」一键直达。
- **默认安全。** 仅提供「在访达中显示」与可恢复的「移到废纸篓」，内置系统与主目录防误删保护，并透明展示无权限目录。
- **共享 CLI 引擎。** 同源编译 `disk-map` 命令行工具，复用同一份增量缓存，方便脚本或 Agent 直接调用。

## 安装

需要 macOS、Rust、Node.js 20+ 与 `pnpm`。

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

> **完全磁盘访问权限**：如需扫描整个数据卷（`/System/Volumes/Data`）下的受限目录，可在应用右上角 `⋯` 菜单中打开系统权限设置，为 Disk Map 授权后执行一次全量重扫。

## License

MIT
