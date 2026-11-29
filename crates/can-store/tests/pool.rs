//! Der Verbindungspool für PostgreSQL.
#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

/// Läuft nur mit `CAN_TEST_POSTGRES_URL`.
#[tokio::test]
async fn pool_hands_out_free_connections_first() {
    let Some(url) = std::env::var("CAN_TEST_POSTGRES_URL")
        .ok()
        .filter(|url| !url.is_empty())
    else {
        return;
    };
    let pool = can_store::pool::Pool::connect(&url, 3).await.unwrap();
    assert_eq!(pool.size(), 3);
    let (a, b, c) = (pool.get().await, pool.get().await, pool.get().await);
    let pids = futures_pids(&[&a, &b, &c]).await;
    assert_eq!(pids.len(), 3, "drei verschiedene Verbindungen");
    drop(b);
    let again = pool.get().await;
    let pid: i32 = again
        .query_one("SELECT pg_backend_pid()", &[])
        .await
        .unwrap()
        .get(0);
    assert!(pids.contains(&pid));
    assert_eq!(
        can_store::pool::Pool::connect(&url, 0)
            .await
            .unwrap()
            .size(),
        1
    );
    drop((a, c));
}

async fn futures_pids(clients: &[&tokio_postgres::Client]) -> std::collections::BTreeSet<i32> {
    let mut pids = std::collections::BTreeSet::new();
    for client in clients {
        pids.insert(
            client
                .query_one("SELECT pg_backend_pid()", &[])
                .await
                .unwrap()
                .get(0),
        );
    }
    pids
}
