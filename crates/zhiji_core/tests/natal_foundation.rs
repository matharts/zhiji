use zhiji_core::{Branch, Input, Month, Stem, calculate, natal_foundation};

#[test]
/// 验证所有年干、月、时组合的前置结果与完整排盘一致。
fn foundation_matches_the_full_chart_for_month_and_hour_combinations() {
    for stem_index in 0..10 {
        for month_index in 1..=12 {
            for hour_index in 0..12 {
                let input = Input {
                    stem: Stem::from_index(stem_index),
                    month: Month::new(month_index),
                    hour: Branch::from_index(hour_index),
                    ..Input::default()
                };
                let foundation = natal_foundation(input.stem, input.month, input.hour, input.main);
                let chart = calculate(&input);
                assert_eq!(foundation.main, chart.main);
                assert_eq!(foundation.five_element, chart.five_element);
            }
        }
    }
}

#[test]
/// 验证手选命宫仍优先于月、时推算，并覆盖缺少输入的前置结果。
fn foundation_preserves_manual_and_incomplete_input_semantics() {
    let incomplete = natal_foundation(Stem::from_index(0), Month::new(4), None, None);
    assert_eq!(incomplete.main, None);
    assert_eq!(incomplete.five_element, None);

    for main_index in 0..12 {
        let input = Input {
            stem: Stem::from_index(7),
            month: Month::new(3),
            hour: Branch::from_index(5),
            main: Branch::from_index(main_index),
            ..Input::default()
        };
        let foundation = natal_foundation(input.stem, input.month, input.hour, input.main);
        let chart = calculate(&input);
        assert_eq!(foundation.main, input.main);
        assert_eq!(foundation.main, chart.main);
        assert_eq!(foundation.five_element, chart.five_element);
    }
}
