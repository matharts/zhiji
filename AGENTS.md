# 知几

- 构建与运行：`mise run desktop:build`、`mise run desktop:run`（工具链由 `mise.toml` 锁定）。
- 校验入口：`mise exec -- node tools/verify.ts --help`（常用：`rust`、`rust-platform`、`types`、`website`）。
- 开发规范与文档：[CONTRIBUTING.md](CONTRIBUTING.md) · [docs/testing.md](docs/testing.md) · [docs/README.md](docs/README.md)。
- `.ziwei` 命例格式：当前软件尚未稳定，不设 `v` 几版本号，也不做历史格式兼容，始终只以最新结构为准。
