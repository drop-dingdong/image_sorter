# 代码结构与回归检查

## 程序入口

[main.rs](../src/main.rs) 默认启动排序工程编辑器。标准构建启用 Cargo 的 `legacy` 功能，运行时传入 `--legacy` 才会启动旧版复制重命名界面。两套界面共用 [编号生成器](../src/rename.rs)，各自管理加载、显示与保存。

[lib.rs](../src/lib.rs) 保留旧版公开路径。例如，标准构建下 `image_sorter::app::ImageSorter` 和 `image_sorter::legacy::app::ImageSorter` 指向同一类型。使用 `--no-default-features` 可以验证新版能否独立编译，此时传入 `--legacy` 会在创建窗口前给出提示并以状态码 2 退出。

工程版本规则、示例和备份恢复行为见[排序工程文件格式与恢复](project-format.md)。

## 修改功能时从哪里入手

| 需求 | 主要文件 | 需要保持的行为 |
| --- | --- | --- |
| 移动、成组、解组 | [工作区命令](../src/editor/board/commands.rs)、[工程模型](../src/project/mod.rs) | 由工程模型验证位置和分组约束。一次批量操作只记一步历史 |
| 撤销、重做、刷新 | [工作区状态](../src/editor/board.rs)、[排列快照](../src/project/history.rs) | 每步关联操作前后的选择、焦点和分组路径。刷新发现的新图在撤销后仍可用 |
| 面板布局和拖放 | [工作区视图](../src/editor/view.rs)、[滚动定位](../src/editor/scroll.rs) | 视图计算命中位置和动作，编辑器负责提交命令 |
| 图片卡片与预览 | [卡片](../src/editor/cards.rs)、[缓存](../src/editor/cache.rs)、[解码](../src/editor/decode.rs)、[大图](../src/editor/viewer.rs) | 主面板、查找和缺失管理共用卡片绘制。缓存按工程和相对路径区分图片 |
| 递归导入 | [扫描](../src/project/scan.rs)、[后台任务](../src/editor/scan_job.rs)、[子目录预览](../src/editor/subfolders.rs) | 预览只产生扫描计划，确认应用后才改变当前工程 |
| 工程文件与恢复 | [记录读写](../src/project/storage.rs)、[保存与切换确认](../src/editor/confirmation.rs) | 区分损坏记录和不支持的版本，避免覆盖外部修改 |
| 导出副本 | [导出计划](../src/project/export.rs)、[导出窗口](../src/editor/export.rs) | 预览和执行使用同一份计划，导出只复制 Ordered 中的文件 |
| 旧版兼容 | [旧版入口](../src/legacy/app.rs)、[图片加载](../src/legacy/loader.rs) | 仅处理同层 JPEG、PNG 和旧版复制重命名流程，不读写排序工程 |

例如，修改拖放排序时，先在 [view.rs](../src/editor/view.rs) 检查目标位置，再沿 [Editor](../src/editor/mod.rs) → `Board::place` → `Board::edit` → `Project` 跟踪操作。涉及顺序变化的规则放在工程模型中。选择和焦点恢复由工作区管理，单纯选择不写入撤销栈。

## 本地验证

在仓库根目录依次运行以下命令。第二套测试关闭旧版功能，可以发现新版意外引入的旧版依赖。Clippy 严格检查仅覆盖新版和共享模块。

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo test --locked
cargo test --locked --no-default-features
cargo clippy --locked --no-default-features --all-targets -- -D warnings
cargo build --locked --release
```

Linux X11 用户还可运行 `cargo check --locked --all-targets --features eframe/x11`。编译检查无法验证桌面输入法、缩放和真实窗口行为，平台验证范围见[跨平台设计记录](platform-notes.md)。

- [编辑命令与历史测试](../src/editor/board/tests.rs)覆盖批量移动、撤销、刷新和保存基线。
- [布局测试](../src/editor/view/tests.rs)覆盖面板网格、分组导航、框选与悬停。跨控件的键鼠操作见[交互测试](../src/editor/interaction_tests.rs)。
- [工程测试](../src/project/tests.rs)使用临时目录验证记录版本、扫描和分组约束。涉及磁盘内容的新增测试也应使用独立临时目录。
- 大目录、历史和解码性能测试默认跳过。可单独运行 `cargo test --locked --release --lib -- --ignored --test-threads=1 --nocapture`。比较耗时应使用相同机器和构建参数。
