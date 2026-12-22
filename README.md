# ZDisk Analyzer

基于 Rust + GPUI 的 Windows 磁盘空间分析工具，体验参考 WizTree 与 DaisyDisk。

## 功能

- 列出本机固定/可移动磁盘及容量占用，侧栏可展开/收起（默认收起为窄栏）
- 扫描磁盘或任意文件夹（标准多线程遍历；NTFS 卷根目录支持 MFT 直读快速模式）
- 方块图（Treemap）与圆环图（Sunburst）两种视图，工具栏切换
- 悬停高亮与信息提示、单击目录下钻、面包屑 / `Backspace` 返回上级
- 右侧详情面板：大小、占比、文件数、Top 子项
- 在资源管理器中定位、删除到回收站（二次确认，删除后自动更新统计）
- 选择文件夹对话框、拖拽文件夹到窗口、命令行传入初始目录
- 取消扫描、实时进度与错误统计

## 构建与运行

需要 Windows 10+、Rust 稳定版（MSVC 工具链）与 VS Build Tools。

```bash
cargo build --release
cargo run --release
# 或直接指定要分析的目录
cargo run --release -- D:\projects\zdisk-analyzer
```

### 便携版

`.cargo/config.toml` 为 `x86_64-pc-windows-msvc` 启用了 `+crt-static`，
release 构建会静态链接 MSVC 运行时，生成的单个 exe 无需安装 VC++ 运行库即可运行。

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-portable.ps1
```

脚本会构建 release 版本，并在 `dist/` 下生成
`zdisk-analyzer-<version>-windows-x64-portable.zip`（包含 `zdisk-analyzer.exe` 与 `README.md`）。

运行测试：

```bash
cargo test
```

## 应用图标

- `assets/icon.svg`：矢量源文件（深色圆角底板 + 彩色分段圆环 + 字母 Z）
- `assets/icon.ico` 与 `assets/icon-{16,24,32,48,64,128,256}.png`：多尺寸位图
- `scripts/generate-icon.ps1`：重新生成全部 PNG 与 ICO
- `build.rs` 通过 `embed-resource` 把 `assets/icon.ico` 嵌入 exe，资源管理器、任务栏和窗口标题栏都会显示该图标

## 关于 `vendor/`

`gpui 0.3.0` 与 `gpui-macros 0.3.0` 使用了稳定版 Rust 尚未稳定的标准库 API
（`std::mem::DropGuard`、`str::trim_prefix`），导致在稳定工具链上无法编译。
`vendor/gpui` 和 `vendor/gpui-macros` 是对应 crates.io 版本的本地副本，仅做了最小替换
（`DropGuard` 改为本地实现、`trim_prefix` 改为 `strip_prefix(...).unwrap_or(...)`），
并通过 `Cargo.toml` 的 `[patch.crates-io]` 生效。

## 快速扫描（MFT）

- 需要管理员权限、NTFS 文件系统，且只对磁盘根目录生效。
- 未满足条件时自动回退为标准扫描，并在界面提示原因。
- MFT 模式统计的是文件的逻辑大小；稀疏/压缩文件、硬链接与标准遍历的结果可能略有差异。

## 目录结构

```
src/
  main.rs        入口与窗口创建
  app.rs         根视图状态与交互逻辑
  scan/          树模型、标准遍历、MFT 扫描、磁盘枚举
  viz/           方块图 / 圆环图布局与配色
  ui/            工具栏、侧栏、图表、详情面板、状态栏、对话框、图标
  platform/       管理员检测、提权重启、资源管理器定位、回收站删除
  util/           字节/时间格式化与长路径处理
assets/          应用图标（SVG / PNG / ICO）
resources/       Windows 资源脚本（嵌入 exe 图标）
scripts/         图标生成与便携版打包脚本
```
