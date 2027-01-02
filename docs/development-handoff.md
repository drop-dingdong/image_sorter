# 开发交接 · 18.7.1

## 新会话从哪里开始

在 **`feature/multi-project`** 已完成 **18.7.1 归档与恢复**。等待用户试用批量归档、恢复、相册冲突和兼容性提示。验收后进入 18.7.2 独立重新关联。

1. 读取 [协作约定](../AGENTS.md)、[设计原则](design-principles.md) 和 [路线图](roadmap.md)。
2. 核对当前分支。若克隆后只看到 `main`，运行 `git fetch origin refs/heads/feature/multi-project:refs/remotes/origin/feature/multi-project`，再用 `git switch -c feature/multi-project origin/feature/multi-project` 建立本地分支。已有本地分支时用 `git switch feature/multi-project`。切换前检查未提交修改。
3. 对照[现行格式](project-format.md)、[多工程设计](multi-project-design.md)和[待考虑事项](low-priority.md)。区分已确认规则与 Q21–29 暂定交互。

## 18.7.1 交付与验证

- [归档与恢复](user-guide.md#归档与恢复)从 Excluded 标题或卡片右键菜单进入。根工程与相册独立操作。归档和恢复均按原有顺序追加，支持筛选、批量选择和一步撤销。恢复到 Excluded 时展开面板并清除工作区引用筛选，让恢复的图片可见。
- [排列版本 6](project-format.md#版本选择与示例)仅用于含归档的工程，兼容同时存在的重复引用。最后一项恢复后按实际内容选回版本 1–5。首次归档提示保存兼容性。旧记录、命名封装和导出清单沿用原有规则。
- 归档成员保留在刷新与引用索引中，缺失数单列。Reset order 保留归档。首次继承子目录默认记录时把范围内的归档图片放入父工程 Excluded 并提示。相册引用增加 Arch 标记和 Archived 筛选。两种提交默认跳过目标归档项，明确恢复后进入 Pending。
- [交互回归](../src/editor/interaction_tests/archive.rs)和[提交测试](../src/editor/interaction_tests/album_transfer.rs)覆盖取消、筛选、刷新、缺失、保存重开、重置、冲突及撤销重做。Linux 常规测试 328 项通过，默认忽略 3 项。优化构建库测试含这 3 项共 298 项通过。格式、严格 Clippy、Rust 1.94.0 全目标编译、调试构建、X11 窗口测试和 Rust 文档均通过。用示例副本在 800 × 540 的 Xvfb 窗口核对批量归档、单项恢复、缺失计数、撤销重做、刷新和四类图片的复制预览。[导出回归](../tests/references.rs)确认两种布局均不复制归档图，导出记录重开后无归档。未升级依赖或工具链。用户实机体验待反馈。

## 18.6.3 交付与验证

- [根工程状态栏](../src/editor/projects/album_view/controls.rs)将相册名、重读、引用筛选、添加和复制入口、关闭显示放在 Images / Selected 左侧。暂不增加第二行。窄窗口先缩短 Add 和状态，名称悬停显示完整信息。顶部 Album 仍能另选目标。
- [引用筛选](../src/editor/projects/album_view/filter.rs)保留实际面板位置，组有任一匹配即显示，选择组仍包含全部内容。筛掉的卡片不参与后续选择。Find images 继承引用筛选，按单图匹配。Directory images 叠加路径筛选并保留隐藏的勾选。
- [确认页](../src/editor/projects/transfer/review.rs)默认切换到目标。取消勾选可在后台追加，成功后在当前窗口记住选择。目标仍独立保存和撤销。工程格式、依赖和工具链要求不变。
- Linux 常规测试 316 项通过，默认忽略 3 项。优化构建库测试含这 3 项共 288 项通过。格式、严格 Clippy、Rust 1.94.0 全目标编译、调试构建、X11 窗口测试和 Rust 文档均通过。用示例副本在 800 × 540 窗口验证 Not in album 和后台添加，确认匹配数与选择更新，未保存时原图和记录字节不变。首次 Windows 检查失败，未能获取失败日志。[同一提交三平台复核](https://github.com/drop-dingdong/image_sorter/actions/runs/53232458975)均通过，含 Windows 打包验证。
- 用户实机验收通过。保留根工程筛掉卡片时取消选择、清除筛选不自动恢复的行为。已记录[相册底栏、连续提交和工程锁的讨论结论](multi-project-design.md#1863-体验后确定的交互方向)，本轮暂不改动这些功能。

## 18.6.2 交付与验证

- 先修正引用 Tooltip 的宽度。分隔线按实际内容绘制，图片在引用文字排版后居中。用户复测确认此前 Add to album 标记未更新是视觉误判，此项关闭。
- [添加图片与复制排列](user-guide.md#向已有相册追加图片)共用相册选择、预览与确认。按路径批量或逐项决定新增、增加引用和恢复排除，按来源顺序构造目标 Pending。保留未保存编辑，确认时复核目标并记一步历史。新建相册也可明确选择保留重复位置。
- [模型](../src/project/album.rs)对完整候选排列做校验，已有记录和备份都沿用原格式规则。[交互测试](../src/editor/interaction_tests/album_transfer.rs)覆盖复制、逐图选择、整批恢复、移除空组、缺失、暂存组、来源排除项、撤销重做、取消、外部写入冲突和保存重开。
- Linux 常规测试 312 项通过，默认忽略 3 项。优化构建库测试含这 3 项，共 284 项通过。格式、严格 Clippy、Rust 1.94.0 全目标编译、调试构建、X11 窗口测试和 Rust 文档均通过。另在 800 × 540 的 Xvfb 窗口用示例副本检查浮窗宽度、混合冲突、恢复排除项、Pending 预览与整批撤销重做。关闭自动保存且未手动保存时原图和记录字节不变。未升级工具链或依赖。用户实机验收通过，保留仅在本批与目标排除项冲突时显示 Restore excluded 的行为。[远端检查](https://github.com/drop-dingdong/image_sorter/actions/runs/53153910637)中 Linux 通过，Windows 重试通过，macOS 取消。

## 18.6.1 交付与验证

- [查看相册引用](user-guide.md#查看相册引用)按来源列出可用相册。根工程从 Album 菜单进入，公共入口从 Directory images 进入。前者在会话内记住目标，后者保留筛选与勾选。两者都只读，不额外打开标签，不改变选择、历史或保存格式。
- [引用视图](../src/editor/projects/album_view.rs)按工程 ID 合并列表和打开的标签，优先使用当前内存排列。关闭的相册只读磁盘快照。返回来源、刷新、关闭目标或点 Reload 时重建位置表。来源编辑、撤销和重做清空分组缓存。无法读取或归属改变显示未知。没有文件监听。
- [交互回归](../src/editor/interaction_tests/album_view.rs)覆盖两种来源、嵌套组去重、已排除成员、切换或关闭目标、未保存编辑、撤销重做、读取失败及刷新恢复。[远端检查](https://github.com/drop-dingdong/image_sorter/actions/runs/53120620717)三平台通过，Windows 首次测试失败后同一提交重跑通过，未能获取首次失败日志。
- Linux 常规测试 304 项通过，默认忽略 3 项。优化构建库测试含这 3 项，共 276 项通过。格式、严格 Clippy、Rust 1.94.0 全目标编译、调试构建、X11 窗口测试和 Rust 文档通过。另在 800 × 540 的 Xvfb 窗口用示例副本核对两个入口、长名称、勾选保留、悬停、重读与隐藏。原图及工程记录字节不变。未升级工具链或依赖。用户确认引用标记、组覆盖、Duplicate 更新、相册切换和未分配相册显示，反馈 Tooltip 过宽。

## 18.5.3 交付与验证

- [排除确认](user-guide.md#排除重复使用的图片)展示每张图片拖入数与总数。保留其他位置时，无剩余位置的图片仍排除一次。全部排除会清理跨面板、同名组、嵌套组和暂存组内的全部相关位置。取消不改排列，确认只记一步历史。保存仍按剩余排列选择版本。
- [工作区](../src/editor/board/references.rs)用原排列重算浏览路径，撤销恢复组结构、选择和焦点。[状态栏](../src/editor/status.rs)和扫描预览在缺失路径数与位置数不同时显示两者。相册移出、右键移除单次引用和组卡片禁止直接排除的规则未改。
- Linux 常规测试 299 项通过，默认忽略 3 项。优化构建库测试包含这 3 项，共 271 项通过。格式、严格 Clippy、调试构建、Rust 文档和 X11 窗口测试通过。另在 800 × 540 的 Xvfb 窗口用示例副本验证取消、两种排除选择、撤销重做、保存及备份，原图字节不变。Rust 1.94.0 全目标编译检查通过。本轮未升级工具链或依赖。
- 用户确认全部体验项目通过。[三平台检查](https://github.com/drop-dingdong/image_sorter/actions/runs/53087248140)通过。Missing 按图片折叠和混合排除确认汇总已记入[低优先级建议](low-priority.md#1853-验收后的低优先级建议)。

## 18.5.2 交付与验证

- [用户操作](user-guide.md#在同一工程中重复使用图片)覆盖 Ordered 和 Pending 的单图、组和多选。[工作区](../src/editor/board/references.rs)更新焦点、选择和空组回退。[模型](../src/project/reference_edits.rs)整批编辑，移除后每个资源至少保留一个位置。
- 首次复制前提示保存与自动保存的兼容性。[排列版本 5](project-format.md#版本选择与示例)仅用于实际重复，旧格式继续拒绝重复路径。默认和命名记录、轮换备份、显式恢复、撤销重做、追加新图、两种导出布局及副本重开均有测试。没有修改命名封装或导出清单版本。
- 相册移出与缺失清理按资源确认全部位置。现阶段 Relink 只接受单一引用的 Pending 候选。新建相册遇到重复选择时提示并平铺去重。向已有相册追加会列出选择内重复和目标已有位置。继承子目录默认记录时提示并只取每张新增图的第一次出现。
- 用户确认六项体验均通过。相册中 Remove reference 直接移除所选位置，Remove from album 会提示对应图片的全部位置数量。[兼容性修复的三平台检查](https://github.com/drop-dingdong/image_sorter/actions/runs/53080218438)已通过。Images 和 New 已按资源计数。
- Linux 本地常规测试 292 项通过，默认忽略 3 项。优化构建库测试含这 3 项，共 264 项通过。格式、严格 Clippy、调试构建、X11 窗口测试和 Rust 文档生成通过。另在 800 × 540 的 Xvfb 窗口使用示例副本，右键复制、确认、撤销、重做、保存后验证版本 5、旧记录的原始备份及原图字节。用户实机体验待反馈。

### 18.5.2 本地构建兼容性

用户反馈打包时在 `Project::inspect_paths` 的 `!active` 处遇到 E0282。[原提交的三平台 CI](https://github.com/drop-dingdong/image_sorter/actions/runs/52952390402) 使用稳定版 Rust，未覆盖不同编译器的类型推断差异。在 Rust 1.94.0 上用 `cargo +1.94.0 check --locked` 对照验证，原提交在第 231 行复现相同错误，显式标注闭包参数 `active: bool` 后通过。修复不改变排列校验和磁盘格式。Linux 上使用 Rust 1.101.0 通过常规测试、格式检查、严格 Clippy、打包及解包后的 X11 窗口测试。

## 18.5.1 交付与验证

- [引用索引](../src/project/references.rs)以图片根目录和相对路径识别资源，按面板、组路径和末级下标记录位置。内存候选排列支持 Ordered 和 Pending 重复引用。Excluded 每个资源至多一次，且与前两者互斥。详见[开发接口与测试命令](architecture.md#资源和引用开发接口)。
- [查找与预览](../src/editor/viewer.rs)、[缺失定位](../src/editor/maintenance.rs)和[相册追加预览](../src/editor/projects/transfer.rs)共用位置规则，保留同一资源的所有位置。按文件头筛选时每条路径只读一次。索引随查询释放，无全局资源库或额外记录。
- [公开接口测试](../tests/references.rs)覆盖同名组、跨面板重复、目录间隔离、同目录多工程、越界位置和一万资源两万位置。[兼容测试](../src/project/compatibility_tests.rs)验证版本 1–4 的读写、扫描与导出拒绝重复路径。相同引用互换不产生编辑，单次移动可撤销重做。
- Linux 本地常规测试 281 项通过，默认忽略 3 项。优化构建库测试含这 3 项，共 256 项通过。格式、严格 Clippy、调试构建、X11 窗口测试和 Rust 文档生成通过。
- 本轮无新增界面命令或格式升级。可在示例副本中复核查找、Missing 的位置和 Add to album 已有成员提示。首次开放重复引用编辑前需检查新旧记录、升级提示、备份恢复、刷新、撤销、排除与导出，防止写出尚不能完整处理的记录。

## 18.4.4–6 交付与验证

- 18.4.4 的 [Projects](../src/editor/projects/tree.rs) 展示两层来源树，展开与当前工程独立。顶部放目录操作，行内打开或切换，下方标出当前工程并保留复制、改名、变更来源和移除。用户已说明复制与改名属于同一项布局反馈。
- 18.4.5 将根工程的新建与追加放在 **Album** 菜单，**Reset order** 独立放在工程栏。公共入口继续使用 **Projects → Directory images**。[标签](../src/editor/projects/tabs.rs)按打开顺序显示，当前项加蓝框。刷新启动帧沿用工作区的输入锁定和透明度。
- 18.4.6 在逐个改来源之外提供 **Unassign all…** 和二次确认。[批量操作](../src/editor/projects/removal.rs)只保存各相册来源，部分成功后取消保留已完成的变更。重试只处理剩余项，最终迁出前在写锁内复查。记录格式不变。
- 运行 `cargo test --locked --lib project_management` 验证折叠树、菜单 Esc、单标签及多标签用按钮和 F5 刷新、预览后新增关联、需恢复的备份、部分失败重试与后台标签历史。初测发现卡片切换后偏移 1 像素，关闭按钮改为 20 × 20 后原位置断言通过。
- Linux 本地常规测试 272 项通过，默认忽略 3 项。优化构建库测试含这 3 项，共 252 项通过。格式、严格 Clippy、调试构建、X11 窗口测试和 Rust 文档生成通过。因涉及命名存储，推送按 [CI 策略](packages.md#ci-何时生成测试包)自动验证三平台打包。
- 800 × 540 的 Xvfb 窗口使用示例副本，检查多个根工程、长相册名、目录操作和当前工程分区。实际移除命名根工程后，两份关联相册归入 Unassigned，核对根记录迁出、相册排列保留、无关相册记录和原图字节未变。
- 用户已确认 18.4.4–6 通过验收。[远端 CI](https://github.com/drop-dingdong/image_sorter/actions/runs/52923858197) 三平台测试、打包和解包验证通过。标签对齐、第二行按钮分组、批量解除归属的视觉分隔、提交后跳转偏好已记入[低优先级清单](low-priority.md)。

## 18.4.3 交付与验证

- [Add to album](user-guide.md#向已有相册追加图片)可从根工程选择或公共入口发起，每次只选一个归属匹配的相册。按来源次序展开图片，在 Pending 末尾选中新增项并激活目标。现有格式 1–4 保持路径唯一。重复项列明面板、位置与路径，提交混合批次需明确选择只加新图。缺失路径可经预览加入。
- [预览与提交](../src/editor/projects/transfer.rs)使用打开标签的当前排列，关闭的目标先在后台准备，取消即丢弃。确认时核对目标会话、归属、排列与记录原文。写入磁盘沿用原有手动和自动保存流程。来源工程的排列、历史与选择保留。
- [历史](../src/editor/board.rs)区分相册追加、移出与普通编辑。撤销追加会移走对应缺失状态，重做用最近一次核对结果。相册首次接收子目录路径时引入的路径标记随快照恢复，根工程扫描设置仍独立。运行 `cargo test --locked --lib -- album_transfer album_addition` 可复核[追加交互](../src/editor/interaction_tests/album_transfer.rs)和[成员校验](../src/project/album.rs)。
- 800 × 540 的 Xvfb 窗口使用临时示例副本，向关闭的相册提交一张已有图和一张新图。预览显示已有图在 Pending 的位置，确认只追加新图。撤销、重做、保存后检查主记录和备份，来源和原有图片字节不变。
- Linux 本地常规测试 266 项通过，默认忽略 3 项。优化构建库测试含这 3 项，共 246 项通过。格式、严格 Clippy、调试构建、X11 窗口测试和 Rust 文档生成通过。
- 首次全量测试时 `settings_alone_prompt_on_exit_and_switch_without_rescheduling_autosave` 有一次未读到预期导出规则。未修改实现，单独复测 50 次、全套重跑和另三轮并行库测试均通过，原因尚未确认。若复现，检查切换请求保存后确认窗口中的错误信息。
- 本轮增加了命名存储的只读复核方法，按 [CI 策略](packages.md#ci-何时生成测试包)自动触发三平台测试及打包。[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52895281506)的 Linux、Windows 和 macOS 测试、打包和解包验证均通过。

## 上轮验收与下一步

用户已确认 18.4.3 验收通过，结果基本符合预期。同意在进入 18.5.1 前完成上述三步调整。

用户已确认 18.4.2 的五项体验全部通过，包括公共入口、变更归属、保留未保存编辑、重置和移除根工程。[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52885288704)三平台测试和打包通过。重置入口、批量解除归属和刷新闪烁已在 18.4.5–6 处理。

用户已确认 18.4.1 全部体验项目通过，包括[从根工程创建相册、移出成员与独立刷新](user-guide.md#建立相册和移出成员)。[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52773896807)的 Linux、Windows 任务通过，macOS 任务取消。

18.3.3 的[远端验证](https://github.com/drop-dingdong/image_sorter/actions/runs/52739438610)三平台通过。用户实机确认 Ctrl+S 只保存当前工程，Save all 保存两个工程，后台自动保存标记消失。单标签关闭提示对应工程名，切换目录和退出汇总未保存工程、记录路径与排列差异。单标签关闭摘要、关闭最后一个工程后保留目录已记入[候选清单](low-priority.md)，不改变本轮计划。

## 发布基线

| 项目 | 17.8 交接时的状态 |
| --- | --- |
| 公开版本 | [v0.2.0-beta.1](https://github.com/drop-dingdong/image_sorter/releases/tag/v0.2.0-beta.1)，MIT，GitHub Pre-release |
| 源码 | [e38b041](https://github.com/drop-dingdong/image_sorter/commit/e38b0416006ff9c1217033af8d1805d8f67032d6)，新分支从此提交开始。原开发分支为 `feature/project-editor` |
| 发布验证 | [主分支 CI](https://github.com/drop-dingdong/image_sorter/actions/runs/52305415772) 三平台通过，[预发行附件](https://github.com/drop-dingdong/image_sorter/actions/runs/52309675889) 已核对。公开下载的三个包均通过 SHA-256 检查 |
| 历史版本 | [v0.1.0](https://github.com/drop-dingdong/image_sorter/releases/tag/release) 仍保留。新版已移除旧实现，旧参数 `--legacy` 仅给出迁移提示并退出 |

程序版本、工程排列版本（公开版 1–4，开发分支 1–5）和导出清单版本（1–2）分别管理。核对测试包时还要看 `BUILD.txt` 中的提交。开发分支的程序版本可能暂时与公开版相同。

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

用户允许按需升级 Rust 工具链、包或库。升级时同步更新相应配置、锁文件及受影响的构建说明，在交接中注明版本变化、原因、兼容性和验证结果。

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
- 低优先级事项仍需逐项评估。物理删除和跨工程完整排列提交尚未开放。
