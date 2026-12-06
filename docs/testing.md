# 测试与验收

## 检查入口

从仓库根目录查询当前检查命令。

```sh
mise exec -- node tools/verify.ts --help
```

[桌面 CI](../.github/workflows/desktop.yml) · [官网 CI](../.github/workflows/website.yml)

本地检查活跃文档中的仓库内链接与 Markdown 锚点。

```sh
mise exec -- pnpm --dir tools install --frozen-lockfile
mise exec -- node --test tests/docs_links.test.ts
```

编辑 `docs/user-guide.md` 后，运行 `mise exec -- node tools/guide-structure.ts` 并一并提交生成文件。标题后的 `guide-id` 注释保留官网公开锚点，桌面架构检查会核对生成文件和 Markdown 是否一致。

## 按变更运行 CI

[仓库检查工作流](../.github/workflows/merge-checks.yml)在 PR 和推送到 `main` 时校验仓库内文档链接，并按变更路径选择任务。桌面源码、资源及桌面测试跑桌面检查。官网目录跑类型检查、构建和 Chromium 检查。共用的使用帮助、排盘参考数据、CI 路由和未分类文件跑两套检查。独立文档改动运行链接和路径检查，PR 还会报告合并检查结果。

桌面架构检查还会核对 `Cargo.toml` 与成员清单里的全部 Rune Git 依赖，要求主依赖和配套补丁固定在同一个完整提交。

在 GitHub 的 `main` 分支规则中，将 GitHub Actions 的 `Merge checks` 设为必需状态检查。改动检查名称时，先在测试 PR 上确认新的检查名与结果，再更新规则。

功能分支通过 PR 跑检查。需要预览安装包时，可在该分支手动运行 Desktop。涉及桌面的主分支推送会构建安装包，`v*` 标签触发签名和验签。涉及官网的主分支推送会验证并部署官网。完整流程见[构建与发布](releasing.md)。

## 基准与样例

参考数据来自固定版本的独立排盘实现，草稿样例来自已存档的旧版应用。只有行为有意改变时才更新受影响的基准，并审阅新旧差异。

[排盘参考](../tests/fixtures/simulator/README.md) · [草稿样例](../tests/fixtures/draft/README.md) · [视觉基准](../tests/fixtures/visual/README.md)

在隔离配置中查看固定参考盘。

```sh
ZHIJI_CONFIG_DIR="$(mktemp -d)" mise exec -- cargo run --locked -p zhiji \
  --features visual-test -- --scene reference
```

## 原生与平台验证

窗口、系统对话框、辅助功能、中文输入法和剪贴板需在目标系统验收。macOS 的原生检查需要终端已有辅助功能权限。针对系统菜单、文档流程和 LaunchServices，可分别使用 [macOS 探针](../tests/macos_menu.swift)、[文档探针](../tests/macos_documents.swift)和[文件集成探针](../tests/macos_file_open.swift)，共享[临时应用启动器](../tests/macos_test_application.swift)。文件关联在独立安装测试包上检查，保留用户的默认关联。

Windows 检查应用与系统外观不同步时的标题栏，Linux 分别在 X11 和 Wayland 上检查系统窗框。对受影响的缩放检查，覆盖 100% 至 200% 并和固定 2× 的复制结果比较。

## 性能测量

固定设备、构建、图形后端与输入。冷启动按独立进程测量，报告预热、重复次数与计时边界。

```sh
mise exec -- cargo test --locked --release -p zhiji measure_ -- --ignored --nocapture --test-threads=1
mise exec -- cargo build --locked --release -p zhiji --features perf-probe
ZHIJI_FIRST_FRAME_REPORT=/tmp/zhiji-first-frame.txt target/release/zhiji
```

首帧探针从进入 `main` 计到绘制结束。测量原生合成或交互延迟时另用目标系统的工具。

出生地性能同时使用原生窗口与无窗口 CPU 探针。[复测步骤](research/birthplace-performance.md)

命盘操作可在 macOS 测量真实窗口、系统保存面板和 AppKit 命名剪贴板。[复测步骤](research/native-export-performance.md)

[历史截图与验收](../.scratch/testing-history/README.md) · [产品发布验收](releasing.md)
