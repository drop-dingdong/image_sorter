# 跨平台设计记录

供图片加载、缓存和发布时查阅。当前开发验证环境为 Linux，Windows 和 macOS 的候选接口尚未集成。每次引入平台分支时，请补充适用范围、失败时的行为、测试环境和结论。

## 13.1 与 13.2 已实现的共同路径

- [扫描器](../src/project/scan.rs)按扩展名发现文件，不在扫描时解码。工程以 UTF-8 相对路径识别文件，分隔符统一为 `/`，区分大小写。保留用户的原始名称和字节。当前不跟随符号链接。
- [解码器](../src/editor/decode.rs)按文件头读取 JPEG、PNG、WebP、BMP、GIF 和 TIFF。动画只显示首帧，多页 TIFF 只显示第一页。适合直接缩小的顺序 RGB JPEG 优先使用 `jpeg-decoder` 缩放，其余走 `image`。解码器配置的 256 MiB 限制不等于程序的内存上限。单个格式的临时缓冲、并发解码和显存仍需单独测量。
- [内存缓存](../src/editor/cache.rs)按工程代次、相对路径和尺寸分类。缩略图最长边 192，大图 3072，均受图形设备的纹理尺寸上限约束。打开或刷新工程时丢弃旧缓存，切换项目后忽略迟到的结果。
- 工程版本 4 标识使用了新增扩展名。各平台即使缺少某种解码器，也应保留记录、分组和原文件复制能力。不可用的预览与磁盘上的文件缺失须分别提示。

## 13.3 系统缩略图和磁盘缓存候选方案

当前程序没有读写系统缩略图或自己的磁盘缩略图。下面是待实现的设计。

| 平台 | 只读查询的候选接口 | 程序私有缓存候选位置 | 重点验证 |
| --- | --- | --- | --- |
| Linux | [Freedesktop 缩略图标准](https://specifications.freedesktop.org/thumbnail-spec/latest/)，在 XDG 缓存目录下查找 `thumbnails` | `$XDG_CACHE_HOME/image_sorter`，缺省为 `~/.cache/image_sorter` | KDE 和 GNOME 的本地文件 URI、中文及空格转义、修改时间、尺寸分档、无缓存的桌面 |
| Windows | [IThumbnailCache::GetThumbnail](https://learn.microsoft.com/en-us/windows/win32/api/thumbcache/nf-thumbcache-ithumbnailcache-getthumbnail)，优先 `WTS_INCACHEONLY` | `FOLDERID_LocalAppData` 下的应用目录 | 工作线程初始化 COM、释放系统图像资源、透明通道、云占位文件、UNC 路径 |
| macOS | [Quick Look Thumbnailing](https://developer.apple.com/documentation/quicklookthumbnailing) | 用户域的 `cachesDirectory` 下的应用目录 | 异步回调、取消、沙箱授权和 Retina 比例。接口可能实际生成图片，未确认成本前可跳过该步骤 |

### 接入顺序和有效性

1. 保留内存命中路径。在后台线程检查源文件仍可访问，使用绝对路径查询系统缓存。不要把同名文件或不同工程的相对路径混在一起。
2. Linux 首选满足目标尺寸的最小分档。按标准构造文件 URI 和缓存名，验证 PNG 内的 `Thumb::URI`、`Thumb::MTime` 和可用的文件大小。系统缓存缺失、过期、损坏、来源不符或分辨率不足时继续尝试私有缓存，避免写入系统目录。
3. 私有缓存键应涵盖源位置、精确修改时间、文件大小、请求尺寸、方向处理策略和缓存格式版本。需要处理时间精度不足、同名替换及网络卷。提供跳过缓存重新解码的操作。不要把缓存文件写进图片目录、导出清单或排序记录。
4. 缓存未命中时使用现有受限解码器。只缓存成功的像素结果，临时文件与目标在同一文件系统内，写入失败仍允许查看。限制磁盘占用，支持清理和禁用。缩略图可能泄露已删除原图的内容，需要说明保存位置和清理方式。
5. 系统缩略图只能作为预览来源。大图仍从原文件加载，导出仍按字节复制原文件。系统缓存若缺失原始尺寸或使用了不同的 EXIF 方向，先校验尺寸和方向，避免切到高清时画面旋转或跳动。

## 其他平台差异

| 主题 | 当前行为 | 后续决策与测试 |
| --- | --- | --- |
| AVIF、HEIC/HEIF | 当前构建没有对应解码器。`image` 的 `avif` 功能只提供编码，`avif-native` 需要额外依赖 | 评估 dav1d、libheif、Windows Imaging Component 和 Apple Image I/O。验证部署、许可证、色彩、透明度、方向和缺失编解码器时的行为，再决定是否加入统一扩展名列表 |
| 配置路径 | [偏好设置](../src/editor/preferences.rs)使用 XDG 配置路径或 HOME | Windows 采用 Known Folders，macOS 采用 Application Support。迁移已有偏好时只在新位置为空时读取旧文件 |
| 中文字体 | [字体发现](../src/editor/fonts.rs)支持环境变量、Fontconfig 与若干系统路径 | Windows 评估 DirectWrite，macOS 评估 Core Text。验证字体集合索引、中文文件名、输入法和高 DPI |
| 路径与时间 | [排序](../src/project/sort.rs)依赖文件系统提供的创建时间和修改时间 | 测试无创建时间的文件系统、大小写碰撞、Unicode 规范化、Windows 保留名、长路径、非 UTF-8 路径和目录联接。避免自动合并两个不同记录 |
| 保存与导出 | [保存](../src/project/storage.rs)同目录暂存并检查旧内容。[导出](../src/project/export.rs)在 Linux 使用 NOFOLLOW 和 RENAME_NOREPLACE，其他平台发布前复查后调用 rename | 其他平台的复查与重命名之间存在竞态。发布前应验证平台原子拒绝覆盖能力、文件占用、只读目录和中途取消，绝不能默默覆盖已有目标 |
| 图形与输入 | eframe 默认启用 Wayland，Linux X11 单独启用 `eframe/x11` | 分别测试 X11、Wayland、Windows 和 macOS。检查快捷键修饰键、滚轮方向、触控板、高 DPI 及最大纹理尺寸 |

## 发布前检查

使用同一份含中文、空格、同名文件、损坏文件和多种格式的工程，在各平台进行打开、重排、保存、重开、平铺及分层导出。核对相对路径、排序和字节内容。缓存测试分别记录冷启动、系统命中、私有缓存命中、修改原图、缓存损坏和无写权限时的表现。区分首次可见时间、高清替换时间和纯解码耗时。
