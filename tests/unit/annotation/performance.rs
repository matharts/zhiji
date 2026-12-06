use super::*;
use std::hint::black_box;
use std::time::Instant;

/// 沿用 issue #75 的固定路径，包含合法草稿允许的最大点数。
fn path(point_count: usize) -> Mark {
    Mark {
        ink: Ink::Black,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(
            (0..point_count)
                .map(|index| {
                    [
                        100.0 + (index % 300) as f32 * 0.25,
                        150.0 + (index % 170) as f32 * 0.25,
                    ]
                })
                .collect(),
        ),
    }
}

#[test]
#[ignore = "manual pointer hit-test benchmark"]
/// 记录光标处理的热调用开销，排除数据构造、窗口绘制与系统合成。
fn measure_annotation_pointer() {
    let requested_points = std::env::var("ZHIJI_HIT_TEST_POINTS")
        .ok()
        .map(|value| value.parse::<usize>().expect("valid point count"));
    for point_count in [0, 128, 50_000, 1_000_000] {
        if requested_points.is_some_and(|requested| requested != point_count) {
            continue;
        }
        let mut marking = Marking::default();
        if point_count > 0 {
            let path = path(point_count);
            assert!(MarkValidation::default().check_addition(&path.kind).is_ok());
            marking.restore(vec![path], true);
        }
        let measurements = [
            ("far", false, [650.0, 650.0]),
            ("near_tail", false, [174.25, 165.5]),
            ("selected_far", true, [650.0, 650.0]),
        ];
        for (workload, selected, position) in measurements {
            if point_count == 0 && workload != "far" {
                continue;
            }
            if selected {
                assert!(marking.select_index(0));
            }
            let mut samples = Vec::with_capacity(50);
            for index in 0..60 {
                let start = Instant::now();
                for _ in 0..10 {
                    black_box(marking.update_cursor(black_box(position)));
                }
                if index >= 10 {
                    samples.push(start.elapsed().as_secs_f64() * 100_000.0);
                }
            }
            if workload != "near_tail" {
                assert_eq!(marking.cursor(), Cursor::Default);
            }
            samples.sort_by(f64::total_cmp);
            println!(
                "points={point_count} {workload} n={} p50={:.3}us p95={:.3}us",
                samples.len(),
                samples[24],
                samples[46],
            );
        }
    }
}
