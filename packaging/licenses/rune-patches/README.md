# Rune 补丁说明与许可证

知几当前将 `anomalyco/rune` 固定在提交 `9f74f34ba9339eb117cc7c8635b6b410ae46fd63`（2026-12-15）。由于 Cargo 不继承依赖声明的补丁表，根工作区的 `[patch.crates-io]` 会同步锁定下列上游补丁；知几本身不维护对这些包的私有分叉。

| 补丁或随附包 | 上游来源与保留原因 | 随包分发的许可证 |
| --- | --- | --- |
| `wgpu` | 上游 `vendor/wgpu.patch`：Apple 平台下将 `wgpu-core`/`wgpu-hal`/`smallvec` 改为可选，使 `metal-backend` 可跳过冗余后端依赖。 | [MIT](wgpu/LICENSE.MIT)、[Apache-2.0](wgpu/LICENSE.APACHE) |
| `wgpu-hal` | 上游 `vendor/wgpu-hal.patch`：涵盖 DX12/Vulkan/Metal/GLES 兼容性与资源回收修复（如局部刷新、系统 DLL 安全加载、命令池回收、软件适配器排空与 MSL 版本降级）。 | [MIT](wgpu-hal/LICENSE.MIT)、[Apache-2.0](wgpu-hal/LICENSE.APACHE) |
| `naga` | 上游 `vendor/naga.patch`：修正 `process_function` 中 `Statement::Emit` 范围重映射（`gfx-rs/wgpu#7793`）。 | [MIT](naga/LICENSE.MIT)、[Apache-2.0](naga/LICENSE.APACHE) |
| `winit` | 上游 `vendor/winit.patch`：优化 Windows 窗口创建首帧与系统 DLL 加载，并提供 Wayland 客户端装饰圆角半径与提前读取系统配置接口。 | [Apache-2.0](winit/LICENSE) |
| `parley_engine` | 上游 `vendor/parley_engine.patch`：补齐 UAX #9 L1 行尾空白与隔离符处理，并缓存 ICU 分段器与字体度量以减少重复排版开销。 | [MIT](parley_engine/LICENSE-MIT)、[Apache-2.0](parley_engine/LICENSE-APACHE) |
| `rune-accesskit-macos`、`rune-accesskit-windows`、`rune-accesskit-atspi-common`、`rune-accesskit-unix` | 上游已改为 Rune 自身路径依赖，无需在 `[patch.crates-io]` 重复声明。 | [MIT](LICENSE-AccessKit-MIT) |

## 未引入或已移除的上游补丁

- `sctk-adwaita`（上游 `9f74f34` 仍有 `vendor/sctk-adwaita.patch`）：知几以 `default-features = false` 使用 Rune 且采用自定义标题栏，未启用 `wayland-csd-frame` / `wayland-csd-title`，因此不进入 `Cargo.lock`。若后续启用 Wayland 客户端装饰，须补回补丁与许可证。
- `rune-tiny-skia-path` 与上述四个 `rune-accesskit-*` 包已由上游内化为路径依赖；历史上单独打补丁的旧条目已随 `9f74f34` 移除。

## 许可证来源

前五项许可证来自固定 Rune 提交下相应的 `vendor/` 目录。四个 AccessKit 包共用的 MIT 正文取自包内 `.cargo_vcs_info.json` 指向的 [AccessKit 源码提交](https://github.com/AccessKit/accesskit/blob/f3026222559c7f5f46d8f25cb7404de68eb149f0/LICENSE-MIT)。打包器将本目录按原目录结构收入应用包。

## 同步升级核对清单

Renovate 已禁用自动单独升级 `anomalyco/rune`（见 [`.github/renovate.json`](../../../.github/renovate.json)）。定期人工同步时按以下顺序操作：

1. 更新根 `Cargo.toml` 中 `[workspace.dependencies.rune]` 与 `[patch.crates-io]` 的 `rev` 到目标完整提交 SHA，并对比上游根 `Cargo.toml` 的 `[patch.crates-io]` 增删。
2. 同步本文件表格、补丁说明及 `vendor/` 下的许可证正文；移除上游已删除或已改为内部路径依赖的补丁及其许可目录。
3. 运行 `mise exec -- cargo update -p rune`（或更新对应锁文件条目）并执行 `mise exec -- node --test tests/architecture.test.ts`，验证版本一致、锁文件来源唯一、许可证目录对齐，以及与本地缓存上游清单无遗漏。
4. 运行 `mise exec -- node tools/verify.ts rust` 与 `mise exec -- node tools/verify.ts gpu`；若像素输出变化，审阅差异后再更新 `tests/fixtures/visual/` 基准。
