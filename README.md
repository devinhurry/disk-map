# Disk Map

适用于 macOS 的磁盘空间地图应用与命令行扫描工具。首次全量扫盘后把目录树存到本地缓存，后续打开直接读缓存并按系统 `FSEvents` 变更日志增量更新，同时提供面向深层开发目录的自适应嵌套矩形树图（Treemap）。

![Disk Map 空间地图界面](docs/screenshot.png)

## 为什么做这个工具

日常排查 Mac 磁盘空间常遇到两个问题。一是每次打开工具都要从头扫一遍几百万个文件，等几十秒才能看到结果。二是开发目录普遍很深，比如 `~/Library/Developer/CoreSimulator/Devices/...` 或多层 monorepo，普通树图要么只画一两层看不到里面的大头，要么强行画五六层挤成细线。

Disk Map 把这两件事合并进一套 Rust 核心引擎，前端用 Tauri v2 和 HTML5 Canvas 渲染桌面端，同时编译出一个共享的 `disk-map` 命令行工具，方便脚本或 Agent 直接查询本地缓存。

## 主要特性

### 全量、增量与局部三种刷新

- 首次扫描目录时，引擎用 macOS 批量元数据调用 `getattrlistbulk` 配合 4 到 8 线程并发遍历，并记录扫描开始前的 `FSEvents` 事件游标。
- 扫描结果以紧凑二进制快照保存在 `~/Library/Caches/disk-map/`。再次打开或点击「刷新」时，界面先渲染本地快照，再向系统查询上次游标之后发生变动的目录，只重扫脏目录并向上重算占用。
- 若事件日志截断、卷挂载变化或系统下发全子树重扫标记，自动退回全量扫描，避免统计漂移。
- 侧边栏支持对单个目录发起强制局部重扫，不用等待全盘刷新。

### 面向深目录的空间地图

- 自动深度模式（默认）根据每个方块在屏幕上的实际像素面积决定是否继续展开，最多展开 6 层。大目录直接透视到深处子项，小目录停在 1 到 2 层保持可读；也可以在右上角手动切回 1 到 4 层固定深度。
- 单主导路径折叠会自动合并连续被单一子目录占去 92% 以上空间的链路（最多 5 层），例如将 `dev` / `github.com` / `fancive` 合并显示为一层标题，双击直接进入最深有效目录。链路中间被跳过的少量同级占用会归入「其余项目 · 汇总」，保证父子面积守恒。
- 侧边栏「深层大户」会跳过纯中转父目录（单一子目录占比 85% 以上），跨层级挑出当前目录下最占空间且互不重叠的前 5 个深层目录或大文件，点击即可直达。
- 钻入 4 层以上时，路径面包屑自动折叠为 `根目录 / … / 上级 / 当前目录`，点击 `…` 可展开所有中间层级并一键回跳。

### 安全边界

- 文件操作只提供「在访达中显示」和「移到废纸篓」，不执行永久删除。
- 移到废纸篓前必须弹窗二次确认，并在核心层拦截 `/`、`/System`、`/System/Volumes/Data`、`/Users`、`/Applications`、`/Library` 及个人主目录，防止误操作。
- 无法读取的受限目录单独汇总在「无法访问」标签页，不静默丢弃，并在受影响的祖先目录上保留部分统计标记。

## 交互说明

| 操作 | 效果 |
|---|---|
| 单击方块 | 选中对应目录或文件，在右侧查看详情与深层大户 |
| 双击文件夹方块 | 进入该目录并重新展开其内部空间地图 |
| `Backspace` / `Esc` | 返回上一级目录（弹出菜单打开时先关闭菜单） |
| 点击右上角「刷新」 | 执行 FSEvents 增量刷新 |
| 点击右上角 `⋯` | 切换目录、全量重扫、扫主目录或数据卷、打开系统权限设置 |
| 点击侧边栏刷新图标 | 仅强制重扫当前选中的单个目录 |

## 安装与运行

### 环境要求

- macOS（支持 Apple Silicon 与 Intel）
- Rust 工具链（`cargo` / `rustc`）
- Node.js 20+ 与 `pnpm`

### 开发模式运行

```bash
pnpm install
pnpm tauri dev
```

### 打包并安装桌面应用

```bash
pnpm tauri build --bundles app
ditto target/release/bundle/macos/Disk\ Map.app /Applications/Disk\ Map.app
```

### 编译并安装命令行工具

```bash
cargo build --release -p disk-map-cli
mkdir -p ~/.local/bin
ln -sf "$(pwd)/target/release/disk-map" ~/.local/bin/disk-map
```

### 关于完全磁盘访问权限

macOS 默认禁止应用读取邮件、信息、Time Machine 快照及部分系统目录。扫描整卷（`/System/Volumes/Data`）时，如果「无法访问」数量较多，可在应用右上角菜单点击「打开完全磁盘访问权限设置」，为 `Disk Map` 授权后执行一次全量重新扫描。

## 命令行用法

`disk-map` 与桌面端共用同一份本地快照缓存和增量引擎。

```bash
# 扫描指定目录（有缓存时自动走 FSEvents 增量刷新，首次自动全量）
disk-map scan ~/projects

# 忽略增量，强制全量重扫
disk-map scan ~/projects --full

# 不读写本地缓存，执行一次性只读扫描
disk-map scan ~/projects --no-cache

# 输出供程序消费的空间地图 JSON（--max-depth 0 表示自动深度）
disk-map scan ~/projects --max-depth 0 --format json

# 导出兼容 disk-cleanup-scanner 的审计 JSON
disk-map scan /System/Volumes/Data \
  --format audit-json \
  --dir-threshold-mib 512 \
  --file-threshold-mib 256 \
  --output /tmp/audit.json

# 强制刷新缓存中某一个子目录
disk-map refresh ~/projects/my-app --root ~/projects

# 查看本地快照元数据（上次模式、耗时、变动目录数、FSEvents 游标）
disk-map status ~/projects
```

### 统计口径说明

- 体积统计使用文件实际物理分配字节（`ATTR_FILE_ALLOCSIZE`），与磁盘真实占用一致，不直接累加稀疏文件的逻辑大小。
- 硬链接按 `(dev, ino)` 去重，仅在首次遇到时计入；软链接不跟随；挂载点与跨卷目录不跨越。
- APFS 克隆文件（copy-on-write）和本地时间机器快照存在共享块，目录分配字节之和不等同于删除后一定能立刻释放的可用空间。

## 仓库结构与开发

| 路径 | 职责 |
|---|---|
| `crates/disk-map-core/` | 共享扫描引擎（`getattrlistbulk`、`FSEvents`、快照持久化、卷统计、安全废纸篓、`audit-json` 导出） |
| `crates/disk-map-cli/` | 独立命令行二进制 `disk-map` |
| `src-tauri/` | Tauri v2 桌面端外壳与 IPC 命令 |
| `src/` | React、TypeScript 与 Canvas 空间地图前端 |

运行测试与前端类型检查：

```bash
cargo test --workspace
pnpm build
```

## License

MIT
