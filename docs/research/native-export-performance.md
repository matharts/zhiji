# macOS 命盘复制与导出的原生窗口耗时

这份记录使用固定示例盘测量真实 macOS 窗口、AppKit 命名剪贴板和系统保存面板。离屏阶段、PNG 编码和进程内存见同设备的[分段测量](https://github.com/matharts/zhiji/pull/154)。

## 复测

使用已有辅助功能权限的终端。在采样期间保持 macOS 桌面解锁、测试窗口在前台，并暂停其他编译和 GPU 测试。按测试机器指定 Metal 适配器。

```sh
mise exec -- cargo build --locked --release -p zhiji --features perf-probe,visual-test
swiftc -swift-version 6 -default-isolation MainActor \
  tests/macos_test_application.swift tests/macos_export_performance.swift \
  -o target/macos_export_performance
WGPU_ADAPTER_NAME='Apple M4 Max' caffeinate -di sh -ec '
probe="$PWD/target/macos_export_performance"
app="$PWD/target/release/zhiji"
for operation in export copy; do
  for warmup in 1 2 3; do
    "$probe" "$app" "$operation" cold 1
  done
  "$probe" "$app" "$operation" cold 20
  "$probe" "$app" "$operation" warm 30
done
'
```

冷测先启动 3 个预热进程，再启动 20 个新进程各操作一次。进程启动与首帧准备在计时之外。热测在同一窗口先单报首轮，预热 3 轮，再采样 30 轮。分位数取升序第 `ceil(p × n)` 项。进程之间可共享 macOS 和 Metal 的系统缓存。

## 计时边界

- 复制从发出「复制图片」的 AXPress 开始，分别计到命名剪贴板可读到新 PNG 类型、AX 树出现「已复制」。打开「更多操作」发生在计时之前。
- 导出单独计「导出图片」的 AXPress 到发现系统保存面板，再从确认保存的 AXPress 分别计到目标文件出现、AX 树出现「已导出」。设置文件名的时间留在两段计时之外。
- 读数包含 AX 调用与轮询开销。PNG 和提示分别记录首次观测，两个时点的先后会受轮询顺序影响。每轮操作后验证实际输出为 1320 × 1320 的 PNG。复制使用 AppKit 的独立命名剪贴板，保留普通剪贴板现有内容。人工交互、屏幕合成及普通剪贴板上的并发访问仍需单独测量。

## 基线

2026 年 12 月 6 日在 Apple M4 Max、macOS 27.2.1、Rust 1.99.1 release 上测量。应用基于 `4705af6`，Rune 为 `a4221e7`，使用 wgpu 的 Metal 后端。示例盘为 `sample_input(false)`，无标注，输出倍率 2×。

| 阶段 | 新进程首轮 p50 / p95（ms，20 次） | 同进程重复 p50 / p95（ms，30 次） |
| --- | ---: | ---: |
| 复制命令到命名剪贴板 PNG 可用 | 57.12 / 76.94 | 54.08 / 60.30 |
| 复制命令到「已复制」AX 提示 | 71.78 / 74.33 | 68.55 / 79.03 |
| 导出命令到系统保存面板出现 | 587.89 / 636.84 | 682.91 / 725.56 |
| 确认保存到 PNG 文件出现 | 320.00 / 323.70 | 317.64 / 358.50 |
| 确认保存到「已导出」AX 提示 | 338.60 / 342.73 | 320.67 / 354.72 |

重复组所在窗口的首次操作也单独记录。复制的 PNG 和成功提示耗时为 80.85 和 74.87 ms，导出的面板、PNG 和成功提示耗时依次为 628.44、325.07 和 346.25 ms。一组热复制在预热时未能观测到完整结果，表中数据取自随后完整采集的 30 次。

打开保存面板是两组导出中耗时最长的观测段。确认保存到原生反馈的读数包含系统面板提交、文件落盘与 AX 观察时间。调整离屏资源时，可沿用分段测量核对渲染与编码成本，再用原生探针看用户等待是否随之缩短。
