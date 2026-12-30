# 开发交接 · 18.3.1

## 新会话从哪里开始

在 **`feature/multi-project`** 继续 **18.3.2 标签与工程管理**。18.3.1 已实现同目录会话切换和各自保存。桌面界面仍只提供默认工程入口。

1. 读取 [协作约定](../AGENTS.md)、[设计原则](design-principles.md) 和 [路线图](roadmap.md)。
2. 核对当前分支。若克隆后只看到 `main`，运行 `git fetch origin refs/heads/feature/multi-project:refs/remotes/origin/feature/multi-project`，再用 `git switch -c feature/multi-project origin/feature/multi-project` 建立本地分支。已有本地分支时用 `git switch feature/multi-project`。切换前检查未提交修改。
3. 对照[现行格式](project-format.md)、[多工程设计](multi-project-design.md)和[待考虑事项](low-priority.md)。区分已确认规则与 Q21–29 暂定交互。

## 18.3.1 交付与验证

- [会话接口](architecture.md#同目录会话开发接口)复用已打开的工作区，保留编辑、撤销重做、选择、滚动位置和保存基线。按工程 ID 定位，按每次打开分配的会话 ID 检查后台结果。相册只核对已有成员。工程格式不变。
- [切换与关闭](../src/editor/sessions.rs)在同目录共享图片缓存。关闭前台时激活最近使用的工程，直接关闭有修改的工程会被拒绝。[退出与打开目录](../src/editor/confirmation.rs)会检查前后台的未保存修改，已成功的保存不会因另一工程冲突而撤销。
- [会话测试](../src/editor/confirmation/session_tests.rs)覆盖独立保存、关闭重开、编辑状态、相册和打开失败。[交互测试](../src/editor/interaction_tests.rs)发现框选控件切换 ID 会触发 egui 调试红框。保持控件 ID 稳定并按会话核对框选起点后复测通过。[子目录测试](../src/editor/subfolders.rs)验证已完成的旧扫描计划不能写入重开后的同一工程。
- Linux 本地通过格式检查、严格 Clippy、调试构建、Xvfb 窗口保存和 Rust 文档生成。`cargo test --locked` 通过 230 项，默认忽略 3 项。优化构建库测试含这 3 项，共通过 212 项。
- 上轮 18.2.3 的[三平台 CI](https://github.com/drop-dingdong/image_sorter/actions/runs/52641371458)已通过。本轮远端结果请按提交核对 Actions。

## 下一批验收范围

18.3.2 接入工程列表和标签、创建与派生、改名。已有会话直接切换，新会话在加载成功后激活。副本取自内存中的当前排列，原工程不额外保存。接入[命名恢复](../src/project/storage/named/recovery.rs)时保留取消和错误处理。当前尚无标签栏、上次工程记忆、保存全部按钮或后台自动保存，自动保存仍只处理前台工程。面向用户开放交互时同步中英文手册。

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
- 低优先级事项仍需逐项评估。物理删除、桌面多工程切换和同工程多重引用尚未实现。
