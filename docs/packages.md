# 原生测试包与验收

## 下载及核对

在 [v0.2.0-beta.1 发布页](https://github.com/drop-dingdong/image_sorter/releases/tag/v0.2.0-beta.1) 下载系统对应的压缩包和 `SHA256SUMS.txt`。校验文件中每行包含一个 SHA-256 值和对应的文件名。请对解压前的文件计算摘要，替换下列示例中的文件名。

| 系统 | 命令 |
| --- | --- |
| Linux | `sha256sum 文件名.tar.gz` |
| Windows PowerShell | `Get-FileHash .\文件名.zip -Algorithm SHA256` |
| macOS | `shasum -a 256 文件名.zip` |

核对摘要时忽略字母大小写。若不一致，先核实提交和文件名，重新下载。摘要可检测下载是否完整，不能代替发布者签名。

解压目录包含程序、中文快速说明 `README.txt`、中英文手册 `user-guide.md` 和 `user-guide.en.md`、示例工程 `test_dir`、构建信息 `BUILD.txt`、MIT 许可证 `LICENSE` 和第三方许可说明 `THIRD-PARTY.txt`。程序的 **Help** 底栏显示 Cargo 版本。命令行参数 `--version` 或 `-V` 在初始化图形界面之前输出相同版本并退出。Windows 图形程序请直接看 Help，自动化测试通过管道捕获输出。

## 兼容性与验收范围

- **Linux x86-64** 在 Ubuntu 24.04 上构建。运行时需要兼容的 glibc、图形桌面、OpenGL 和相应的 X11 或 Wayland 库。中文显示需要系统字体。CI 在 Xvfb 中从解压目录启动，打开含空格的测试目录，保存并核对中文文件名。Wayland、输入法和桌面缩放仍需实机验证。
- **Windows x64** 在 Windows Server 2025 上用 MSVC 构建。优化构建使用图形子系统。测试包没有发布者签名，Microsoft Defender SmartScreen 可能显示“无法识别的应用”和“发布者未知”。请核实来源和校验值，无法确认来源时不要运行。请在普通桌面双击启动，确认没有多余的控制台窗口，并检查中文路径和保存。若提示缺少 VCRUNTIME 运行库，可从微软获取 x64 版 Visual C++ Redistributable。
- **macOS Apple 芯片（实验性支持，未经人工验收）** 在 macOS 26 上创建应用包，使用 ad hoc 签名。工作流解压后通过 codesign 核对签名，并运行包内程序查询版本。没有 Developer ID 签名或公证，不能据此认定 Gatekeeper 放行或 Finder 启动已经通过人工验收。暂未提供 Intel 版本。

首次使用请选择测试目录。打开、排列、保存、关闭后重开，核对分组和顺序，再导出到新目录。原始文件名和原图应保持不变。可先复制随附的 `test_dir` 练习操作，见[中文使用手册](user-guide.md)。

## 从源码建立测试包

在本机的 Git 检出目录中准备稳定版 Rust、Git、Python 3.12 或更新版本及[平台构建依赖](../.github/workflows/ci.yml)。macOS 使用系统自带的 ditto 和 codesign。Linux、macOS 运行 `python3 scripts/package.py`，Windows 运行 `python scripts/package.py`。脚本面向原生编译，使用默认功能和锁定的依赖，不支持交叉打包。

[打包脚本](../scripts/package.py)从 Cargo 读取版本和输出目录，暂存程序、随附文本和 Git 当前提交中的 `test_dir`。示例不包含本地未提交的文件。在临时目录解压并逐文件比对后，检查成品版本。全部通过后才将压缩包及相应的 `.sha256` 文件写入 Cargo 目标目录的 `packages/`。同版本、同平台的本地测试包会被替换。未提交变更会在构建信息中标明。

## CI 何时生成测试包

- 开发分支日常推送和拉取请求保留三平台常规测试。Linux 验收可同步源码后运行 `cargo run --locked --release`。
- 开发分支推送按整次推送的差异判断。构建依赖、工作流、打包脚本、窗口启动测试、指定平台相关模块或 Rust 平台条件变动会触发三平台打包。具体路径见 [Select native package checks](../.github/workflows/ci.yml)。无法取得比较基线时也完整打包。
- 需要 Windows 实机验收时，在 **Actions → CI → Run workflow** 选择分支及 `windows`。重要阶段完成时选择 `all`。手动入口的选项取决于默认分支上的工作流版本。可用 GitHub CLI 指定实现新选项的分支，例如 `gh workflow run ci.yml --ref feature/multi-project -f packages=windows`。
- 推送到 main 始终生成三平台包。准备预发布时使用同一提交在 main 上推送或手动选择 `all` 的成功运行。

CI 上传的已验证压缩包保留 30 天。工作流只有读取仓库的权限，不创建标签、不修改 Releases。面向公众发布前仍应复核项目与依赖授权、签名方案、兼容范围及各桌面实测情况。

## 准备预发行附件

[准备预发行附件](../.github/workflows/prepare-prerelease.yml)仅由维护者在 `main` 手动运行，独立于只读 CI。先确认 `main` 的 CI 成功，建立与 Cargo 版本对应的标签和 GitHub 预发行草稿。在工作流中填写该次 CI 的运行编号。工作流检查分支、提交、标签和草稿状态，按三个平台的文件名下载原包，核对 GitHub 记录的摘要，再上传原包和 `SHA256SUMS.txt`。工作流不会覆盖同名附件，也不会公开草稿。发布前需复核附件和说明。
