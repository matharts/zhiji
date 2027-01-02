use super::*;
use crate::annotation::{Ink, Mark, MarkKind, Weight};
use crate::color::{Palette, Rgb};
use crate::session::{Display, SelfDirection};
use crate::workspace::comments::Comment;
use serde_json::json;
use zhiji_core::Transformation;

/// 验证 18 颗星曜的磁盘枚举键与 `StarId::key` 一一对应，并拒绝中文拼写或未知值。
#[test]
fn star_enum_uses_stable_keys_and_rejects_chinese_names() {
    use zhiji_core::StarId;

    for star in StarId::ALL {
        let encoded = serde_json::to_value(DraftStar::from(star)).unwrap();
        assert_eq!(encoded, json!(star.key()));
        let decoded: DraftStar = serde_json::from_value(encoded).unwrap();
        assert_eq!(StarId::from(decoded), star);
    }

    for invalid in ["左辅", "左輔", "天機", "廉贞", "unknown"] {
        assert!(
            serde_json::from_value::<DraftStar>(json!(invalid)).is_err(),
            "unexpectedly accepted star key: {invalid}"
        );
    }
}

/// 验证显示与配色只通过固定字段名进入命例文件。
#[test]
fn display_and_palette_have_fixed_fields() {
    let display = Display {
        laiyin: false,
        stem: true,
        branch: false,
        palace: true,
        yearly: false,
        birth: [true, false, true, false],
        self_transform: [false, true, false, true],
        self_direction: SelfDirection::Outward,
    };
    let encoded = serde_json::to_value(DraftDisplay::from(display.clone())).unwrap();
    assert_eq!(
        encoded,
        json!({
            "laiyin": false,
            "stem": true,
            "branch": false,
            "palace": true,
            "yearly": false,
            "birth": [true, false, true, false],
            "self_transform": [false, true, false, true],
            "self_direction": "outward"
        })
    );
    assert_eq!(
        Display::from(serde_json::from_value::<DraftDisplay>(encoded).unwrap()),
        display
    );

    let mut palette = Palette::default();
    palette.set_color(Transformation::A, Rgb(1, 2, 3));
    palette.set_color(Transformation::D, Rgb(250, 251, 252));
    palette.set_opacity(Transformation::B, 17);
    palette.set_opacity(Transformation::C, 231);
    let encoded = serde_json::to_value(DraftPalette::from(palette.clone())).unwrap();
    assert_eq!(
        encoded,
        json!({
            "colors": [
                [1, 2, 3],
                [128, 0, 128],
                [15, 120, 230],
                [250, 251, 252]
            ],
            "opacity": [255, 17, 231, 255]
        })
    );
    assert_eq!(
        Palette::from(serde_json::from_value::<DraftPalette>(encoded).unwrap()),
        palette
    );
}

/// 验证全部墨色、线宽和标注种类使用约定的枚举拼写与数据形状。
#[test]
fn mark_enums_have_fixed_encodings() {
    for (ink, name) in [
        (Ink::Red, "Red"),
        (Ink::Orange, "Orange"),
        (Ink::Yellow, "Yellow"),
        (Ink::Green, "Green"),
        (Ink::Blue, "Blue"),
        (Ink::Black, "Black"),
        (Ink::Indigo, "Indigo"),
        (Ink::Teal, "Teal"),
        (Ink::Jade, "Jade"),
        (Ink::Violet, "Violet"),
        (Ink::Gold, "Gold"),
        (Ink::Graphite, "Graphite"),
    ] {
        let encoded = serde_json::to_value(DraftInk::from(ink)).unwrap();
        assert_eq!(encoded, json!(name));
    }
    assert_eq!(
        serde_json::to_value(DraftInk::from(Ink::Custom(1, 2, 3))).unwrap(),
        json!({"Custom": [1, 2, 3]})
    );

    for (weight, name) in [
        (Weight::Thin, "Thin"),
        (Weight::Medium, "Medium"),
        (Weight::Thick, "Thick"),
    ] {
        assert_eq!(
            serde_json::to_value(DraftWeight::from(weight)).unwrap(),
            json!(name)
        );
    }

    for (kind, expected) in [
        (
            MarkKind::Pen(vec![[1.0, 2.0], [3.0, 4.0]]),
            json!({"Pen": [[1.0, 2.0], [3.0, 4.0]]}),
        ),
        (
            MarkKind::Highlighter(vec![[5.0, 6.0]]),
            json!({"Highlighter": [[5.0, 6.0]]}),
        ),
        (
            MarkKind::Line([1.0, 2.0], [3.0, 4.0]),
            json!({"Line": [[1.0, 2.0], [3.0, 4.0]]}),
        ),
        (
            MarkKind::Arrow([1.0, 2.0], [3.0, 4.0]),
            json!({"Arrow": [[1.0, 2.0], [3.0, 4.0]]}),
        ),
        (
            MarkKind::Rectangle([1.0, 2.0], [3.0, 4.0]),
            json!({"Rectangle": [[1.0, 2.0], [3.0, 4.0]]}),
        ),
        (
            MarkKind::Ellipse([1.0, 2.0], [3.0, 4.0]),
            json!({"Ellipse": [[1.0, 2.0], [3.0, 4.0]]}),
        ),
        (
            MarkKind::Text {
                origin: [1.0, 2.0],
                value: "文字".into(),
                size: 18.0,
            },
            json!({"Text": {"origin": [1.0, 2.0], "value": "文字", "size": 18.0}}),
        ),
    ] {
        assert_eq!(
            serde_json::to_value(DraftMarkKind::from(kind)).unwrap(),
            expected
        );
    }
}

/// 验证批注的保留字段只在约定条件下写出，并接受缺省形状。
#[test]
fn comment_optional_fields_keep_their_defaults() {
    let comment = Comment {
        position: [10.0, 20.0],
        title: "主题".into(),
        body: "说明".into(),
        marks: Vec::new(),
        visible: true,
    };
    assert_eq!(
        serde_json::to_value(DraftComment::from(comment)).unwrap(),
        json!({"position": [10.0, 20.0], "title": "主题", "body": "说明"})
    );

    let hidden = Comment {
        position: [10.0, 20.0],
        title: "主题".into(),
        body: "说明".into(),
        marks: vec![Mark {
            ink: Ink::Indigo,
            weight: Weight::Medium,
            stroke_width: 2.5,
            kind: MarkKind::Line([1.0, 2.0], [3.0, 4.0]),
        }],
        visible: false,
    };
    let encoded = serde_json::to_value(DraftComment::from(hidden)).unwrap();
    assert_eq!(encoded["visible"], false);
    assert_eq!(
        encoded["marks"][0]["kind"],
        json!({"Line": [[1.0, 2.0], [3.0, 4.0]]})
    );

    let decoded: DraftComment = serde_json::from_value(json!({
        "position": [10.0, 20.0],
        "title": "主题",
        "body": "说明"
    }))
    .unwrap();
    assert!(decoded.marks.is_empty());
    assert!(decoded.visible);
}

/// 验证合成样例使用当前顶层字段，不含 version，并保留缺省省略。
#[test]
fn checked_in_sample_fixture_matches_the_current_shape() {
    let document: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../fixtures/draft/sample.ziwei")).unwrap();
    let fields = document
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    for field in ["input", "display", "palette", "flying", "marks", "visible"] {
        assert!(fields.contains(&field), "missing top-level field {field}");
    }
    assert_eq!(fields.len(), 6);
    assert!(document.get("version").is_none());
    assert!(document["display"].get("self_direction").is_none());
    assert!(document.get("comments").is_none());
    assert_eq!(document["palette"]["colors"][0], json!([34, 139, 34]));
    assert_eq!(document["marks"][0]["ink"], "Red");
    assert_eq!(
        document["marks"][0]["kind"],
        json!({"Rectangle": [[198.32129, 198.0], [297.0, 264.0]]})
    );
}

/// 验证未知字段与未知枚举值在格式层被拒绝。
#[test]
fn format_rejects_unrecorded_fields_and_enum_names() {
    assert!(
        serde_json::from_value::<DraftComment>(json!({
            "position": [1.0, 2.0], "title": "题", "body": "", "extra": true
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<DraftMark>(json!({
            "ink": "Pink", "weight": "Medium", "stroke_width": 2.5,
            "kind": {"Line": [[1.0, 2.0], [3.0, 4.0]]}
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<DraftMark>(json!({
            "ink": "Indigo", "weight": "Heavy", "stroke_width": 2.5,
            "kind": {"Line": [[1.0, 2.0], [3.0, 4.0]]}
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<DraftComment>(json!({
            "position": [1.0, 2.0], "title": "题", "body": ""
        }))
        .is_ok()
    );
}

/// 验证文档列出的必需字段缺失时在格式层失败。
#[test]
fn format_rejects_missing_required_fields() {
    assert!(
        serde_json::from_value::<DraftComment>(json!({
            "title": "题", "body": ""
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<DraftMark>(json!({
            "ink": "Indigo", "weight": "Medium", "stroke_width": 2.5
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<DraftDisplay>(json!({
            "laiyin": true,
            "stem": true,
            "branch": true,
            "palace": true,
            "yearly": true,
            "birth": [true, true, true, true]
        }))
        .is_err()
    );
}
