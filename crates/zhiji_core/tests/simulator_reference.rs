use serde_json::{Value, json};
use std::collections::HashSet;
use zhiji_core::{
    Branch, Direction, Gender, Input, Month, RuleSet, StarId, Stem, Transformation, calculate,
};

/// 将领域星曜身份映射为参考模拟器历史输出中的星名（含其中“左辅”简繁混写）。
fn simulator_star_name(id: StarId) -> &'static str {
    match id {
        StarId::Zuofu => "左辅",
        _ => id.traditional_name(),
    }
}

const ORACLE_OVERRIDE: &str = "ZHIJI_SIMULATOR_ORACLE";
const FIXED_ORACLE: &str = include_str!("../../../tests/fixtures/simulator-oracle.json");

/// 区分必需字段缺失和显式的 null。
fn required<'a>(object: &'a Value, key: &str, at: &str) -> &'a Value {
    object
        .get(key)
        .unwrap_or_else(|| panic!("{at}: missing required field '{key}'"))
}

/// 将参考 JSON 中允许为空的字符串解析为领域类型，并保留输入位置。
fn opt_parse<T: std::str::FromStr>(input: &Value, key: &str, at: &str) -> Option<T>
where
    T::Err: std::fmt::Debug,
{
    let value = required(input, key, at);
    if value.is_null() {
        return None;
    }
    let text = value
        .as_str()
        .unwrap_or_else(|| panic!("{at}.{key}: expected a string or null"));
    Some(
        text.parse()
            .unwrap_or_else(|error| panic!("{at}.{key}: invalid value {text:?}: {error:?}")),
    )
}

/// 逐字段比较并保留差异位置。
fn compare_fields(expected: &Value, at: &str, actual: &[(&str, Value)]) {
    for (key, value) in actual {
        assert_eq!(value, required(expected, key, at), "{at}: {key}");
    }
}

/// 将四化转换为参考 JSON 的代码或空值。
fn code(value: Option<Transformation>) -> Value {
    value.map_or(Value::Null, |item| json!(item.code()))
}

#[test]
/// 按固定独立样例逐宫逐星比较结果。
fn reference_cases_match_every_palace_and_star() {
    let override_path = std::env::var_os(ORACLE_OVERRIDE);
    let using_fixed_oracle = override_path.is_none();
    let (source, contents) = match override_path {
        Some(path) => {
            let path = std::path::PathBuf::from(path);
            let source = path.display().to_string();
            let contents = std::fs::read_to_string(path)
                .unwrap_or_else(|error| panic!("{source}: cannot read reference fixture: {error}"));
            (source, contents)
        }
        None => (
            "tests/fixtures/simulator-oracle.json".to_owned(),
            FIXED_ORACLE.to_owned(),
        ),
    };
    let fixture: Value = serde_json::from_str(&contents)
        .unwrap_or_else(|error| panic!("{source}: invalid reference JSON: {error}"));
    let cases = required(&fixture, "cases", &source)
        .as_array()
        .unwrap_or_else(|| panic!("{source}: 'cases' must be an array"));
    assert!(!cases.is_empty(), "{source}: no reference cases");

    let mut ids = HashSet::new();
    let mut tested_stems = HashSet::new();
    for (index, case) in cases.iter().enumerate() {
        let at = format!("{source}: cases[{index}]");
        let input = required(case, "input", &at);
        let input_at = format!("{at}.input");
        let id = required(input, "id", &input_at)
            .as_str()
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| panic!("{input_at}.id: expected a nonempty string"));
        assert!(ids.insert(id), "{input_at}.id: duplicate case ID {id:?}");

        let at = format!("{at} ({id})");
        let input_at = format!("{at}.input");
        let month = required(input, "month", &input_at);
        let model = Input {
            gender: match required(input, "gender", &input_at).as_str() {
                Some("男") => Gender::Male,
                Some("女") => Gender::Female,
                other => panic!("{input_at}.gender: invalid value {other:?}"),
            },
            stem: opt_parse::<Stem>(input, "stem", &input_at),
            branch: opt_parse::<Branch>(input, "branch", &input_at),
            ziwei: opt_parse::<Branch>(input, "ziwei", &input_at),
            month: if month.is_null() {
                None
            } else {
                Some(
                    month
                        .as_u64()
                        .and_then(|value| u8::try_from(value).ok())
                        .and_then(Month::new)
                        .unwrap_or_else(|| {
                            panic!("{input_at}.month: expected 1 through 12 or null")
                        }),
                )
            },
            hour: opt_parse::<Branch>(input, "hour", &input_at),
            main: opt_parse::<Branch>(input, "manualMain", &input_at),
            decade: opt_parse::<Branch>(input, "decade", &input_at),
            yearly: opt_parse::<Branch>(input, "yearly", &input_at),
            show_location_stars: required(input, "showLocationStar", &input_at)
                .as_bool()
                .unwrap_or_else(|| panic!("{input_at}.showLocationStar: expected a boolean")),
        };

        let chart = calculate(&model);
        let expected = required(case, "expected", &at);
        let expected_at = format!("{at}.expected");
        let direction = chart.direction.map(|direction| match direction {
            Direction::Forward => "顺",
            Direction::Reverse => "逆",
        });
        compare_fields(
            expected,
            &expected_at,
            &[
                ("mainBranch", json!(chart.main.map(Branch::name))),
                ("decadeDirection", json!(direction)),
            ],
        );
        let five_element = required(expected, "fiveElement", &expected_at);
        if !five_element.is_null() || chart.five_element.is_some() {
            compare_fields(
                five_element,
                &format!("{expected_at}.fiveElement"),
                &[
                    (
                        "fiveElementNum",
                        json!(chart.five_element.map(|e| e.number)),
                    ),
                    ("fiveElementName", json!(chart.five_element.map(|e| e.name))),
                ],
            );
        }

        let palaces = required(expected, "palaces", &expected_at)
            .as_array()
            .unwrap_or_else(|| panic!("{expected_at}.palaces: expected an array"));
        assert_eq!(
            palaces.len(),
            chart.palaces.len(),
            "{expected_at}.palaces: count"
        );
        let flying = required(expected, "flyingStarsByPalace", &expected_at);
        let flying_at = format!("{expected_at}.flyingStarsByPalace");
        for (i, (palace, want)) in chart.palaces.iter().zip(palaces).enumerate() {
            let branch = palace.branch.name();
            let palace_at = format!("{expected_at}.palaces[{i}] ({branch})");
            let palace_stem = palace.stem;
            tested_stems.extend(palace_stem.map(Stem::index));
            compare_fields(
                flying,
                &flying_at,
                &[(
                    branch,
                    json!(palace_stem.map(|stem| {
                        RuleSet::DEFAULT
                            .transformed_stars(stem)
                            .map(simulator_star_name)
                    })),
                )],
            );
            let stars: Vec<_> = palace
                .stars
                .iter()
                .map(|star| {
                    json!({
                        "name": simulator_star_name(star.id),
                        "birthTransformation": code(star.birth),
                        "outwardTransformation": code(star.outward),
                        "inwardTransformation": code(star.inward),
                    })
                })
                .collect();
            compare_fields(
                want,
                &palace_at,
                &[
                    ("branch", json!(branch)),
                    ("stem", json!(palace.stem.map(Stem::name))),
                    ("name", json!(palace.name)),
                    ("decadeName", json!(palace.decade_name)),
                    (
                        "decadeRange",
                        json!(palace.decade_range.map(|(a, b)| [a, b])),
                    ),
                    (
                        "yearlyAge",
                        json!(palace.yearly_age.map(|n| format!("{n} 歲"))),
                    ),
                    ("yearlyName", json!(palace.yearly_name)),
                    ("isLaiYin", json!(palace.is_laiyin)),
                    ("stars", json!(stars)),
                ],
            );
        }
    }
    if using_fixed_oracle {
        assert_eq!(tested_stems.len(), 10, "固定样例应覆盖十天干的四化");
    }
    println!("{source}: compared {} reference cases", cases.len());
}

/// 通过正常的比对测试进程检查无效参考文件的退出状态和定位信息。
fn assert_invalid_override(name: &str, fixture: Value, expected: &[&str]) {
    use std::{io::Write, process::Command};

    let path =
        std::env::temp_dir().join(format!("zhiji-oracle-{name}-{}.json", std::process::id()));
    let mut file = std::fs::File::options()
        .create_new(true)
        .write(true)
        .open(&path)
        .unwrap();
    file.write_all(fixture.to_string().as_bytes()).unwrap();
    drop(file);

    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "reference_cases_match_every_palace_and_star",
            "--nocapture",
        ])
        .env(ORACLE_OVERRIDE, &path)
        .output();
    std::fs::remove_file(&path).unwrap();
    let output = output.unwrap();
    assert!(
        !output.status.success(),
        "invalid reference fixture {name} passed"
    );
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(path.to_string_lossy().as_ref()), "{error}");
    for fragment in expected {
        assert!(error.contains(fragment), "{error}");
    }
}

#[test]
/// 空参考文件必须让正常的比对测试进程失败。
fn empty_reference_override_fails_in_the_test_runner() {
    assert_invalid_override("empty", json!({"cases": []}), &["no reference cases"]);
}

#[test]
/// 重复样例标识必须失败并指出发生重复的位置。
fn duplicate_reference_ids_fail_in_the_test_runner() {
    let fixture: Value = serde_json::from_str(FIXED_ORACLE).unwrap();
    let case = &fixture["cases"][0];
    assert_invalid_override(
        "duplicate",
        json!({"cases": [case, case]}),
        &[
            "cases[1].input.id",
            "duplicate case ID",
            "jiazi-male-month-hour",
        ],
    );
}

#[test]
/// 曾经为空的输入和输出字段缺失时也要报错。
fn missing_nullable_reference_fields_fail_in_the_test_runner() {
    let fixture: Value = serde_json::from_str(FIXED_ORACLE).unwrap();
    let mut input = fixture["cases"][0].clone();
    input["input"].as_object_mut().unwrap().remove("manualMain");
    assert_invalid_override(
        "missing-input",
        json!({"cases": [input]}),
        &[
            "jiazi-male-month-hour",
            "missing required field 'manualMain'",
        ],
    );

    let mut output = fixture["cases"][0].clone();
    output["expected"]["palaces"][0]
        .as_object_mut()
        .unwrap()
        .remove("yearlyName");
    assert_invalid_override(
        "missing-output",
        json!({"cases": [output]}),
        &["palaces[0]", "missing required field 'yearlyName'"],
    );
}

#[test]
/// 验证部分输入对应的模拟器状态。
fn partial_inputs_match_the_simulator_states() {
    let chart = calculate(&Input::default());
    assert_eq!(chart.main, None);
    assert_eq!(chart.five_element, None);
    assert!(
        chart
            .palaces
            .iter()
            .all(|p| p.stem.is_none() && p.name.is_none() && p.stars.is_empty())
    );
    assert_eq!(chart.palaces[0].branch.name(), "寅");
    assert_eq!(chart.palaces[11].branch.name(), "丑");

    let chart = calculate(&Input {
        month: Month::new(1),
        ..Input::default()
    });
    assert_eq!(chart.main, None);
    assert_eq!(chart.palaces[2].stars[0].id, StarId::Zuofu);
    assert_eq!(chart.palaces[8].stars[0].id, StarId::Youbi);
    assert!(chart.palaces.iter().all(|p| p.decade_range.is_none()));
}

#[test]
/// 验证编号范围和手动命宫边界。
fn indices_and_manual_main_are_bounded() {
    assert!(Stem::from_index(10).is_none());
    assert!(Branch::from_index(12).is_none());
    assert!(Month::new(0).is_none());
    assert!(Month::new(13).is_none());
    let chart = calculate(&Input {
        month: Month::new(1),
        hour: Some("子".parse().unwrap()),
        main: Some("午".parse().unwrap()),
        ..Input::default()
    });
    assert_eq!(chart.main.unwrap().name(), "午");
    assert_eq!(chart.decade.unwrap().name(), "午");
}
