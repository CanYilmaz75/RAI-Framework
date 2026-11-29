//! Zugriffsschutz über alle Endpunkte: ohne gültigen Schlüssel 401, fremde Mandanten sehen
//! nichts (404), die Rolle `viewer` darf nur lesen (403).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use can_providers::FakeProvider;
use common::{Server, serve};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};

/// Ein Aufruf mit beliebiger Methode; `None` schickt keinen Schlüssel.
async fn call(
    server: &Server,
    key: Option<&str>,
    method: Method,
    path: &str,
    body: Value,
) -> StatusCode {
    let mut request = Client::new().request(method.clone(), format!("{}{path}", server.base));
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    if method != Method::GET && method != Method::DELETE {
        request = request.json(&body);
    }
    request.send().await.unwrap().status()
}

/// Alle Endpunkte unter `/v1`, bezogen auf eine Sitzung und einen Gedächtniseintrag.
fn endpoints(session: &str, memory: &str) -> Vec<(Method, String, Value, bool)> {
    let call_id = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
    let s = format!("/v1/sessions/{session}");
    // (Methode, Pfad, Inhalt, braucht mehr als `viewer`); `verify` ist dem Admin vorbehalten.
    vec![
        (Method::GET, "/v1/agents".into(), json!({}), false),
        (Method::GET, "/v1/sessions".into(), json!({}), false),
        (
            Method::POST,
            "/v1/sessions".into(),
            json!({"agent": "helfer", "input": "x"}),
            true,
        ),
        (Method::GET, s.clone(), json!({}), false),
        (Method::GET, format!("{s}/log"), json!({}), false),
        (Method::GET, format!("{s}/events"), json!({}), false),
        (Method::GET, format!("{s}/verify"), json!({}), true),
        (
            Method::POST,
            format!("{s}/messages"),
            json!({"input": "x"}),
            true,
        ),
        (Method::POST, format!("{s}/cancel"), json!({}), true),
        (Method::POST, format!("{s}/resume"), json!({}), true),
        (Method::POST, format!("{s}/fork"), json!({"at": 0}), true),
        (
            Method::POST,
            format!("{s}/approvals/{call_id}"),
            json!({"decision": "allow"}),
            true,
        ),
        (Method::DELETE, s.clone(), json!({}), true),
        (Method::GET, "/v1/approvals".into(), json!({}), false),
        (Method::GET, "/v1/memories".into(), json!({}), false),
        (
            Method::POST,
            "/v1/memories".into(),
            json!({"text": "x"}),
            true,
        ),
        (
            Method::DELETE,
            format!("/v1/memories/{memory}"),
            json!({}),
            true,
        ),
        (Method::GET, "/v1/schedules".into(), json!({}), false),
    ]
}

async fn prepared() -> (Server, String, String) {
    let server = serve(FakeProvider::new().text("geheim für acme")).await;
    let session = server.create("ada-key", "hi").await;
    server.wait_status("ada-key", &session, "idle").await;
    let (_, body) = server
        .post("ada-key", "/v1/memories", json!({"text": "acme intern"}))
        .await;
    (server, session, body["id"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn every_endpoint_needs_a_valid_key() {
    let (server, session, memory) = prepared().await;
    for (method, path, body, _) in endpoints(&session, &memory) {
        for key in [None, Some("falscher-schluessel-0123456789"), Some("")] {
            let status = call(&server, key, method.clone(), &path, body.clone()).await;
            assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "{method} {path} mit {key:?}"
            );
        }
    }
}

#[tokio::test]
async fn another_tenant_never_reaches_acme_data() {
    let (server, session, memory) = prepared().await;
    let scoped = |path: &str| path.contains(&session) || path.contains(&memory);
    for (method, path, body, _) in endpoints(&session, &memory) {
        if !scoped(&path) {
            continue;
        }
        let status = call(&server, Some("bob-key"), method.clone(), &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    // Die Sitzung und der Eintrag sind danach unverändert da.
    let (status, log) = server
        .get("ada-key", &format!("/v1/sessions/{session}/log"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !log.to_string().contains("\"input\":\"x\""),
        "keine fremde Nachricht im Log"
    );
    let (_, memories) = server.get("ada-key", "/v1/memories").await;
    assert_eq!(memories["memories"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn viewers_cannot_change_anything() {
    let (server, session, memory) = prepared().await;
    for (method, path, body, writes) in endpoints(&session, &memory) {
        let status = call(&server, Some("leser-key"), method.clone(), &path, body).await;
        if writes {
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
        } else {
            assert!(status.is_success(), "{method} {path}: {status}");
        }
    }
}
