use super::*;

#[test]
/// 验证短字母按落宫边成对朝向边中，四角则朝盘心的竖向侧。
fn beside_labels_use_the_receiving_edge_to_choose_a_side() {
    let axes = std::array::from_fn(|index| direction(geometry::inward(index)));
    let expected = [
        1.0, 1.0, -1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, -1.0,
    ];
    for (index, side) in expected.into_iter().enumerate() {
        let points = geometry::inward(index);
        let tip = geometry::arrowhead(&points, ArrowKind::Inward).unwrap().tip;
        let [ux, uy] = direction(points);
        let label = beside_tip(index, tip, [ux, uy], 5.0, &axes, &[]);
        let offset = ux * (label.center[1] - tip[1]) - uy * (label.center[0] - tip[0]);
        assert_eq!(offset.signum(), side, "宫位 {index}");
    }
}

#[test]
/// 用四字宽度检验十二宫都能避让宫界、邻线和其它标记。
fn beside_labels_clear_all_palaces_and_other_arrows() {
    let axes = std::array::from_fn(|index| direction(geometry::inward(index)));
    for half_width in [5.0, 11.0, 17.0, 22.0] {
        let mut placed = Vec::new();
        for index in 0..12 {
            let points = geometry::inward(index);
            let tip = geometry::arrowhead(&points, ArrowKind::Inward).unwrap().tip;
            let label = beside_tip(index, tip, direction(points), half_width, &axes, &placed);
            assert!(
                label.fits(index, &axes, &placed),
                "宫位 {index}，半宽 {half_width}"
            );
            placed.push(label);
        }
    }
}

#[test]
/// 嵌入线身的长标签保持在实际尖端后方和盘心范围内。
fn long_inline_labels_fit_the_palace_corners() {
    let axes = std::array::from_fn(|index| direction(geometry::inward(index)));
    let mut placed = Vec::new();
    for index in 0..12 {
        let points = geometry::inward(index);
        let tip = geometry::arrowhead(&points, ArrowKind::Inward).unwrap().tip;
        let axis = direction(points);
        let distance = inline_distance(tip, axis, 22.0);
        assert!(distance - inline_radius(22.0, axis) >= ARROW_LENGTH + 6.9);
        let label = LabelBox {
            center: [tip[0] - axis[0] * distance, tip[1] - axis[1] * distance],
            half_width: 22.0,
        };
        assert!(label.fits(index, &axes, &placed), "宫位 {index}");
        placed.push(label);
    }
}

#[test]
/// 双向共线时两端各留缺口，箭尖、箭尾和中间共用线保持相接。
fn shared_shaft_keeps_three_visible_segments() {
    let near = ShaftGap {
        distance: 20.0,
        radius: 5.0,
    };
    let far = ShaftGap {
        distance: 30.0,
        radius: 7.0,
    };
    let parts =
        shaft_segments([0.0, 0.0], [100.0, 0.0], [Some(near), Some(far)]).collect::<Vec<_>>();
    let expected = [
        [[0.0, 0.0], [15.0, 0.0]],
        [[25.0, 0.0], [63.0, 0.0]],
        [[77.0, 0.0], [100.0, 0.0]],
    ];
    assert_eq!(parts.len(), expected.len());
    for (actual, expected) in parts.iter().zip(expected) {
        for (point, expected) in actual.iter().zip(expected) {
            assert!((point[0] - expected[0]).abs() < 0.001);
            assert_eq!(point[1], expected[1]);
        }
    }
}

#[test]
/// 筛选收短线身的缺口，同时保留字框中心和另一端的标记位置。
fn filtering_does_not_move_labels_and_narrows_the_inline_gap() {
    use crate::color::Palette;
    use zhiji_core::{Star, StarId, Transformation};

    let mut chart = zhiji_core::calculate(&zhiji_core::Input::default());
    let star = |id, kind| Star {
        id,
        birth: None,
        outward: None,
        inward: Some(kind),
    };
    chart.palaces[1].stars = vec![
        star(StarId::Tiantong, Transformation::B),
        star(StarId::Jumen, Transformation::D),
    ];
    chart.palaces[7].stars = vec![star(StarId::Taiyang, Transformation::C)];
    let palette = Palette::default();
    let all = Display::default();
    let mut filtered = all.clone();
    filtered.self_transform[3] = false;
    let view = |display| ChartView {
        chart: &chart,
        display,
        palette: &palette,
        flying: None,
    };
    for position in [InwardLabelPosition::BesideTip, InwardLabelPosition::Inline] {
        let before = marks(view(&all), position);
        let after = marks(view(&filtered), position);
        let full = before[1].as_ref().unwrap();
        let one = after[1].as_ref().unwrap();
        assert_eq!(full.codes, "DB");
        assert_eq!(one.codes, "B");
        assert_eq!(full.center, one.center);
        assert_eq!(
            before[7].as_ref().unwrap().center,
            after[7].as_ref().unwrap().center
        );
        if position == InwardLabelPosition::Inline {
            assert!(full.gap.unwrap().radius > one.gap.unwrap().radius);
            assert_eq!(full.gap.unwrap().distance, one.gap.unwrap().distance);
        }
    }
}
