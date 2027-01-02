# 代码结构与回归检查

## 程序入口

[main.rs](../src/main.rs) 启动排序工程编辑器。[lib.rs](../src/lib.rs) 提供编辑器和工程模型，导出使用[编号生成器](../src/rename.rs)。旧版实现和 Cargo 功能已移除。传入旧参数 `--legacy` 会在创建窗口前给出迁移提示并以状态码 2 退出。

工程版本规则、示例和备份恢复行为见[排序工程文件格式与恢复](project-format.md)。

## 修改功能时从哪里入手

| 需求 | 主要文件 | 需要保持的行为 |
| --- | --- | --- |
| 移动、成组、解组 | [工作区命令](../src/editor/board/commands.rs)、[工程模型](../src/project/mod.rs) | 由工程模型验证位置和分组约束。一次批量操作只记一步历史 |
| 归档与恢复 | [模型](../src/project/archive.rs)、[管理窗口](../src/editor/projects/archive.rs)、[工作区命令](../src/editor/board/commands.rs)、[交互回归](../src/editor/interaction_tests/archive.rs) | 仅在排除清单和归档间移动。相册追加可显式恢复到 Pending。快照含归档，扫描识别已知路径，工作区统计单列归档缺失 |
| 排除重复引用 | [拖放确认](../src/editor/projects/exclusion.rs)、[工作区](../src/editor/board/references.rs)、[引用编辑](../src/project/reference_edits.rs) | 确认前只读。保留其他位置或全部排除，按首次出现顺序写入 Excluded，整批一步撤销 |
| 撤销、重做、刷新 | [工作区状态](../src/editor/board.rs)、[排列快照](../src/project/history.rs) | 每步关联操作前后的选择、焦点和分组路径。刷新发现的新图在撤销后仍可用 |
| 面板布局和拖放 | [工作区视图](../src/editor/view.rs)、[滚动定位](../src/editor/scroll.rs) | 视图计算命中位置和动作，编辑器负责提交命令 |
| 图片卡片与预览 | [卡片](../src/editor/cards.rs)、[缓存](../src/editor/cache.rs)、[解码](../src/editor/decode.rs)、[大图](../src/editor/viewer.rs) | 主面板、查找和缺失管理共用卡片绘制。同一图片目录的会话共享预览缓存，换目录后旧结果失效 |
| 递归导入 | [扫描](../src/project/scan.rs)、[后台任务](../src/editor/scan_job.rs)、[子目录预览](../src/editor/subfolders.rs) | 预览只产生扫描计划，确认应用后才改变当前工程 |
| 工程会话 | [切换与关闭](../src/editor/sessions.rs)、[打开与确认](../src/editor/confirmation.rs) | 按工程 ID 复用已打开的工作区，按会话 ID 隔离浏览位置和后台结果 |
| 工程身份与来源 | [身份模型](../src/project/identity.rs)、[多工程设计](multi-project-design.md) | 图片根目录与工程 ID 定位记录，类型和来源决定成员规则。默认格式不写入身份元数据 |
| 资源和出现位置 | [引用索引](../src/project/references.rs)、[公开接口测试](../tests/references.rs) | 资源身份按目录和相对路径判断。位置按面板、组路径和末级下标判断。查找、缺失定位和相册预览保留全部位置 |
| 相册成员 | [成员模型](../src/project/album.rs)、[成员操作](../src/editor/board/commands.rs)、[工程窗口](../src/editor/projects.rs) | 来源选择按显示顺序进入 Pending。移出和清理缺失记录共用路径重写，显式移出在文件恢复后仍可重做 |
| 相册引用显示 | [只读视图](../src/editor/projects/album_view.rs)、[状态栏](../src/editor/projects/album_view/controls.rs)、[引用筛选](../src/editor/projects/album_view/filter.rs)、[公共入口](../src/editor/projects/directory.rs)、[交互回归](../src/editor/interaction_tests/album_view.rs) | 来源会话只对照一个同归属相册。后台按相对路径收集位置，优先使用已打开的快照。组覆盖按来源位置缓存，筛选保留原面板下标，编辑和历史切换时清空缓存。重读丢弃旧任务结果，失败显示未知 |
| 向相册追加 | [目标选择](../src/editor/projects/transfer.rs)、[批次](../src/editor/projects/transfer/batch.rs)、[预览](../src/editor/projects/transfer/review.rs)、[成员编辑](../src/editor/board/commands.rs)、[交互回归](../src/editor/interaction_tests/album_transfer.rs) | 按资源收集选择与目标位置，保留来源顺序构造候选排列。确认前复核会话、归属、排列和磁盘基线。目标可留在后台，整批只在目标中记录一步历史 |
| 归属与重置 | [来源预览](../src/editor/projects/ownership.rs)、[公共入口](../src/editor/projects/directory.rs)、[排序](../src/project/sort.rs) | 来源预览与重置在后台使用快照，公共入口只读目录。换来源独立保存，重置进入本标签的排列历史 |
| 工程文件与恢复 | [记录读写](../src/project/storage.rs)、[保存与切换确认](../src/editor/confirmation.rs) | 区分损坏记录和不支持的版本，避免覆盖外部修改 |
| 导出副本 | [导出计划](../src/project/export.rs)、[导出窗口](../src/editor/export.rs) | 预览和执行使用同一份计划，导出只复制 Ordered 中的文件 |

例如，修改拖放排序时，先在 [view.rs](../src/editor/view.rs) 检查目标位置，再沿 [Editor](../src/editor/mod.rs) → `Board::place` → `Board::edit` → `Project` 跟踪操作。涉及顺序变化的规则放在工程模型中。选择和焦点恢复由工作区管理，单纯选择不写入撤销栈。

## 持续集成

[GitHub Actions 工作流](../.github/workflows/ci.yml)在向 `main`、`feature/project-editor`、`feature/multi-project` 推送以及提交或更新拉取请求时运行。每次使用 Rust 稳定版和已提交的 Cargo.lock。相同分支、同一事件的较新提交会取消旧检查。三个平台独立运行，某个平台失败时，其他平台仍能给出结果。

| 环境 | 自动检查 |
| --- | --- |
| Ubuntu 24.04、Windows 2025、macOS 26 | 单元、集成和文档测试 |
| Ubuntu 24.04 | rustfmt、所有目标的严格 Clippy 和 Xvfb 中的实际窗口测试 |
| 开发分支日常推送、拉取请求 | 三平台常规检查，不生成测试包 |
| 推送到 main、开发分支改动构建依赖、平台适配或打包流程 | 三平台分别生成[原生测试包](packages.md)，解压回读并运行版本检查，Linux 额外打开成品窗口测试 |
| 手动触发 | 保留三平台常规检查。选择 `windows` 仅生成 Windows 包，重要节点选择 `all` 生成三平台包 |
| 推送到 main 或手动选择 all 时的 Ubuntu 24.04 | 串行运行 Release 版全部库测试，含三个大数据用例 |

[工程迁移测试](../tests/project_roundtrip.rs)在临时目录生成两张同名、像素不同的 PNG，验证移动原工程和两种布局的导出副本后，重新打开仍能还原顺序、分组和图片内容。[入口测试](../tests/cli.rs)检查程序的版本输出，以及收到 `--legacy` 时的退出状态和提示。Rust 界面测试通过 egui 模拟帧和输入，无需桌面会话。Linux CI 另用虚拟显示器运行实际程序。

可在仓库的 **Actions → CI** 查看各系统对应的失败步骤。手动入口 **Run workflow** 需要默认分支已包含工作流。为排查差异，请先核对日志中的 Rust 版本和运行系统，再使用下方相同的命令复现。缓存按系统、架构、Rust 版本和依赖配置区分，保存前清理本项目的构建产物。

## 本地验证

在仓库根目录依次运行以下命令。

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
```

Linux 默认启用 Wayland 与 X11。可用以下命令运行 [X11 窗口测试](../tests/x11_smoke.py)，需要 Python 3、Xvfb、xauth、xdotool、Mesa 软件渲染和 X11 运行库（包括 libxkbcommon-x11）。Ubuntu 的软件包见工作流中的安装步骤。请通过 xvfb-run 隔离键盘输入。测试在临时目录启动程序，输入包含空格的相对地址，打开后通过 Ctrl+S 保存，并核对记录中的中文文件名。桌面输入法和缩放仍需实机验证，详见[跨平台设计记录](platform-notes.md)。

```sh
cargo build --locked
xvfb-run -a python3 tests/x11_smoke.py target/debug/image_sorter
```

- [编辑命令与历史测试](../src/editor/board/tests.rs)覆盖批量移动、撤销、刷新和保存基线。
- [布局测试](../src/editor/view/tests.rs)覆盖面板网格、分组导航、框选与悬停。跨控件的键鼠操作见[交互测试](../src/editor/interaction_tests.rs)。
- [工程测试](../src/project/tests.rs)使用临时目录验证记录版本、扫描和分组约束。涉及磁盘内容的新增测试也应使用独立临时目录。
- 大目录、历史和解码性能测试默认跳过。可单独运行 `cargo test --locked --release --lib -- --ignored --test-threads=1 --nocapture`。比较耗时应使用相同机器和构建参数。

## 排序工程模型（开发接口）

[工程窗口](../src/editor/mod.rs)使用独立的 [project 模块](../src/project/mod.rs) 管理排序。`Board.dir` 提供图片根目录。默认工程持有 `RecordTarget` 与原始字节，命名工程持有 `NamedRecord`。两者各自维护保存基线。桌面界面通过 [Projects 和标签](../src/editor/projects.rs) 选择工程。

- `Project::open(dir)` 读取当前目录中的 `.image_sorter.json` 并按已保存的扫描深度查找支持的图片文件。默认只扫描同层，不写磁盘。匹配依据是区分大小写的 UTF-8 相对路径，不读取图片内容。
- `refresh_with_options(dir, order, ScanOptions { depth: 2, ..Default::default() })` 可以指定递归深度、子工程继承和导出副本过滤策略。版本 3–5 可通过 `recursion` 字段保存这些设置。
- `refresh(dir)` 保留已有顺序、分组和排除状态。新增文件按 `import_settings` 排序后合并到待排序区。编辑器在后台按本次导入偏好生成扫描结果，确认后再合并到当前工程和编辑历史。缺失文件保留原位置并列入 `Changes::missing`，同名文件恢复时自动重新匹配。外部改名会表现为旧文件缺失和新文件出现。
- `move_item` 支持排序以及在已排序、待排序、排除区之间移动图片。组路径使用从零开始的下标，如 `Panel::Ordered(&[2, 0])` 表示第三项中的第一项所代表的子组。整组可在 Ordered 与 Pending 之间移动。`pending()` 返回 `&[Item]`，`ungroup_pending(index)` 可解开暂存组。`group`、`ungroup` 和 `rename_group` 用于管理分组。
- `save(dir)` 保存 JSON，包含 `ordered`、`pending`、`excluded` 和可选命名规则 `export_pattern`。没有暂存组时 `pending` 写成路径字符串数组，含暂存组时整列采用与 `ordered` 相同的项目结构。首次保存后，内容变化时会先将上次有效记录备份到 `.image_sorter.json.bak`，再用同目录临时文件替换正式记录。损坏记录会阻止常规保存，可通过编辑器的恢复提示处理。请避免多个实例同时写入同一工程。

### 资源和引用开发接口

- [资源索引](../src/project/references.rs)由 `project.references(image_root)` 按需构建，借用当前快照。用 `resources()` 获取按首次出现排序的 `ResourceId`，用 `positions(id)` 获取该资源的所有 `ImagePosition`。另一个图片根目录的同名文件不会命中。根目录来自当前工作区，调用方需保持一致，查询不解析别名或读取图片。
- `resource_count()` 统计独立资源，`occurrence_count()` 统计图片出现次数，两者都包括缺失、排除和归档项。`Lane::Archived` 表示归档位置，不接受普通拖放。`project.file_at(position)` 在当前排列解析相对路径，遇到越界或组容器返回 `None`。已复制的位置不能跨编辑或工程复用。
- `ReferenceIndex::from_panels` 可检查尚未写盘的候选排列。路径、分组和排除关系的检查独立于磁盘版本约束。对所有版本的磁盘记录须使用 `Project::from_json` 或正式打开入口。仅做顺序遍历的查找和缺失管理共用 `visit_images(None, …)`，只遍历普通面板。相册覆盖用 `visit_members` 包含归档。
- [引用编辑](../src/project/reference_edits.rs)按面板和严格递增的同层下标处理。`duplicate_references` 返回新卡片范围，`remove_references` 先验证全部成员仍有位置。两者成功后一次替换排列。[工作区](../src/editor/board/references.rs)更新焦点、选区和组路径，沿用一步历史。`has_repeated_references()` 按实际重复情况返回，版本 6 需要检查活动位置。
- 运行 `cargo test --locked --lib -- reference_edits exclusion excluding_in_an_album` 验证[最小窗口的编辑和确认流程](../src/editor/interaction_tests/reference_edits.rs)。
- 运行 `cargo test --locked -- archive` 验证归档管理、版本选择、刷新与备份恢复、相册冲突和撤销重做。
- 运行 `cargo test --locked --test references` 验证[目录身份、嵌套位置、排除互斥与大批量查询](../tests/references.rs)。运行 `cargo test --locked --lib -- candidate_references equal_references album_review missing_and_search` 验证读写保护、历史和各入口定位。

### 同目录会话开发接口

- 在编辑器中打开目录后调用 [`Editor::open_project(id)`](../src/editor/sessions.rs)。已打开的工程立即激活，未打开的工程异步读取。`Ok(())` 表示请求已接受，等待后续界面帧完成扫描和确认。通过 `active_project()` 查询前台 ID，`open_projects()` 按最近使用顺序遍历，包括前台。界面按会话创建顺序显示标签，切换时位置不变。
- 每次打开都分配新的 `SessionId`。切换只移动已有 [Board](../src/editor/board.rs)，保留选择、焦点、分组路径、历史、待保存状态和计时。卡片滚动按会话、面板和组路径定位。图片缓存按目录共享，查看、查找、拖放或对话框操作期间暂不切换。
- [打开与确认](../src/editor/confirmation.rs)核对同目录打开请求的发起会话，成功后才加入新工作区。默认或命名记录需要恢复时先按备份准备工作区，扫描及提示通过后再复核原文并恢复。打开目录时若一份记录不可用，可改选同目录其他工程。[刷新计划](../src/editor/subfolders.rs)和[缺失管理](../src/editor/maintenance.rs)绑定发起会话。根工程发现新图，相册只检查现有成员。
- `close_project(id)` 拒绝关闭含未保存修改的工程。关闭前台会回到最近使用的后台工程。退出或重新打开目录时列出所有未保存工程，选择保存时逐份复核。部分失败时保留窗口和编辑，重试只处理仍有修改的工程。
- [工程管理](../src/editor/projects.rs)在后台发现列表和扫描新根工程。复制直接使用当前快照，创建成功后用 `Board::created` 建立干净会话，避免重新扫描。改名在存储写锁内复核重名与保存基线。标签关闭弹窗只处理目标 ID。[本机偏好](../src/editor/preferences.rs)按目录记忆最近成功激活的命名工程。
- [工程树](../src/editor/projects/tree.rs)按来源 ID 将发现结果分组，保留名称顺序。展开状态只影响显示。工程栏的 Album 菜单以当前根工程为来源，提交目标仍在后台发现。[标签](../src/editor/projects/tabs.rs)按打开顺序显示，切换和关闭使用目标工程 ID。Reset order 使用前台会话。
- [多标签保存](../src/editor/saving.rs)汇总各会话的写入结果。Save all 和退出、打开目录时的批量确认共用 `save_all`。自动保存沿用各自的排序倒计时，界面按到期时间请求重绘，同一帧逐份写入。保存失败在对应 Board 留下错误信息，阻止下次自动写入，手动重试成功后清除。仅修改设置不启动倒计时。运行 `cargo test --locked --lib -- autosave save_all save_shortcut closing_background` 验证。
- 相册刷新将已核对的文件元数据交给[缓存](../src/editor/cache.rs)，不再读取其他标签的图片。运行 `cargo test --locked --lib album` 检查创建、移出、刷新、缓存、版本往返及撤销重做。
- 运行 `cargo test --locked --lib -- project_tabs project_picker` 检查标签、派生、新建、改名、关闭和恢复的 egui 交互。
- 运行 `cargo test --locked --lib session_tests` 验证[会话切换与保存](../src/editor/confirmation/session_tests.rs)，`cargo test --locked --lib same_folder_projects` 验证 egui 滚动状态，`cargo test --locked --lib completed_preview` 验证迟到的扫描计划被丢弃。

### 命名工程开发接口

[命名存储](../src/project/storage/named.rs)按[封装版本 1](project-format.md#命名工程封装版本-1)读写。所有接口使用图片根目录，`Project::save` 仍专用于默认工程。

- `ProjectList::discover(root)` 只读列举。首项为逻辑 Default，即使尚未保存也存在。其余有效项目取自命名记录。`recoverable` 只存可恢复命名工程的摘要，`issues` 按路径报告损坏、读取失败和来源异常。
- `NamedProject::create(root, name, kind, project)` 直接保存传入的排列快照。使用 `info().id` 获取稳定 ID。公共入口和 Default 在相册来源中分别表示为 `AlbumSource::Directory` 和 `AlbumSource::Root(ProjectId::Default)`。
- `NamedProject::open(root, id)` 加载指定记录，不隐式扫描。修改 `project` 后用命名工程自身的 `save()` 写回。不要用默认工程的全目录刷新为相册引入新成员。
- `NamedProject::change_source(source)` 与改名共用元数据写入流程，保留未保存排列。[移除](../src/project/storage/named/removal.rs)重查有效、可恢复及异常记录，将命名工程迁至独立目录。工作区只在成功后关闭标签。
- [批量解除归属](../src/editor/projects/removal.rs)只处理已确认的清单。打开的相册通过原会话写入，关闭的相册通过临时 NamedProject 写入。成功一项才推进一项，重试按剩余清单复查。最终迁出前在写锁内要求关联清单为空。运行 `cargo test --locked --lib project_management` 验证工程树、入口、刷新和移除。
- [追加到相册](../src/editor/projects/transfer.rs)使用打开标签的快照或后台读取的临时工作区。确认时通过 `NamedRecord::verify_current` 核对目标记录。相册撤销和重做恢复成员及子目录路径标记，根工程扫描设置仍独立。运行 `cargo test --locked --lib -- album_transfer album_addition` 检查追加和冲突处理。
- [命名恢复](../src/project/storage/named/recovery.rs)使用 `NamedRecovery::find(root, id)` 获取确认用快照。`info()` 提供备份中的工程信息，`missing()` 区分主记录缺失和损坏。取消时放弃快照。确认后调用 `restore()`，返回另存的损坏原文路径或 `None`。成功后用 `NamedProject::open` 重新建立保存基线。
- [身份和版本检查](../src/project/storage/header.rs)逐字段识别错误配对和不支持的版本，已识别的冲突在 JSON 截断时仍有效。两类工程在各自写锁内复用[字节核对与恢复](../src/project/storage.rs)。
- 运行 `cargo test --locked --test named_projects --test named_recovery` 验证独立读写、备份发现与恢复、并发保存、身份与路径校验、迁移和递归扫描。测试仅使用临时目录。

运行 `cargo test --locked --lib project::` 验证模型，使用 `cargo test --locked --doc project` 运行模块示例。

使用 `cargo test --locked --lib large_recursive_open_and_refresh -- --ignored --nocapture` 单独运行大目录测试。它在临时目录中创建 100 个子目录和 1 万个空图片文件，检查首次导入、保存后重开和移动文件后刷新，不测试图片解码。


运行 `cargo test --release --locked --lib measure_image_loading -- --ignored --nocapture` 比较新旧解码路径。使用合成的 4096 × 2730 JPEG 和 PNG，每项取五次中位数，包含文件读取、缩放和像素转换，不含排队、纹理上传或屏幕刷新。

[低优先级待考虑事项](low-priority.md) 收录了应用私有缩略图缓存、子工程继承和其他平台的系统缩略图等备选功能。

[跨平台设计记录](platform-notes.md) 整理了缩略图缓存、格式依赖、路径、配置和导出等平台差异，以及后续验证方法。
