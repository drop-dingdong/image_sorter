# 开发交接 · 18.4.2

## 新会话从哪里开始

在 **`feature/multi-project`** 继续 **18.4.3 向已有相册提交图片**。18.4.2 已实现相册归属、公共入口、重置排列和移除命名工程。

1. 读取 [协作约定](../AGENTS.md)、[设计原则](design-principles.md) 和 [路线图](roadmap.md)。
2. 核对当前分支。若克隆后只看到 `main`，运行 `git fetch origin refs/heads/feature/multi-project:refs/remotes/origin/feature/multi-project`，再用 `git switch -c feature/multi-project origin/feature/multi-project` 建立本地分支。已有本地分支时用 `git switch feature/multi-project`。切换前检查未提交修改。
3. 对照[现行格式](project-format.md)、[多工程设计](multi-project-design.md)和[待考虑事项](low-priority.md)。区分已确认规则与 Q21–29 暂定交互。

## 18.4.2 交付与验证

- [公共入口](../src/editor/projects/directory.rs)从任一工作区按需扫描，最多 32 层，跳过已识别的导出副本，忽略子目录排列。筛选保留选择，创建未分配相册按清单顺序进入 Pending。取消浏览不写盘。
- [来源窗口](../src/editor/projects/ownership.rs)在工程列表显示每个相册的来源，按当前成员与目标根工程或公共入口的路径差集提示未覆盖项。打开的根工程取内存状态，关闭的按正常打开做只读扫描。[命名存储](../src/project/storage/named.rs)只提交已保存排列的来源变更，不影响未保存编辑和撤销历史。
- [Reset order](../src/project/sort.rs)在后台快照上展开组，按 Import 设置排序。默认保留 Excluded，确认时可勾选一起重置。结果有变化才计入一次历史。未实现归档。
- [Remove project](../src/project/storage/named/removal.rs)要求先处理未保存编辑，并为每个关联相册单独保存新来源。写入前复查关联和目标文件，迁出主记录及备份，保留原图和导出副本。[恢复方法](project-format.md#移除与找回工程)已写入手册。
- Linux 本地通过格式检查、严格 Clippy、调试构建、X11 窗口保存及 Rust 文档生成。常规测试 260 项通过，默认忽略 3 项。优化构建库测试含这 3 项，共 240 项通过。新增测试覆盖筛选和创建、换来源与外部变更冲突、重置与撤销、关联保护和恢复文件。
- 在 800 × 540 的 Xvfb 窗口中，从临时示例副本的公共入口点选两张图片创建相册。记录来源为 `directory`，Pending 只含所选两项，原有文件逐字节不变。
- 本轮修改命名存储，按 [CI 策略](packages.md#ci-何时生成测试包)自动触发三平台测试及打包。远端结果请按提交查 Actions。

## 上轮验收与下一步

用户已确认 18.4.1 全部体验项目通过，包括[从根工程创建相册、移出成员与独立刷新](user-guide.md#建立相册和移出成员)。[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52773896807)的 Linux、Windows 任务通过，macOS 任务取消。

18.3.3 的[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52739438610)三平台通过。用户实机确认 Ctrl+S 只保存当前工程，Save all 保存两个工程，后台自动保存标记消失。单标签关闭提示对应工程名，切换目录和退出汇总未保存工程、记录路径与排列差异。单标签关闭摘要、关闭最后一个工程后保留目录已记入[候选清单](low-priority.md)，不改变本轮计划。

下一步对照[相册提交与引用显示](multi-project-design.md#相册提交与引用显示)实现 18.4.3 基础提交。从根工程或公共入口向对应的已有相册追加图片，进入 Pending，目标可一步撤销。完成后安排第二次完整人工体验。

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

最后一条包括常规测试跳过的大数据用例。开发分支日常推送执行三平台测试，涉及构建依赖、平台适配和打包流程的改动自动打包。Windows 实机验收手动选 `windows`，阶段验收选 `all`。大数据测试由主分支推送或手动选择 `all` 触发。测试包在 Actions 中保留 30 天。

快速回归可把 `test_dir` 连同隐藏文件复制到临时位置。打开副本应看到 Ordered 顶层 11 项、内部共 13 张有效图片，Pending 有 2 个 Invalid 空文件，Missing 为 0。修改一个嵌套组、保存、重开，验证撤销和刷新。试导出时用 **Find free name** 避开示例已有的 `export` 和 `export_1`。

## 已知限制与验收范围

- Linux 已有日常桌面验收与 Xvfb 测试。Wayland 会话中取消 `WAYLAND_DISPLAY` 后调整窗口曾出现黑边，可能经过 XWayland。原生 X11 桌面表现仍待确认。
- Windows 已验收路径补全、子目录、导出和图形程序启动。程序未做发布者签名，实测 SmartScreen 可能提示“无法识别的应用”和“发布者未知”。
- macOS Apple 芯片包只有自动化测试及临时签名，未经公证，也没有人工桌面验收。详见[跨平台记录](platform-notes.md)。
- 低优先级事项仍需逐项评估。物理删除、向已有相册追加图片和同工程多重引用尚未实现。
