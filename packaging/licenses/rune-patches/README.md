# Rune 补丁说明与许可证

知几当前将 `anomalyco/rune` 固定在提交 `cf7e7263b8789171999838c47a4253fc6c2857fc`（2027-01-01）。上游已退役 `vendor/` 下的第三方补丁以及 `rune-accesskit-*` 随附包，改由 Rune 自研的 `rune-*` 工作区包提供，因此根工作区当前无需在 `[patch.crates-io]` 中声明补丁，也不再随包分发已移除补丁的许可证目录。

## 已移除的上游补丁

以下历史补丁与随附包已随 Rune 升级至 `cf7e726` 移除：

- `wgpu`、`wgpu-hal`、`naga`、`winit`、`parley_engine`：上游已删除 `vendor/` 目录及根 `Cargo.toml` 中对应的 `[patch.crates-io]` 表项，改由第一方 `rune-gpu`、`rune-wgsl`、`rune-window`、`rune-text` 等包实现。
- `sctk-adwaita`：此前未启用 Wayland 客户端装饰，现已随上游退役。
- `rune-tiny-skia-path` 与四个 `rune-accesskit-*` 包（`macos`、`windows`、`atspi-common`、`unix`）：上游已不再引入对应依赖及 AccessKit 随附许可证。

打包器仍保留本说明目录的打包配置，便于后续若上游恢复外部补丁时在同一位置同步补回许可证正文。

## 同步升级核对清单

Renovate 已禁用自动单独升级 `anomalyco/rune`（见 [`.github/renovate.json`](../../../.github/renovate.json)）。定期人工同步时按以下顺序操作：

1. 更新根 `Cargo.toml` 中 `[workspace.dependencies.rune]` 的 `rev` 到目标完整提交 SHA，并对比上游根 `Cargo.toml` 是否重新引入 `[patch.crates-io]` 增删。
2. 如上游有新增或移除的外部补丁，同步更新根 `Cargo.toml` 的 `[patch.crates-io]`、本文件说明及对应许可证目录。
3. 运行 `mise exec -- cargo update -p rune`（或更新对应锁文件条目）并执行 `mise exec -- node --test tests/architecture.test.ts`，验证版本一致、锁文件来源唯一、许可证目录对齐，以及与本地缓存上游清单无遗漏。
4. 运行 `mise exec -- node tools/verify.ts rust` 与 `mise exec -- node tools/verify.ts gpu`；若像素输出变化，审阅差异后再更新 `tests/fixtures/visual/` 基准。
