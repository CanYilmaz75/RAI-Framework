//! Tests zu `event.rs`.

use super::*;
use serde_json::json;

/// Je ein Beispiel pro Variante; auch von anderen Tests nutzbar.
pub(crate) fn all_events() -> Vec<Event> {
    let call_id = CallId::from_parts(5, 5);
    let call = ToolCall {
        id: call_id,
        name: "read_file".into(),
        input: json!({"path": "x"}),
    };
    vec![
        Event::RunStarted {
            input: Message::user("hi"),
            config_digest: Digest::of(b"cfg"),
        },
        Event::ModelRequested { step: 1 },
        Event::TextDelta {
            step: 1,
            text: "ha".into(),
        },
        Event::ModelResponded {
            step: 1,
            message: Message::assistant("hallo"),
            usage: Usage {
                input_tokens: 3,
                output_tokens: 4,
                cached_tokens: 1,
            },
            stop: StopReason::EndTurn,
        },
        Event::ToolRequested { call },
        Event::ApprovalNeeded { call_id },
        Event::ApprovalResolved {
            call_id,
            decision: Decision::Allow,
            by: Approver::Human,
        },
        Event::ToolStarted { call_id },
        Event::ToolFinished {
            call_id,
            output: ToolOutput::text("ok"),
            is_error: false,
        },
        Event::Compacted {
            up_to_seq: 9,
            summary: Message::assistant("kurz"),
        },
        Event::MessageInjected {
            message: Message::user("noch etwas"),
        },
        Event::PlanUpdated {
            todos: vec![Todo {
                content: "Datei lesen".into(),
                status: TodoStatus::InProgress,
            }],
        },
        Event::ToolArgsEdited {
            call_id,
            input: json!({"path": "y"}),
        },
        Event::RunFinished {
            reason: FinishReason::LimitReached {
                limit: LimitKind::Steps,
            },
        },
        Event::RunFinished {
            reason: FinishReason::Error {
                message: "kaputt".into(),
            },
        },
    ]
}

#[test]
fn every_event_roundtrips_in_an_envelope() {
    for (seq, event) in all_events().into_iter().enumerate() {
        let envelope = Envelope {
            seq: seq as u64,
            run_id: RunId::from_parts(1, 1),
            ts: Timestamp(1_000),
            schema: SCHEMA_VERSION,
            event,
        };
        let json = serde_json::to_string(&envelope).unwrap();
        assert_eq!(
            serde_json::from_str::<Envelope>(&json).unwrap(),
            envelope,
            "{json}"
        );
    }
}

#[test]
fn only_text_delta_is_volatile() {
    for event in all_events() {
        assert_eq!(event.is_durable(), event.kind() != "text_delta");
    }
}

#[test]
fn kind_matches_serde_tag() {
    for event in all_events() {
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["type"], event.kind());
    }
}

#[test]
fn digest_is_stable_and_distinguishes() {
    assert_eq!(
        Digest::of(b""),
        Digest("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into())
    );
    assert_ne!(Digest::of(b"a"), Digest::of(b"b"));
    assert_eq!(Digest::of(b"a").to_string().len(), 64);
}

#[test]
fn decision_orders_by_strictness() {
    assert!(Decision::Allow < Decision::Ask && Decision::Ask < Decision::Deny);
}

#[test]
fn timestamp_arithmetic_saturates() {
    assert_eq!(Timestamp(5).plus_millis(10), Timestamp(15));
    assert_eq!(Timestamp(u64::MAX).plus_millis(1), Timestamp(u64::MAX));
    assert_eq!(Timestamp(15).millis_since(Timestamp(5)), 10);
    assert_eq!(Timestamp(5).millis_since(Timestamp(15)), 0);
}

/// Gespeicherte Logs bleiben lesbar: Das Format jedes Events ist in einer Datei festgehalten.
/// Ändert sich die Serialisierung, schlägt dieser Test fehl. Dann `SCHEMA_VERSION` erhöhen und
/// ein Upcasting für die alte Form schreiben, statt die Datei zu überschreiben. Nur für neue
/// Varianten wird sie mit `CAN_BLESS=1` neu geschrieben.
#[test]
fn stored_format_is_frozen() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/events-v1.jsonl"
    );
    let lines: Vec<String> = all_events()
        .into_iter()
        .filter(|event| event.is_durable())
        .enumerate()
        .map(|(seq, event)| {
            let envelope = Envelope {
                seq: seq as u64,
                run_id: RunId::from_parts(1, 1),
                ts: Timestamp(1_000),
                schema: SCHEMA_VERSION,
                event,
            };
            serde_json::to_string(&envelope).unwrap()
        })
        .collect();
    if std::env::var_os("CAN_BLESS").is_some() {
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }
    let golden = std::fs::read_to_string(path).unwrap();
    let golden: Vec<&str> = golden.lines().collect();
    for (line, wanted) in golden.iter().zip(&lines) {
        let read: Envelope = serde_json::from_str(line).unwrap();
        assert_eq!(
            &serde_json::to_string(&read).unwrap(),
            wanted,
            "Format geändert: {line}"
        );
    }
    assert_eq!(
        golden.len(),
        lines.len(),
        "neue Variante: mit CAN_BLESS=1 ergänzen"
    );
}
