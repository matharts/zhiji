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

### macOS 候选包

在可交互的 macOS 桌面用已有辅助功能权限的终端运行。让探针在测试期间独占会话前台。在 `--app-bundle` 中传入本地构建或从同一提交的 Desktop 产物解出的 `.app`。

```sh
mise exec -- node tools/verify.ts native --native-scenario all \
  --app-bundle "target/release/知几.app"
```

`all` 依次运行辅助功能、系统菜单、文档流程和 LaunchServices 检查。可用 `accessibility`、`menu`、`documents` 或 `file-open` 单独复跑。省略场景默认为 `accessibility`。每个探针使用独立应用标识和临时配置。文件打开使用合成草稿，在用户的 Applications 目录临时注册一个备用处理程序，退出时清理测试副本。[原生探针入口](../tools/checks/native.ts)

如果台前调度只显示测试应用的缩略图，窗口断言会超时。切回可显示完整测试窗口的桌面，再单独复跑该场景。

### Windows 与 Linux 候选包

使用测试账户或可恢复的虚拟机。记录 Desktop 运行、Git 提交、安装包名称和 SHA-256。将同一份合成草稿复制到测试目录，命名为 `冷启动 中文 #1.ziwei` 和 `另一份 命盘.ziwei`。[合成草稿](../tests/fixtures/draft/README.md)

- Windows 用 `Get-FileHash -Algorithm SHA256` 核对候选 `*-setup.exe`，运行安装器后在资源管理器中选择「打开方式 → 知几」。同时核对应用与系统外观不同时的标题栏。
- Linux 用 `sha256sum` 核对候选 `.deb` 或 AppImage。在 Ubuntu 24.04 的测试环境用 `apt install ./zhiji_0.1.0_amd64.deb` 安装对应版本的 DEB，确认 `xdg-mime query filetype` 对草稿返回 `application/vnd.matharts.zhiji+json`，再在文件管理器中选择知几。AppImage 可把草稿路径作为启动参数。分别在 X11 和 Wayland 登录桌面，记录 `XDG_SESSION_TYPE`。

| 场景 | 真实桌面的通过条件 |
| --- | --- |
| 系统打开与单实例 | 冷启动载入第一份草稿。运行中从文件管理器或目标包的启动入口打开第二份草稿，原窗口显示第二份且只有一个实例。 |
| 未保存保护 | 修改当前草稿后再次从系统打开另一份。验证取消保留当前修改、保存后打开另一份。 |
| 剪贴板 | 复制命盘图片，粘贴到系统图像工具，核对内容和固定 2× 的 1320 × 1320 像素尺寸。 |
| 窗口 | 最小化后从系统打开草稿，原窗口恢复并显示新文件。关闭窗口确认应用退出，再打开草稿应冷启动。 |

可在目标系统自动运行 `mise exec -- cargo test --locked -p zhiji --test instance_process -- --test-threads=1`，检查进程间转发。Linux CI 在 Xvfb 中运行辅助功能探针。记录验收时分别标出打包检查、模拟环境和真实桌面，并为每项注明结果、系统版本、架构和会话类型。[Desktop CI](../.github/workflows/desktop.yml)

涉及缩放时，覆盖 100% 至 200%，对照固定 2× 的复制结果。中文输入法和系统窗框也在目标桌面验收。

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
