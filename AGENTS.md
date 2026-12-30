# Image Sorter 协作约定

## 开始工作

- 用中文讨论设计、进度和验收。现有界面用英文，README 和使用手册以中文为主。更改用户操作时同步检查中英文手册。
- 先看 [开发交接](docs/development-handoff.md) 和 [设计原则](docs/design-principles.md)，再按任务查阅 [路线图](docs/roadmap.md)、[待考虑事项](docs/low-priority.md) 和相关代码。第十八阶段先读 [多工程设计](docs/multi-project-design.md)，区分已确认的规则与待试用的暂定交互。
- 核对 `git status -sb`、当前分支和最近提交。第十八阶段使用 `feature/multi-project`。若新环境只检出了 `main`，先获取远端的开发分支并在干净工作区切换，保留用户已有修改。
- 按阶段协作。用户要求评价或讨论时先给出权衡，说明待确认的业务规则。用户授权实施后完成该轮修改、验证和交付。

## 开发与验证

- 先核对 [模块分工](docs/architecture.md) 和 [工程格式](docs/project-format.md)。调整工程格式时记录旧版读写行为、升级条件和恢复方法，补充兼容性与往返测试。
- 测试使用临时目录或示例的副本。`test_dir/` 和 `process.gif` 是用户提供的演示材料，避免用它们原地试保存、导出或清理。
- 每轮运行相关自动化检查。Rust 修改运行 `cargo fmt --all -- --check`、`cargo test --locked` 和 `cargo clippy --locked --all-targets -- -D warnings`。大规模扫描、历史或内存改动另按交接文档运行优化构建测试。文档改动检查链接、命令、分支和事实是否一致。
- 功能完成后更新有关文档和验收记录。区分本地测试、远端 CI 和用户实机反馈，说明失败或无法验证的项目。

## 提交与验收

- 本仓库约定每轮实现完成后检查差异，仅提交本轮内容，推送到对应开发分支。报告分支、提交、验证结果及中文验收清单。不要把日常开发直接推到 `main`。
- 如需额外的 Windows 实机测试，单独列出操作和预期结果。macOS 目前只有自动化验证条件，不要求用户进行 macOS 实机验收。
- 合并至主分支、创建发布标签或发布新版本需要用户明确授权。日常推送保留三平台检查。Windows 实机验收按需生成 Windows 包，重要阶段完成时进行三平台打包验证，见[打包说明](docs/packages.md)。
