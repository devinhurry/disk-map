# Disk Map

macOS 极速空间地图应用与共享快扫命令行工具，支持**全量扫描**与基于系统变更日志（FSEvents）的**毫秒级增量刷新**。

## 核心能力

- **全量快扫**：基于 macOS 底层 `getattrlistbulk` 批量读取元数据 + 多线程工作窃取池，自动去重硬链接、不跟随软链接、不跨文件系统边界。
- **毫秒增量刷新**：每次扫完将紧凑树索引与当前 `FSEvents` 游标写入本地缓存（`~/Library/Caches/disk-map/`）。再次打开或点击「刷新」时先瞬间加载缓存视图，再只重扫发生变动的脏目录并向上重算占用。
- **单目录局部刷新**：支持在侧边栏对任意目录单独重扫。
- **空间地图（自适应嵌套矩形树图）**：Canvas 高分屏绘制，支持「自动」面积自适应展开（最多 6 层）与 1～4 层固定深度、单主导路径自动合并（如 `dev / github.com / fancive`）、侧边栏「深层大户」一键直达、深层面包屑折叠，单击看详情、双击下钻、`Backspace`/`Esc` 返回上级。
- **安全文件操作**：仅提供「在访达中显示」与「移到废纸篓」（可恢复，内置系统目录/主目录防误删保护，不执行永久删除）。
- **共享 CLI（可联动 `/disk-cleanup-scanner`）**：可输出终端榜、Treemap JSON 以及兼容 `/disk-cleanup-scanner` 的 `audit-json`。

## 快速使用

### 1. 运行桌面 Mac App（开发模式）

```bash
pnpm tauri dev
```

### 2. 打包为 macOS `.app`

```bash
pnpm tauri build
# 产物位置：target/release/bundle/macos/Disk Map.app
```

### 3. 使用共享快扫 CLI

```bash
cargo build --release -p disk-map-cli

# 自动使用缓存 + 增量刷新（首次自动全量）
./target/release/disk-map scan ~/projects

# 强制全量重扫
./target/release/disk-map scan ~/projects --full

# 导出兼容 /disk-cleanup-scanner 的 audit JSON
./target/release/disk-map scan /System/Volumes/Data --format audit-json --output /tmp/audit.json

# 单目录局部刷新
./target/release/disk-map refresh ~/projects/my-app --root ~/projects

# 查看某目录本地缓存状态
./target/release/disk-map status ~/projects
```

## 项目结构

- `crates/disk-map-core/`：共享 Rust 扫描引擎（`getattrlistbulk`、`FSEvents` 增量同步、快照持久化、卷统计、安全废纸篓操作、`audit-json` 导出）
- `crates/disk-map-cli/`：独立命令行工具 `disk-map`
- `src-tauri/`：Tauri v2 macOS 桌面外壳与命令桥接
- `src/`：React + TypeScript + Canvas 空间地图前端
