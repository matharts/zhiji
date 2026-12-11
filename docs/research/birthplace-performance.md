# 出生地打开与搜索性能

## 复测方法

从仓库根目录构建 release。用已有辅助功能权限的终端运行原生热查询探针，采样时让测试窗口保持前台，暂停编译和其他 GPU 测试。

```sh
mise exec -- cargo build --locked --release -p zhiji --features perf-probe
swiftc -swift-version 6 -default-isolation MainActor tests/macos_test_application.swift \
  tests/macos_birthplace_performance.swift -o target/macos_birthplace_performance
target/macos_birthplace_performance target/release/zhiji
```

- 热查询在目录已加载的同一窗口内依次输入 `安 → 安庆`、`安 → 安慶`、`New → New York`、`紐 → 紐約`。国内和海外分别另测 `zz_no_place`。每组输入序列预热 6 次，采 32 次。查询之间通过弹层的清除按钮重置，序列内保留上一个输入。
- 原生探针用辅助功能确认弹层、查询值和结果，再取 Rune 从收到事件到首个绘制帧提交的记录。报告同时给出 CPU 更新和编码的耗时。以升序第 `ceil(p × n)` 项计算 p50、p95。应用启动、输入法组合、GPU 完成与系统合成均在计时范围之外。

可用无窗口测试拆分 CPU 成本。将 `probe` 设为 Cargo 输出的 `Executable unittests src/main.rs` 对应文件。

```sh
mise exec -- cargo test --locked --release -p zhiji --bin zhiji --features perf-probe --no-run
probe='填入上一步输出的测试程序路径'
hyperfine --shell=none --warmup 3 --runs 24 --show-output \
  "'$probe' measure_birthplace_cold_open --ignored --nocapture --test-threads=1"
"$probe" measure_birthplace_search --ignored --nocapture --test-threads=1
"$probe" measure_birthplace_cascade --ignored --nocapture --test-threads=1
```

冷打开统计各进程输出的 `cold_open_ms`，去掉前 3 个预热样本。每个新进程都先确认目录未加载，然后通过实际取数视图给海外入口发送点击。`InputEditor::open_places` 同步加载并验证内嵌地点目录，计时持续到 Rune 完成带出生地弹层的 CPU 帧。Hyperfine 的整进程时间还包含进程启动与测试准备。热查询和级联每个场景预热 12 帧，再分别采样 48 次耗时与 48 次当前线程分配请求。CPU 探针固定日期为 2024 年 1 月 31 日，视口为 1180 × 860，并关闭动画。

## 基线

测量于 2026 年 12 月 6 日在 Apple M4 Max、macOS 27.2.1 上完成。应用基线 `beac473`，Rust 1.99.1，使用应用内嵌地点数据。

### 无窗口 CPU

| 场景 | p50（ms） | p95（ms） | 结果数 |
| --- | ---: | ---: | ---: |
| 海外冷打开 | 26.94 | 27.15 | — |
| 海外重开，城市列为空 | 0.53 | 0.59 | — |
| 国内 · `安` | 1.87 | 1.94 | 50 |
| 国内 · `安庆` | 1.27 | 1.30 | 11 |
| 国内 · `安慶` | 1.25 | 1.30 | 11 |
| 国内 · 无匹配 | 1.15 | 1.18 | 0 |
| 海外 · `New` | 5.21 | 5.23 | 13 |
| 海外 · `New York` | 5.07 | 5.24 | 1 |
| 海外 · `紐約` | 5.16 | 5.39 | 9 |
| 海外 · 无匹配 | 5.06 | 5.24 | 0 |

两种“安庆”写法的 11 条显示结果顺序一致。宽查 `安` 达到 50 条上限。探针输出有序标签的指纹，用于复测时比对同一目录和查询。

### macOS 原生窗口热搜索

使用知几的默认窗口尺寸配置 1300 × 800 点和 Metal 后端，显示器为本机 3456 × 2234 Retina。表内为 Rune 接收按键到提交绘制命令的时间。

| 查询 | 样本 | p50（ms） | p95（ms） |
| --- | ---: | ---: | ---: |
| 国内 · `安` | 64 | 3.67 | 3.89 |
| 国内 · `安庆` | 32 | 2.90 | 3.16 |
| 国内 · `安慶` | 32 | 2.94 | 3.17 |
| 国内 · 无匹配 | 32 | 2.75 | 2.90 |
| 海外 · `New` | 32 | 7.34 | 8.71 |
| 海外 · `New York` | 32 | 7.13 | 7.41 |
| 海外 · `紐` | 32 | 7.37 | 7.68 |
| 海外 · `紐約` | 32 | 7.25 | 14.00 |
| 海外 · 无匹配 | 32 | 7.18 | 8.49 |

`安` 是两个序列的共同前缀，因此样本翻倍。九组原生输入的 CPU 更新 p95 为 2.50–7.21 ms，编码 p95 为 0.29–0.35 ms，其中 `紐約` 的提交 p95 为 14.00 ms。反复启动原生进程时辅助功能有时无法定位窗口，冷打开的分位数采用上方的无窗口 CPU 数据。

## 判断

现有热搜索在这台设备上无需增加索引。首开多出的时间集中在同步加载目录，同一进程随后打开时复用目录。当前测量支持优先补较慢目标设备的冷打开数据，再决定是否把解码和时区校验移到后台。若调整加载时机，复测时同时记录弹层首次提交和地点列表可用的时刻。

## 时区索引复测

2026 年 12 月 10 日在 Apple M4 Max、macOS 27.2.1、Rust 1.99.1 上对比 `019d4a2` 与仅加入出生地优化的同一份源码。两组均使用该提交的默认 release 参数构建 `--features perf-probe`。在新版发布配置下单独复现这组测量时，构建探针可设置 `CARGO_PROFILE_RELEASE_LTO=false` 和 `CARGO_PROFILE_RELEASE_STRIP=debuginfo`。

用上方的无窗口冷打开命令先测基线，再测候选版，各预热 3 次、采集 24 个独立进程。下表取探针内部的 `cold_open_ms`，从点击海外入口到包含可用目录的首个 CPU 帧完成。

| 测量 | JSON 映射 | 构建时生成的时区索引 |
| --- | ---: | ---: |
| 冷打开 p50 | 31.76 ms | 19.08 ms |
| 冷打开 p95 | 33.87 ms | 19.31 ms |
| 嵌入的时区数据 | 1,337,873 字节 | 246,010 字节 |

构建时按完整、有序的候选时区列表去重，42,460 个地点 ID 共享 358 组列表。首开仍校验每个可选地点的映射覆盖与各组的时区名称。地点单元测试逐个核对原始 JSON 中的 ID 和候选顺序，30 项通过；国内、海外各 4 组查询的结果数和有序标签指纹与基线一致。此次未重测原生窗口延迟。
