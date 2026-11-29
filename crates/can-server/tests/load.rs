//! Last: viele Sitzungen gleichzeitig auf zwei Workern mit gemeinsamem Store.
//!
//! Der normale Lauf prüft 60 Sitzungen. Für einen echten Lasttest:
//! `CAN_LOAD_SESSIONS=2000 cargo test -p can-server --test load --release -- --ignored --nocapture`,
//! mit `CAN_TEST_POSTGRES_URL` gegen PostgreSQL statt gegen den Arbeitsspeicher.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use can_core::{
    AllowAll, CallId, Capabilities, Chunk, MemoryStore, Message, Provider, ProviderError,
    ProviderStream, Request, Role, StopReason, Store, ToolError, Usage,
};
use can_macros::tool;
use can_runtime::{Agent, SystemClock};
use can_server::{
    App, Directory, MemoryDirectory, Quota, Role as KeyRole, RunManager, SessionDirectory, router,
};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

/// Legt eine Notiz ab (hier nur zum Schein).
#[tool(effect = "write")]
async fn save_note(title: String) -> Result<String, ToolError> {
    Ok(format!("Notiz {title} gespeichert."))
}

/// Antwortet je nach Verlauf: erst ein Tool-Aufruf, nach dem Ergebnis eine Endantwort.
struct Scripted;

#[async_trait]
impl Provider for Scripted {
    fn capabilities(&self, _model: &str) -> Capabilities {
        Capabilities {
            tools: true,
            parallel_tool_calls: false,
            images: false,
            prompt_cache: false,
            context_window: 100_000,
            max_output: 1_000,
        }
    }

    async fn stream(&self, req: Request) -> Result<ProviderStream, ProviderError> {
        let usage = Usage {
            input_tokens: 10,
            output_tokens: 5,
            cached_tokens: 0,
        };
        let after_tool = req.messages.last().is_some_and(|m| m.role == Role::Tool);
        let chunks = if after_tool {
            vec![
                Chunk::TextDelta {
                    text: "fertig".into(),
                },
                Chunk::Done {
                    usage,
                    stop: StopReason::EndTurn,
                },
            ]
        } else {
            vec![
                Chunk::ToolCallStart {
                    index: 0,
                    id: CallId::new(),
                    name: "save_note".into(),
                },
                Chunk::ToolCallArgs {
                    index: 0,
                    delta: r#"{"title":"Last"}"#.into(),
                },
                Chunk::Done {
                    usage,
                    stop: StopReason::ToolUse,
                },
            ]
        };
        tokio::time::sleep(Duration::from_millis(5)).await;
        Ok(Box::pin(futures::stream::iter(chunks.into_iter().map(Ok))))
    }
}

async fn worker(name: &str, store: Arc<dyn Store>, sessions: Arc<dyn SessionDirectory>) -> String {
    let agent = Agent::builder()
        .provider(Scripted)
        .model("last")
        .tool(save_note)
        .policy(AllowAll)
        .store_arc(store.clone())
        .owner(name)
        .build()
        .unwrap();
    let runs = RunManager::new(
        HashMap::from([("helfer".to_owned(), agent)]),
        store,
        sessions,
    );
    let quota = Quota {
        max_concurrent_runs: 100_000,
        max_tokens: 0,
        max_cost_cents: 0,
    };
    let directory =
        Directory::new()
            .tenant("acme", quota)
            .key("ada-key", "acme", "ada", KeyRole::Operator);
    let app = Arc::new(App {
        runs,
        directory,
        clock: Arc::new(SystemClock),
        memory: Arc::new(can_core::InMemoryBank::new()),
        schedules: Arc::default(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router(app)).await.unwrap() });
    base
}

async fn storage() -> (Arc<dyn Store>, Arc<dyn SessionDirectory>) {
    match std::env::var("CAN_TEST_POSTGRES_URL")
        .ok()
        .filter(|url| !url.is_empty())
    {
        Some(url) => (
            Arc::new(can_store::PostgresStore::connect(&url).await.unwrap()),
            Arc::new(can_server::PostgresDirectory::connect(&url).await.unwrap()),
        ),
        None => (
            Arc::new(MemoryStore::new()),
            Arc::new(MemoryDirectory::new()),
        ),
    }
}

/// Startet `count` Sitzungen abwechselnd auf zwei Workern und prüft jedes Log.
async fn many_sessions(count: usize) {
    let (store, sessions) = storage().await;
    let bases = [
        worker("worker-a", store.clone(), sessions.clone()).await,
        worker("worker-b", store.clone(), sessions.clone()).await,
    ];
    let client = Client::new();
    let started = Instant::now();
    let created = futures::future::join_all((0..count).map(|i| {
        let (client, base) = (client.clone(), bases[i % 2].clone());
        async move {
            let response = client
                .post(format!("{base}/v1/sessions"))
                .bearer_auth("ada-key")
                .json(&json!({"agent": "helfer", "input": format!("Aufgabe {i}")}))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::CREATED);
            let body: Value = response.json().await.unwrap();
            body["session_id"].as_str().unwrap().parse().unwrap()
        }
    }))
    .await;
    let created: Vec<can_core::SessionId> = created;
    let mut pending = created.clone();
    let deadline = Instant::now() + Duration::from_secs(120);
    while !pending.is_empty() {
        assert!(
            Instant::now() < deadline,
            "{} Sitzungen nicht fertig",
            pending.len()
        );
        let mut open = Vec::new();
        for id in pending {
            let meta = sessions.get(id).await.unwrap().unwrap();
            if meta.status != can_server::SessionStatus::Idle {
                open.push(id);
            }
        }
        pending = open;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let elapsed = started.elapsed();
    for id in created {
        let log = store.load(id).await.unwrap();
        let seqs: Vec<u64> = log.iter().map(|e| e.seq).collect();
        assert_eq!(
            seqs,
            (0..log.len() as u64).collect::<Vec<_>>(),
            "Lücken in {id}"
        );
        let kinds: Vec<&str> = log.iter().map(|e| e.event.kind()).collect();
        assert_eq!(
            kinds.iter().filter(|k| **k == "tool_started").count(),
            1,
            "{kinds:?}"
        );
        assert_eq!(kinds.last(), Some(&"run_finished"));
        let state = can_core::RunState::fold(can_core::RunConfig::default(), &log);
        assert_eq!(state.last_assistant_text(), "fertig");
        let _: &Message = state.messages.last().unwrap();
    }
    eprintln!(
        "{count} Sitzungen in {:.2} s ({:.0} pro Sekunde)",
        elapsed.as_secs_f64(),
        count as f64 / elapsed.as_secs_f64()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sixty_sessions_on_two_workers() {
    many_sessions(60).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "Lasttest; von Hand mit --ignored"]
async fn load_test() {
    let count = std::env::var("CAN_LOAD_SESSIONS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1_000);
    many_sessions(count).await;
}
