# 出生时间反推性能

## 复测

2026 年 12 月 6 日在 Apple M4 Max、macOS 27.2.1、Rust 1.99.1 下测量。基线为 `4705af6` 的逐秒实现。两版使用相同的 release 构建配置、依赖锁和[探针](../../crates/zhiji_calendar/examples/reverse_birth_profile.rs)。

从对应源码的仓库根目录各构建一份探针。基线构建使用同一份示例文件和 `4705af6` 的历法库源文件。将两份可执行文件分别放在 `target/reverse-birth-profile/before` 和 `target/reverse-birth-profile/after`。

```sh
mise exec -- cargo build --locked --offline --release -j 2 \
  -p zhiji_calendar --example reverse_birth_profile
```

Hyperfine 2.0.0 对每个负载依次运行基线、优化、优化、基线。每轮预热 3 次、采样 10 次，两版各 20 个样本。以升序第 `ceil(p × n)` 项计算 p50、p95。命令耗时包括进程启动、正算目标、查询、结果校验和输出。

```sh
profile=target/reverse-birth-profile
for query in beijing-60 beijing-full ny-60 ny-full boundaries
do
  "$profile/before" "$query" > "$profile/$query.before.txt"
  "$profile/after" "$query" > "$profile/$query.after.txt"
  cmp "$profile/$query.before.txt" "$profile/$query.after.txt" || exit 1
  hyperfine --shell=none --warmup 3 --runs 10 --export-json "$profile/$query.json" \
    -n before-a "$profile/before $query" \
    -n after-a "$profile/after $query" \
    -n after-b "$profile/after $query" \
    -n before-b "$profile/before $query"
done
"$profile/before" cancel
"$profile/after" cancel
```

## 命令耗时

60 年查询使用 1984–2043 年，全范围查询使用出生时间反推接口支持的 1801–2199 年。北京时间基准取 `2024-06-01 12:30:00`，使用 `Etc/GMT-8`，省略经度。纽约基准使用 `America/New_York`、西经 74°，取 `2024-11-03 01:30:00` 两个时刻中较早者。四组查询均在午夜换日，晚子时时干按次日取值。

| 负载 | 逐秒基线 p50 / p95（ms） | 增加年月柱筛选后 p50 / p95（ms） | 候选区间 |
| --- | ---: | ---: | ---: |
| 北京时间 60 年 | 4.35 / 4.53 | 3.20 / 3.44 | 1 |
| 北京时间全范围 | 13.32 / 13.60 | 6.57 / 6.86 | 3 |
| 纽约 60 年 | 20.18 / 20.51 | 4.30 / 4.44 | 1 |
| 纽约全范围 | 104.22 / 107.90 | 10.02 / 10.36 | 4 |
| 十个边界查询合计 | 39.57 / 44.87 | 12.56 / 13.04 | 15 |

## 边界和取消

探针确认原时刻落在结果的半开区间内，打印每个区间的 UTC 端点、当地钟表端点和实际偏移。四组范围查询及十个边界查询的 24 条区间输出逐字节一致。边界样例包含纽约回拨的两个 `01:30`、春季 `02:30` 跳空后的 `03:00`、立春前一秒和交节秒、巴黎 1900 年的 561 秒历史偏移与跨日、两种日界的晚子时，以及支持范围首秒和末秒。

取消探针使用纽约回拨中较晚的时刻，在 2024 年查询的第 1000 次检查发出信号。该点已进入逐秒计算，每版预热 6 次、采样 48 次。基线 p50/p95 为 3.83/5.08 μs，优化后为 3.96/6.21 μs。计时包含信号发送、线程唤醒、一次逐秒计算和函数返回，每次均在下一次检查返回 `Cancelled`。这组数据适用于该受控取消点。

## 筛选规则

把真太阳时的时辰窗口换算成 UTC 秒后，两端加八小时进入节气时钟。查询取起点生效的节，并检查终点前开始的其他节。年月柱由节气段决定，只有窗口内所有年月柱组合均不匹配时，才跳过逐秒复核。可能匹配的窗口继续按秒计算真太阳时和当地时间，按实际偏移、当地日界和真太阳时日界分段。交节测试核对交接秒恰好是旧区间的排他终点、新区间的包含起点。
