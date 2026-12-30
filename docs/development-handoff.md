# 开发交接 · 18.3.2

## 新会话从哪里开始

在 **`feature/multi-project`** 继续 **18.3.3 保存全部与后台自动保存**。18.3.2 已开放多工程标签。当前 Auto-save 只处理前台，切回有未保存修改的工程后继续。

1. 读取 [协作约定](../AGENTS.md)、[设计原则](design-principles.md) 和 [路线图](roadmap.md)。
2. 核对当前分支。若克隆后只看到 `main`，运行 `git fetch origin refs/heads/feature/multi-project:refs/remotes/origin/feature/multi-project`，再用 `git switch -c feature/multi-project origin/feature/multi-project` 建立本地分支。已有本地分支时用 `git switch feature/multi-project`。切换前检查未提交修改。
3. 对照[现行格式](project-format.md)、[多工程设计](multi-project-design.md)和[待考虑事项](low-priority.md)。区分已确认规则与 Q21–29 暂定交互。

## 18.3.2 交付与验证

- [Projects 和标签](../src/editor/projects.rs)支持工程列表、新建根工程、复制、改名、切换和关闭。使用说明见[中文手册](user-guide.md#同一目录里的多份排列)和[英文手册](user-guide.en.md#multiple-projects-in-one-folder)。工程格式保持不变。
- [工作区](../src/editor/board.rs)直接接收新建快照。复制包含未保存编辑，不触发源工程保存或再次扫描。改名通过[命名存储](../src/project/storage/named.rs)只更新已保存记录的名称。Default 保留旧路径及名称。
- [打开与确认](../src/editor/confirmation.rs)接入按 ID 恢复、切换前确认和损坏时另选工程。[本机偏好](../src/editor/preferences.rs)最多记忆 32 个使用命名工程的目录。确认和扫描完成前保留当前窗口内容。
- [交互测试](../src/editor/interaction_tests.rs)覆盖复制未保存排列、新建、关闭、改名、相册副本和恢复。新增标签栏后，关闭最后一份工程曾引起状态栏控件 ID 变化，调整绘制顺序后复测通过。[会话测试](../src/editor/confirmation/session_tests.rs)验证恢复前文件变化、目录记忆和错误隔离。
- Linux 本地通过格式检查、严格 Clippy、调试构建、Xvfb 窗口保存和 Rust 文档生成。另在临时示例副本上检查了 800 × 540 的 Xvfb 窗口和工程列表。`cargo test --locked` 通过 239 项，默认忽略 3 项。优化构建库测试含这 3 项，共通过 220 项。
- 上轮 18.3.1 的[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52680674428)中 Linux 和 Windows 通过，macOS 任务取消。本轮结果请按提交核对 Actions。

## 下一批验收范围

18.3.3 接入 Save all 和后台 Auto-save，逐份汇报成功与失败。检查某一工程冲突时的暂停与重试、单标签关闭、切换目录和退出确认。保留现有 Ctrl+S 只保存前台的行为，复核开启和关闭自动保存时的倒计时。完成后进行首次多工程人工体验。

## 发布基线

| 项目 | 17.8 交接时的状态 |
| --- | --- |
| 公开版本 | [v0.2.0-beta.1](https://github.com/drop-dingdong/image_sorter/releases/tag/v0.2.0-beta.1)，MIT，GitHub Pre-release |
| 源码 | [e38b041](https://github.com/drop-dingdong/image_sorter/commit/e38b0416006ff9c1217033af8d1805d8f67032d6)，新分支从此提交开始。原开发分支为 `feature/project-editor` |
| 发布验证 | [主分支 CI](https://github.com/drop-dingdong/image_sorter/actions/runs/52305415772) 三平台通过，[预发行附件](https://github.com/drop-dingdong/image_sorter/actions/runs/52309675889) 已核对。公开下载的三个包均通过 SHA-256 检查 |
| 历史版本 | [v0.1.0](https://github.com/drop-dingdong/image_sorter/releases/tag/release) 仍保留。新版已移除旧实现，旧参数 `--legacy` 仅给出迁移提示并退出 |

程序版本、工程记录版本（1–4）和导出清单版本（1–2）分别管理。核对测试包时还要看 `BUILD.txt` 中的提交。开发分支的程序版本可能暂时与公开版相同。

## 已交付的行为与代码入口

| 已交付内容 | 建议阅读顺序 |
| --- | --- |
| 排序模型、嵌套组、三个面板、批量移动 | [项目模型](../src/project/mod.rs) → [编辑命令](../src/editor/board/commands.rs) → [工作区](../src/editor/board.rs) |
| 保存基线、外部修改检测、备份恢复、切换确认 | [存储](../src/project/storage.rs) → [确认窗口](../src/editor/confirmation.rs) |
| 扫描与刷新、子工程继承、刷新时保留撤销历史 | [扫描任务](../src/editor/scan_job.rs) → [扫描与合并](../src/project/scan.rs) → [快照](../src/project/history.rs) |
| 缺失图片维护、只读查找和定位 | [维护模型](../src/project/maintenance.rs) → [维护窗口](../src/editor/maintenance.rs) → [查找](../src/editor/search.rs) |
| 渐进预览、系统缩略图、内存缓存 | [解码](../src/editor/decode.rs) → [缓存](../src/editor/cache.rs) → [预览](../src/editor/viewer.rs) |
| 平铺和分层导出、清单、导出副本再打开 | [导出](../src/project/export.rs) → [迁移测试](../tests/project_roundtrip.rs) |
| 两行工具栏、地址补全、帮助与底部状态栏 | [编辑器](../src/editor/mod.rs) → [地址栏](../src/editor/address.rs) → [交互测试](../src/editor/interaction_tests.rs) |

上述功能已经过多轮分项验收。具体操作见[中文手册](user-guide.md)和[英文手册](user-guide.en.md)。英文手册随包提供，用户未逐项审阅英文内容。

## 本地复核

在仓库根目录使用稳定版 Rust、Cargo 和提交的 Cargo.lock。构建依赖、Xvfb 窗口测试和平台配置见[代码结构与回归检查](architecture.md)及[打包说明](packages.md)。

```sh
cargo run --locked --release
cargo fmt --all -- --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release --lib -- --include-ignored --test-threads=1
```

最后一条包括常规测试跳过的大数据用例。新分支推送会触发三平台 CI 和测试包构建。大数据测试由主分支推送或手动运行 CI 触发。测试包在 Actions 中保留 30 天。

快速回归可把 `test_dir` 连同隐藏文件复制到临时位置。打开副本应看到 Ordered 顶层 11 项、内部共 13 张有效图片，Pending 有 2 个 Invalid 空文件，Missing 为 0。修改一个嵌套组、保存、重开，验证撤销和刷新。试导出时用 **Find free name** 避开示例已有的 `export` 和 `export_1`。

## 已知限制与验收范围

- Linux 已有日常桌面验收与 Xvfb 测试。Wayland 会话中取消 `WAYLAND_DISPLAY` 后调整窗口曾出现黑边，可能经过 XWayland。原生 X11 桌面表现仍待确认。
- Windows 已验收路径补全、子目录、导出和图形程序启动。程序未做发布者签名，实测 SmartScreen 可能提示“无法识别的应用”和“发布者未知”。
- macOS Apple 芯片包只有自动化测试及临时签名，未经公证，也没有人工桌面验收。详见[跨平台记录](platform-notes.md)。
- 低优先级事项仍需逐项评估。物理删除、相册成员提交和同工程多重引用尚未实现。
