# Rune 补丁许可证

知几在根工作区的 `[patch.crates-io]` 中，把下列配套补丁直接锁定到 Rune 的同一个 Git 提交。Cargo 不继承依赖声明的补丁表。升级时核对 Rune 根清单的补丁表，同步更新 Rune 和补丁的提交及根 `Cargo.lock`。`rune-tiny-skia-path` 与四个 `rune-accesskit-*` 包由 Rune 通过自身的路径依赖引入。

| 补丁或随附包 | 随包分发的许可证 |
| --- | --- |
| `wgpu` | [MIT](wgpu/LICENSE.MIT)、[Apache-2.0](wgpu/LICENSE.APACHE) |
| `wgpu-hal` | [MIT](wgpu-hal/LICENSE.MIT)、[Apache-2.0](wgpu-hal/LICENSE.APACHE) |
| `naga` | [MIT](naga/LICENSE.MIT)、[Apache-2.0](naga/LICENSE.APACHE) |
| `winit` | [Apache-2.0](winit/LICENSE) |
| `parley_engine` | [MIT](parley_engine/LICENSE-MIT)、[Apache-2.0](parley_engine/LICENSE-APACHE) |
| `rune-accesskit-macos`、`rune-accesskit-windows`、`rune-accesskit-atspi-common`、`rune-accesskit-unix` | [MIT](LICENSE-AccessKit-MIT) |

前五项许可证来自固定 Rune 提交下相应的 `vendor/` 目录。四个 AccessKit 包共用的 MIT 正文取自包内 `.cargo_vcs_info.json` 指向的 [AccessKit 源码提交](https://github.com/AccessKit/accesskit/blob/f3026222559c7f5f46d8f25cb7404de68eb149f0/LICENSE-MIT)。升级时核对各包的许可证及来源。打包器将本目录按原目录结构收入应用包。
