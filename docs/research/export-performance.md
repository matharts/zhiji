# 命盘复制与导出的性能基线

## 复测

命令沿用桌面性能测试入口。先构建 release 测试程序，将 `probe` 设为 Cargo 输出中 `Executable unittests src/main.rs` 对应的路径。

```sh
mise exec -- cargo test --locked --release -p zhiji --bin zhiji --no-run
probe='填入测试程序路径'
export RUNE_GPU_BACKEND=wgpu WGPU_ADAPTER_NAME='Apple M4 Max'
mkdir -p target/export-profile
for name in measure_repeated_rasterization measure_repeated_copy_feedback measure_repeated_export_feedback; do
  test_name="export::render::tests::$name"
  ZHIJI_EXPORT_FIRST_ONLY=1 hyperfine --shell=none --warmup 3 --runs 20 --show-output \
    "$probe $test_name --exact --ignored --nocapture --test-threads=1" \
    > "target/export-profile/$name-first.log" 2>&1
  /usr/bin/time -l "$probe" "$test_name" --exact --ignored --nocapture --test-threads=1 \
    > "target/export-profile/$name-warm.log" 2>&1
done
```

基线在 Apple M4 Max、macOS 27.2.1、Rust 1.99.1 release 下测量。应用基线 `4705af6`，Rune `a4221e7`，固定 wgpu 的 Metal 适配器。三个流程均使用 `sample_input(false)` 默认示例盘、无标注、2× 输出（1320 × 1320）。

- 新进程首轮统计各进程的 `first stage=` 行，剔除 Hyperfine 的 3 个预热进程后，每项保留 20 个样本。系统缓存来自正常运行的主机，进程启动和测试准备单列在 Hyperfine 的整进程计时内。
- 重复操作在各自的同一进程内完成。记录首轮，再预热 3 轮，随后采 30 轮。两组分位数都取升序排列的第 `ceil(p × n)` 项。
- `ps` 在计时之外读取测试进程的 RSS。macOS 的 `/usr/bin/time -l` 另报进程最高 RSS 和峰值内存占用。复测其他机器时按实际适配器和系统内存工具记录条件。

## 耗时

| 阶段 | 新进程首轮 p50 / p95（ms） | 重复 p50 / p95（ms） |
| --- | ---: | ---: |
| 印面准备与文字系统 | 0.42 / 0.47 | 1.32 / 1.53 |
| 建视图与排版 | 9.31 / 9.79 | 2.14 / 2.25 |
| GPU 实例、适配器与设备 | 13.02 / 16.31 | 0.34 / 0.38 |
| 准备绘制资源并提交命令 | 1.36 / 1.48 | 0.80 / 1.01 |
| 提交后等待 GPU 并读回 RGBA | 12.43 / 12.94 | 11.90 / 12.69 |
| 编码 PNG 到内存 | 15.69 / 15.95 | 15.43 / 15.85 |
| 离屏成图与内存 PNG 合计 | 54.97 / 58.90 | 34.43 / 36.38 |
| 复制命令到应用反馈 | 51.79 / 57.67 | 43.55 / 45.37 |
| 导出命令到模拟保存面板就绪 | 1.27 / 1.38 | 1.35 / 1.83 |
| 模拟面板提交路径到导出反馈 | 51.54 / 53.41 | 43.15 / 44.40 |

离屏合计包含释放渲染资源的时间。等待并读回包含尚未完成的 GPU 绘制、映射缓冲和复制结果，无法单列 GPU 绘制耗时。各阶段的分位数独立计算。

应用反馈由无窗口 Rune 运行时推进。复制从命令送达计到内存剪贴板写入回报后的 CPU 帧。导出使用模拟面板，提交路径后由后台编码、写入并提交真实临时文件，再由应用处理完成回报。两个反馈探针都在视图正常构建后开始，盘面与字体准备状态和纯离屏探针有所不同。系统剪贴板服务、人工操作面板、窗口合成与显示延迟另需目标系统测量。

## 内存

| 流程 | 第 0 次 RSS | 第 1 次 | 第 4 次 | 第 14 次 | 第 24 次 | 第 34 次 | 最高 RSS | 峰值内存占用 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 离屏成图与内存 PNG | 11.2 | 47.4 | 81.1 | 82.7 | 82.9 | 82.4 | 91.0 | 393.5 |
| 复制到应用反馈 | 42.2 | 67.1 | 104.8 | 105.2 | 105.7 | 105.2 | 113.9 | 406.6 |
| 导出到应用反馈 | 42.2 | 66.8 | 104.2 | 104.9 | 105.0 | 104.8 | 113.3 | 405.9 |

数值单位为 MiB。RSS 含测试进程和共享映射页，峰值占用按系统的内存占用口径统计。这些计数用于进程级趋势，GPU 分配的归因需专用工具。三个流程的 RSS 在第 4 至第 34 次间波动不超过 1.8 MiB。复制样本的内存剪贴板持有最后一张图，导出每轮校验后删除临时文件。

重复操作中，设备步骤的 p50 为 0.34 ms，主要耗时来自 PNG 编码和提交后的等待与读回。本机 2× 样本中，复用设备的直接收益预计有限。测量报告可作为调整资源生命周期时的对照。
