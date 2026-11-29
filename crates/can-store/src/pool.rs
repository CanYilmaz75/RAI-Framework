//! Ein kleiner Pool von PostgreSQL-Verbindungen. Jede Anfrage nimmt die erste freie
//! Verbindung; sind alle belegt, wartet sie reihum auf eine.

use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::{Mutex, MutexGuard};
use tokio_postgres::{Client, NoTls};

/// Verbindungen je Pool, wenn nichts anderes gesetzt ist.
pub const DEFAULT_POOL_SIZE: usize = 8;

/// Feste Zahl von Verbindungen zu einer Datenbank.
pub struct Pool {
    clients: Vec<Mutex<Client>>,
    next: AtomicUsize,
}

impl Pool {
    /// Öffnet `size` Verbindungen (mindestens eine, ohne TLS).
    pub async fn connect(url: &str, size: usize) -> Result<Self, tokio_postgres::Error> {
        let mut clients = Vec::new();
        for _ in 0..size.max(1) {
            let (client, connection) = tokio_postgres::connect(url, NoTls).await?;
            tokio::spawn(async move {
                if let Err(error) = connection.await {
                    eprintln!("Verbindung zu PostgreSQL beendet: {error}");
                }
            });
            clients.push(Mutex::new(client));
        }
        Ok(Self {
            clients,
            next: AtomicUsize::new(0),
        })
    }

    /// Zahl der Verbindungen.
    pub fn size(&self) -> usize {
        self.clients.len()
    }

    /// Eine Verbindung für die Dauer des Guards.
    pub async fn get(&self) -> MutexGuard<'_, Client> {
        let count = self.clients.len();
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        for offset in 0..count {
            if let Ok(guard) = self.clients[(start + offset) % count].try_lock() {
                return guard;
            }
        }
        self.clients[start % count].lock().await
    }
}
