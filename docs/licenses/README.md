# 第三方许可文本来源

打包时优先收集各依赖自带的许可证、声明和字体授权文件。部分已锁定的依赖仅在上游仓库提供文本，以下补充材料随源码保存，构建时无需联网查询。

- Apache-2.0、BSL-1.0、CC0-1.0 的通用文本来自 Debian 的 `/usr/share/common-licenses`。BSL-1.0 指 Boost Software License。
- `pulp-wasm-simd-flag` 使用 [pulp 仓库的 MIT 许可证](https://github.com/sarah-quinones/pulp/blob/5eb07fd7b68edf0a5e19f71737d315f72a510295/LICENSE)。
- `simd_helpers` 使用[上游 MIT 许可证](https://github.com/lu-zero/simd_helpers/blob/5ef414be0dc782df1de66beed71f8db25742cb8e/LICENSE)。
- Apple 平台上的 `objc2` 系列提供[原 MIT 文本](https://github.com/madsmtm/objc2/blob/4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt)及[后续版本的授权说明](https://github.com/madsmtm/objc2/blob/8852b424193ca41602281b3d7540d7c8ed51e49a/LICENSE.md)。[dispatch 0.2.0](https://github.com/SSheldon/rust-dispatch/blob/82d6c7a5b75dc0c71c3f46f87bb6c16a476f7748/Cargo.toml) 声明作者 Steven Sheldon 和 MIT 许可，未单独附文，使用同一作者的 MIT 文本。

更新 Cargo.lock 后请重新核对目标平台的依赖、作者和许可范围。生成的清单基于 Cargo 元数据，也可能包含只在构建中使用的依赖。
