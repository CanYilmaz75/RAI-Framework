//! Tests gegen echte Anbieter und ihre Aufzeichnungen.
//!
//! **Live:** Nur mit `CAN_LIVE`, einer Liste aus `anbieter:modell`, etwa
//! `CAN_LIVE="openai:gpt-5-mini,anthropic:claude-haiku-5-5,ollama:llama3.2"`. Schlüssel kommen aus
//! den üblichen Variablen (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, …); `CAN_LIVE_REGION`,
//! `CAN_LIVE_PROJECT`, `CAN_LIVE_LOCATION` und `CAN_LIVE_BASE_URL` ergänzen die Einstellungen.
//! Mit `CAN_LIVE_RECORD=1` landen die Antworten als Aufzeichnung in `tests/recordings`.
//!
//! **Replay:** Jede Aufzeichnung in `tests/recordings` läuft bei jedem `cargo test` mit, ohne
//! Netz und ohne Kosten, und muss dieselben Erwartungen erfüllen.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use can::prelude::*;
use can::providers::{FakeProvider, ProviderSettings, Recording};
use can_core::{Event, FinishReason};

/// Addiert zwei ganze Zahlen.
#[tool(effect = "read_only", idempotent)]
async fn add(a: i64, b: i64) -> Result<String, ToolError> {
    Ok((a + b).to_string())
}

fn recordings() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/recordings")
}

/// Die Szenarien: Name und Prüfung des Ergebnisses.
const SCENARIOS: &[&str] = &["text", "tool", "cancel"];

fn agent(provider: Arc<dyn Provider>, model: &str) -> Agent {
    Agent::builder()
        .provider_arc(provider)
        .model(model)
        .system("Du bist ein knapper Testassistent.")
        .tool(add)
        .policy(AllowAll)
        .build()
        .unwrap()
}

/// Führt ein Szenario aus und prüft es. `live` erlaubt Prüfungen, die nur mit Streaming gehen.
async fn scenario(name: &str, provider: Arc<dyn Provider>, model: &str) {
    let agent = agent(provider, model);
    match name {
        "text" => {
            let mut run = agent
                .run(SessionId::new(), "Antworte nur mit dem Wort Banane.")
                .await
                .unwrap();
            let mut deltas = 0;
            while let Some(event) = run.next().await {
                if matches!(event.unwrap().event, Event::TextDelta { .. }) {
                    deltas += 1;
                }
            }
            let outcome = run.outcome().await.unwrap();
            assert_eq!(outcome.reason, FinishReason::Completed);
            assert!(
                outcome.text.to_lowercase().contains("banane"),
                "{}",
                outcome.text
            );
            assert!(outcome.usage.output_tokens > 0, "Verbrauch fehlt");
            assert!(deltas > 0, "kein Streaming");
        }
        "tool" => {
            let mut run = agent
                .run(
                    SessionId::new(),
                    "Was ist 17 plus 25? Rechne mit dem Tool add und nenne nur das Ergebnis.",
                )
                .await
                .unwrap();
            let mut calls = Vec::new();
            while let Some(event) = run.next().await {
                if let Event::ToolRequested { call } = event.unwrap().event {
                    calls.push(call);
                }
            }
            let outcome = run.outcome().await.unwrap();
            assert_eq!(outcome.reason, FinishReason::Completed);
            assert!(
                calls.iter().any(|call| call.name == "add"),
                "kein Tool-Aufruf"
            );
            assert!(outcome.text.contains("42"), "{}", outcome.text);
        }
        "cancel" => {
            let mut run = agent
                .run(
                    SessionId::new(),
                    "Zähle langsam von 1 bis 200, jede Zahl auf eine Zeile.",
                )
                .await
                .unwrap();
            while let Some(event) = run.next().await {
                if matches!(event.unwrap().event, Event::TextDelta { .. }) {
                    run.cancel();
                }
            }
            assert_eq!(run.outcome().await.unwrap().reason, FinishReason::Cancelled);
        }
        other => panic!("unbekanntes Szenario {other}"),
    }
}

fn settings(kind: &str) -> ProviderSettings {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    ProviderSettings {
        kind: kind.to_owned(),
        region: var("CAN_LIVE_REGION"),
        project: var("CAN_LIVE_PROJECT"),
        location: var("CAN_LIVE_LOCATION"),
        base_url: var("CAN_LIVE_BASE_URL"),
        ..ProviderSettings::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn live_providers() {
    let Some(targets) = std::env::var("CAN_LIVE").ok().filter(|v| !v.is_empty()) else {
        eprintln!("CAN_LIVE ist nicht gesetzt: Live-Tests übersprungen");
        return;
    };
    let record = std::env::var_os("CAN_LIVE_RECORD").is_some();
    let lookup = |name: &str| std::env::var(name).ok();
    for target in targets.split(',').map(str::trim) {
        let (kind, model) = target.split_once(':').expect("Form anbieter:modell");
        for name in SCENARIOS {
            eprintln!("live: {kind} {model} {name}");
            let provider = settings(kind).build(&lookup).unwrap();
            let provider: Arc<dyn Provider> = if record {
                let path = recordings().join(format!("{kind}-{name}.jsonl"));
                let _ = std::fs::remove_file(&path);
                Arc::new(Recording::new(provider, path))
            } else {
                provider
            };
            scenario(name, provider, model).await;
        }
    }
}

/// Aufzeichnungen heißen `<anbieter>-<szenario>.jsonl`.
#[tokio::test]
async fn recorded_runs_still_pass() {
    let Ok(entries) = std::fs::read_dir(recordings()) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(name) = SCENARIOS.iter().find(|s| stem.ends_with(&format!("-{s}"))) else {
            continue;
        };
        // Abbruch hängt am Zeitpunkt, nicht an der Antwort; im Replay nicht sinnvoll.
        if *name == "cancel" {
            continue;
        }
        eprintln!("replay: {stem}");
        let provider = FakeProvider::from_recording(&path).unwrap();
        scenario(name, Arc::new(provider), "aufgezeichnet").await;
    }
}
