//! Tests zu `message.rs`.

use super::*;
use serde_json::json;

fn roundtrip<T: Serialize + for<'a> Deserialize<'a> + PartialEq + std::fmt::Debug>(value: &T) {
    let json = serde_json::to_string(value).unwrap();
    assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value, "{json}");
}

#[test]
fn every_content_block_roundtrips() {
    let id = CallId::from_parts(1, 1);
    let message = Message {
        role: Role::Assistant,
        content: vec![
            ContentBlock::Text("hallo".into()),
            ContentBlock::Image {
                media_type: "image/png".into(),
                data: Bytes(vec![0, 255, 16]),
            },
            ContentBlock::ToolUse {
                id,
                name: "read_file".into(),
                input: json!({"path": "a"}),
            },
            ContentBlock::ToolResult {
                call_id: id,
                output: ToolOutput::text("ok"),
                is_error: false,
            },
            ContentBlock::Reasoning {
                text: "hm".into(),
                signature: Some("sig".into()),
            },
        ],
    };
    roundtrip(&message);
}

#[test]
fn constructors_and_text() {
    assert_eq!(Message::user("a").role, Role::User);
    assert_eq!(Message::assistant("b").text(), "b");
    assert_eq!(Message::from("c"), Message::user("c"));
    assert_eq!(Message::from(String::from("d")), Message::user("d"));
}

#[test]
fn tool_uses_keeps_order() {
    let (a, b) = (CallId::from_parts(1, 1), CallId::from_parts(1, 2));
    let message = Message {
        role: Role::Assistant,
        content: vec![
            ContentBlock::ToolUse {
                id: a,
                name: "x".into(),
                input: json!({}),
            },
            ContentBlock::Text("dazwischen".into()),
            ContentBlock::ToolUse {
                id: b,
                name: "y".into(),
                input: json!({}),
            },
        ],
    };
    let ids: Vec<CallId> = message.tool_uses().iter().map(|call| call.id).collect();
    assert_eq!(ids, vec![a, b]);
}

#[test]
fn tool_output_text_ignores_images() {
    let output = ToolOutput(vec![
        OutputBlock::Text("a".into()),
        OutputBlock::Image {
            media_type: "image/png".into(),
            data: Bytes(vec![1]),
        },
        OutputBlock::Text("b".into()),
    ]);
    assert_eq!(output.as_text(), "ab");
    assert_eq!(ToolOutput::from("x"), ToolOutput::from(String::from("x")));
    roundtrip(&output);
}

#[test]
fn bytes_reject_bad_hex() {
    assert!(serde_json::from_str::<Bytes>("\"abc\"").is_err());
    assert!(serde_json::from_str::<Bytes>("\"zz\"").is_err());
    assert_eq!(
        serde_json::to_string(&Bytes(vec![10, 171])).unwrap(),
        "\"0aab\""
    );
}

#[test]
fn pricing_turns_usage_into_cost() {
    let pricing = Pricing {
        input_per_million: 3.0,
        output_per_million: 15.0,
        cached_per_million: Some(0.3),
    };
    let usage = Usage {
        input_tokens: 1_000_000,
        output_tokens: 200_000,
        cached_tokens: 400_000,
    };
    assert!((pricing.cost(usage) - (0.6 * 3.0 + 0.4 * 0.3 + 0.2 * 15.0)).abs() < 1e-9);
    let flat = Pricing {
        input_per_million: 2.0,
        ..Pricing::default()
    };
    assert!(
        (flat.cost(usage) - 2.0).abs() < 1e-9,
        "ohne Cache-Preis gilt der Eingabepreis"
    );
    assert_eq!(Pricing::default().cost(usage), 0.0);
}

#[test]
fn usage_adds_and_totals() {
    let mut usage = Usage {
        input_tokens: 1,
        output_tokens: 2,
        cached_tokens: 3,
    };
    usage.add(Usage {
        input_tokens: 10,
        output_tokens: u64::MAX,
        cached_tokens: 0,
    });
    assert_eq!(usage.input_tokens, 11);
    assert_eq!(usage.output_tokens, u64::MAX);
    assert_eq!(usage.total(), u64::MAX);
    roundtrip(&usage);
    roundtrip(&StopReason::MaxTokens);
}
