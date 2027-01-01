use std::collections::HashSet;

use zhiji_core::{
    Branch, Gender, Input, Month, RuleSet, StarId, Stem, Transformation, calculate,
    calculate_with_rules,
};

#[test]
/// 验证 18 颗星曜的稳定键唯一且往返一致，简繁体名称符合规范。
fn star_keys_and_localized_names_are_consistent() {
    let mut keys = HashSet::new();
    for star in StarId::ALL {
        let key = star.key();
        assert!(keys.insert(key), "duplicate star key: {key}");
        assert_eq!(StarId::from_key(key), Some(star));
        assert!(!star.simplified_name().is_empty());
        assert!(!star.traditional_name().is_empty());
    }
    assert_eq!(keys.len(), 18);
    assert_eq!(StarId::from_key("unknown"), None);
    assert_eq!(StarId::from_key("左辅"), None);
    assert_eq!(StarId::from_key("天機"), None);
    assert_eq!(StarId::Zuofu.simplified_name(), "左辅");
    assert_eq!(StarId::Zuofu.traditional_name(), "左輔");
    assert_eq!(StarId::Tianji.simplified_name(), "天机");
    assert_eq!(StarId::Tianji.traditional_name(), "天機");
}

#[test]
/// 验证默认排盘入口与传入 `RuleSet::DEFAULT` 的结果完全一致。
fn calculate_matches_calculate_with_default_rules() {
    let input = Input {
        gender: Gender::Female,
        stem: Stem::from_index(0),
        branch: Branch::from_index(0),
        ziwei: Branch::from_index(4),
        month: Month::new(1),
        hour: Branch::from_index(0),
        main: None,
        decade: None,
        yearly: Branch::from_index(6),
        show_location_stars: true,
    };
    assert_eq!(
        calculate(&input),
        calculate_with_rules(&input, &RuleSet::DEFAULT)
    );
    assert!(!RuleSet::DEFAULT.participates_in_transformations(StarId::Tianfu));
}

#[test]
/// 验证自定义规则集可独立改变生年、离心与向心四化，且不影响默认规则。
fn custom_ruleset_overrides_transformations_without_mutating_default() {
    let mut table = std::array::from_fn(|index| {
        RuleSet::DEFAULT.transformed_stars(Stem::from_index(index as u8).unwrap())
    });
    table[0] = [StarId::Tianfu, StarId::Pojun, StarId::Wuqu, StarId::Taiyang];
    let custom = RuleSet::from_transformations(table);
    assert!(custom.participates_in_transformations(StarId::Tianfu));
    assert!(!RuleSet::DEFAULT.participates_in_transformations(StarId::Tianfu));

    // 甲年（stem=0）五虎遁起丙寅，戌宫为甲戌、对宫辰宫为戊辰。
    // 紫微在午（index=6，命盘下标 4）时，天府在戌（命盘下标 8）。
    let input = Input {
        gender: Gender::Male,
        stem: Stem::from_index(0),
        branch: Branch::from_index(0),
        ziwei: Branch::from_index(6),
        month: Month::new(1),
        hour: Branch::from_index(0),
        main: None,
        decade: None,
        yearly: None,
        show_location_stars: true,
    };
    let default_chart = calculate(&input);
    let custom_chart = calculate_with_rules(&input, &custom);

    let default_tianfu = default_chart
        .palaces
        .iter()
        .flat_map(|palace| &palace.stars)
        .find(|star| star.id == StarId::Tianfu)
        .unwrap();
    assert_eq!(default_tianfu.birth, None);
    assert_eq!(default_tianfu.outward, None);
    assert_eq!(default_tianfu.inward, None);

    let tianfu_palace = custom_chart
        .palaces
        .iter()
        .find(|palace| palace.stars.iter().any(|star| star.id == StarId::Tianfu))
        .unwrap();
    assert_eq!(tianfu_palace.stem, Some(Stem::from_index(0).unwrap()));
    let custom_tianfu = tianfu_palace
        .stars
        .iter()
        .find(|star| star.id == StarId::Tianfu)
        .unwrap();
    assert_eq!(custom_tianfu.birth, Some(Transformation::A));
    assert_eq!(custom_tianfu.outward, Some(Transformation::A));
    assert_eq!(custom_tianfu.inward, None);
    assert_eq!(
        custom.transformation_for(Stem::from_index(0).unwrap(), StarId::Lianzhen),
        None
    );

    // 将对宫戊干（index=4）的化忌改为天府，验证向心四化遵循自定义规则。
    let mut inward_table = table;
    inward_table[4] = [
        StarId::Tanlang,
        StarId::Taiyin,
        StarId::Youbi,
        StarId::Tianfu,
    ];
    let inward_rules = RuleSet::from_transformations(inward_table);
    let inward_chart = calculate_with_rules(&input, &inward_rules);
    let inward_tianfu = inward_chart
        .palaces
        .iter()
        .flat_map(|palace| &palace.stars)
        .find(|star| star.id == StarId::Tianfu)
        .unwrap();
    assert_eq!(inward_tianfu.inward, Some(Transformation::D));
}
