# 开发约定

安装 [mise](https://mise.jdx.dev/) 后，在仓库根目录执行。

```sh
mise install --include-task-tools
mise exec -- pnpm --dir tools install --frozen-lockfile
mise run desktop:run
```

macOS 需要 Xcode Command Line Tools。Windows 和 Linux 的原生依赖见 [Desktop CI](.github/workflows/desktop.yml)。

开发构建保留回溯行号。在 LLDB 中查看工作区代码的局部变量时，可用 `CARGO_PROFILE_DEV_DEBUG=full mise run desktop:build` 重新构建（PowerShell 中先设置 `$env:CARGO_PROFILE_DEV_DEBUG = 'full'`）。

## Git 提交规范

使用 [Conventional Commits](https://www.conventionalcommits.org/zh-hans/v1.0.0/)。范围可省略，标题可用中文或英文，以动词概括这次变化。提交说明交代可观察的变化和验收结果。界面变化附前后截图，草稿变更说明兼容范围。

请在源码旁用中文解释安全前提、格式兼容、平台语义和关键操作顺序。短小且含义明确的实现可直接阅读代码。

[测试与实机验收](docs/testing.md#检查入口) · [构建与发布](docs/releasing.md) · [GitHub Issues](https://github.com/matharts/zhiji/issues)
