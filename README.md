# Image Sorter

一个用拖放整理图片的桌面工具。把图片排成想看的顺序，按主题建组，再把组拖进其他组。下次打开目录可以接着整理，新加入的图片会单独标出。

**Save order** 将默认工程的顺序和分组保存在图片目录的 `.image_sorter.json` 中，保留原图和原文件名。需要在其他软件中按顺序浏览时，再用 **Export** 生成带编号的副本。

[中文使用手册](docs/user-guide.md) · [English guide](docs/user-guide.en.md) · [观看完整操作演示（GIF，约 60 秒，32.3 MiB）](process.gif?raw=true)

[![Image Sorter 打开示例工程，左侧为已排序的图片和组，右侧为待排序与排除区](docs/screenshots/workspace.png)](process.gif?raw=true)

## 下载测试版

打开 [v0.2.0-beta.1 公开测试版](https://github.com/drop-dingdong/image_sorter/releases/tag/v0.2.0-beta.1)，在 **Assets** 中选择对应平台的程序包。Linux 下载 `linux-gnu.tar.gz` 结尾的文件，Windows 选择 `windows-msvc.zip`，Apple 芯片的 Mac 选择 `apple-darwin.zip`。GitHub 自动生成的 **Source code** 仅含源码。

请[核对校验值](docs/packages.md)并完整解压。程序界面使用英文，按 **F1** 查看操作和版本。

| 平台 | 启动方式 | 注意事项 |
| --- | --- | --- |
| Linux x86-64 | 在解压目录运行 `./image_sorter` | 在 Ubuntu 24.04 构建，支持 Wayland 和 X11，旧系统可能缺少运行库 |
| Windows x64 | 双击 `image_sorter.exe` | 未做发布者签名，SmartScreen 可能提示“无法识别的应用”和“发布者未知” |
| macOS Apple 芯片 | 打开 `Image Sorter.app` | **实验性支持，未经人工验收**。仅有临时签名，未公证，系统可能阻止运行 |

只使用可信来源的包。若无法核实来源，请勿运行。此前的[历史版本](https://github.com/drop-dingdong/image_sorter/releases/tag/release)仍可单独下载。

## 用示例试一试

1. 把 [test_dir](test_dir) 连同隐藏文件复制到可写位置。在 **Folder** 输入副本路径并点击 **Open**。演示从未排序的目录开始，示例工程保留了演示结束时的结果。
2. **Ordered** 顶层有 9 张单图和 2 个组，展开后共 13 张图。单击图片预览，左右键翻页，Esc 返回。单击组进入，点击 **Up** 返回上层。**Pending** 中两个空文件显示 **Invalid**，可用来观察读取失败的提示。
3. 拖到卡片边缘改变顺序，拖到卡片中央成组。用 **Ctrl+Z** 撤销。点击 **Save order** 后重新打开，确认顺序已保存。后续有新图时用 **Refresh**，可保留未保存的编辑和撤销历史。
4. 比较同一张图的两种输出。**Flat** 把组名放进文件名，得到 `export/05_Group_1_01_group_00.png`。**Folders** 把组变成子目录，得到 `export_1/05_Group_1/01_group/00.png`。再次导出请用 **Find free name** 选择可用目录。

开发分支支持[同一目录里的多份排列](docs/user-guide.md#同一目录里的多份排列)。用 **Projects → Duplicate project** 复制当前排列，通过标签切换。**Save all** 可保存所有有改动的工程，**Auto-save** 也会处理后台标签。根工程选图后可用 **Album → New album** [建立独立相册](docs/user-guide.md#建立相册和移出成员)，或[向已有相册追加图片](docs/user-guide.md#向已有相册追加图片)。**Add to album** 按图片添加，**Copy arrangement** 保留分组和重复位置。用 **Album → Show album references** [查看相册引用](docs/user-guide.md#查看相册引用)，核对单图位置和组内覆盖数。在根工程底部可按引用情况筛选，直接向正在查看的相册提交，也可选择提交后留在根工程。**Projects** 按来源列出相册，支持[管理归属](docs/user-guide.md#公共入口与相册归属)和[移除工程](docs/user-guide.md#重置排列和移除工程)。公开测试版 v0.2.0-beta.1 仍使用单一默认工程。

开发分支还支持右键 **Duplicate**，让同一张图[在同一工程中出现多次](docs/user-guide.md#在同一工程中重复使用图片)。在 **Excluded → Archive** 可[归档与恢复](docs/user-guide.md#归档与恢复)图片，保留原图和成员记录。无归档且有重复引用时使用排列版本 5，有归档时使用版本 6。公开测试版无法打开这两种版本。

备份时请一并保留原图、子目录、默认排序记录及命名工程的隐藏目录 `.image_sorter/`。`.image_sorter.json.bak` 只保存上一份有效记录。详见[工程格式和恢复说明](docs/project-format.md)。

## 从源码运行

安装稳定版 Rust 和 Cargo，准备[对应平台的构建依赖](.github/workflows/ci.yml)，在仓库根目录执行 `cargo run --locked --release`。运行 `cargo test --locked` 检查代码。

[开发交接](docs/development-handoff.md) · [开发路线图](docs/roadmap.md) · [代码结构与回归检查](docs/architecture.md) · [跨平台记录](docs/platform-notes.md) · [后续备选功能](docs/low-priority.md)

## 许可与致谢

本项目采用 [MIT 许可证](LICENSE)。在 **Help** 中点击 **License** 可离线查看全文，点击 **GitHub** 可打开项目仓库。第三方依赖和字体适用各自的许可，见测试包中的 `THIRD-PARTY.txt`。

拖放与成组的灵感来自 iOS 的应用排列和 Android 版 Firefox 的标签页分组。示例图片由 ChatGPT 生成，ChatGPT 和 DeepSeek 协助了 egui 相关开发。
