# 开发交接 · 18.2.3

## 新会话从哪里开始

在 **`feature/multi-project`** 继续 **18.3.1 多工程会话**。18.2 已完成独立存储、发现、保存冲突保护和显式恢复。桌面界面仍只打开默认工程。

1. 读取 [协作约定](../AGENTS.md)、[设计原则](design-principles.md) 和 [路线图](roadmap.md)。
2. 核对当前分支。若克隆后只看到 `main`，运行 `git fetch origin refs/heads/feature/multi-project:refs/remotes/origin/feature/multi-project`，再用 `git switch -c feature/multi-project origin/feature/multi-project` 建立本地分支。已有本地分支时用 `git switch feature/multi-project`。切换前检查未提交修改。
3. 对照[现行格式](project-format.md)、[多工程设计](multi-project-design.md)和[待考虑事项](low-priority.md)。区分已确认规则与 Q21–29 暂定交互。

## 18.2.3 交付与验证

- [命名存储](../src/project/storage/named.rs)按 ID 发现主记录和备份。`ProjectList::discover` 分开返回可打开工程、可恢复摘要和逐文件问题。可恢复工程保留名称，恢复前不能作为新相册来源。默认工程继续读写排列版本 1–4。
- [命名恢复](../src/project/storage/named/recovery.rs)按 ID 读取确认用快照，取消不写盘。确认时取得与保存相同的写锁，复核主记录和备份，另存损坏原文后按原始字节恢复。参见[接口与测试命令](architecture.md#命名工程开发接口)和[恢复规则](project-format.md#命名工程的保存与恢复)。
- [身份与版本检查](../src/project/storage/header.rs)阻止跨工程误恢复和不支持的版本被旧备份覆盖。测试中发现完整 JSON 解析会丢失截断前读到的 ID 和版本，改为逐字段核验后已通过复测。
- [恢复集成测试](../tests/named_recovery.rs)覆盖仅剩备份、取消及确认期间变化、跨工程错误配对、并发保存、链接替换和目录迁移。[默认工程回归](../src/project/compatibility_tests.rs)补充误放命名记录和截断高版本的保护。
- Linux 本地通过格式检查、严格 Clippy、调试构建、Xvfb 窗口保存和 Rust 文档生成。`cargo test --locked` 通过 224 项，默认忽略 3 项。优化构建库测试含这 3 项，共通过 206 项。
- 上轮 18.2.2 的[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52535182548)中 Linux、Windows 通过，macOS 任务取消。本轮远端结果请按提交核对 Actions。

## 下一批验收范围

18.3.1 先建立同目录多工程会话，区分稳定的工程 ID 和每次打开产生的会话身份。切回 A 时保留未保存排列、撤销历史、选择和浏览位置，不重新读盘。验证 A、B 各自保存和失败隔离，关闭后重新打开同一 ID 时拒绝旧会话的后台结果。标签、创建与派生、改名、保存全部和后台自动保存按[路线图](roadmap.md)继续接入。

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
