//! Store, Sitzungsverzeichnis und Gedächtnis aus der Konfiguration öffnen.

use std::sync::Arc;

use can_core::{InMemoryBank, MemoryBank, MemoryStore, Store};
use can_store::{Cipher, PostgresStore, Sealer, SqliteStore};

use crate::config::{ConfigError, ServerConfig, StoreConfig, invalid};
use crate::meta::{MemoryDirectory, SessionDirectory};
use crate::pgmeta::PostgresDirectory;

/// Was `open_store` öffnet.
pub struct Storage {
    pub store: Arc<dyn Store>,
    pub sessions: Arc<dyn SessionDirectory>,
    pub memory: Arc<dyn MemoryBank>,
}

impl ServerConfig {
    /// Die Versiegelung: aktueller Schlüssel samt früheren; `None` ohne Verschlüsselung.
    fn sealer(
        &self,
        lookup: &impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Sealer>, ConfigError> {
        let key = |variable: &String| -> Result<Cipher, ConfigError> {
            let value =
                lookup(variable).ok_or_else(|| invalid(format!("Variable {variable} fehlt")))?;
            Cipher::from_hex(&value).map_err(|error| invalid(format!("{variable}: {error}")))
        };
        let Some(current) = &self.encryption_key_env else {
            if !self.encryption_previous_key_envs.is_empty() {
                return Err(invalid(
                    "frühere Schlüssel ohne aktuellen `encryption_key_env`",
                ));
            }
            return Ok(None);
        };
        let mut sealer = Sealer::encrypted(key(current)?);
        for previous in &self.encryption_previous_key_envs {
            sealer = sealer.with_previous(key(previous)?);
        }
        Ok(Some(sealer))
    }

    /// Öffnet Event-Store, Sitzungsverzeichnis und Gedächtnis; das Gedächtnis liegt im selben
    /// Backend wie die Events und wird genauso verschlüsselt.
    pub async fn open_store(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Storage, ConfigError> {
        let sealer = self.sealer(&lookup)?;
        Ok(match &self.store {
            StoreConfig::Memory => Storage {
                store: Arc::new(MemoryStore::new()),
                sessions: Arc::new(MemoryDirectory::new()),
                memory: Arc::new(InMemoryBank::new()),
            },
            StoreConfig::Sqlite { path } => {
                let store = SqliteStore::open(path).map_err(invalid)?;
                let store = match sealer.clone() {
                    Some(sealer) => store.with_sealer(sealer),
                    None => store,
                };
                let store = Arc::new(store);
                Storage {
                    store: store.clone(),
                    sessions: Arc::new(MemoryDirectory::new()),
                    memory: store,
                }
            }
            StoreConfig::Postgres { url_env, pool_size } => {
                let size = pool_size.unwrap_or(can_store::pool::DEFAULT_POOL_SIZE);
                let url =
                    lookup(url_env).ok_or_else(|| invalid(format!("Variable {url_env} fehlt")))?;
                let store = PostgresStore::connect_with(&url, size)
                    .await
                    .map_err(invalid)?;
                let store = match sealer.clone() {
                    Some(sealer) => store.with_sealer(sealer),
                    None => store,
                };
                let sessions = PostgresDirectory::connect_with(&url, size)
                    .await
                    .map_err(invalid)?;
                let store = Arc::new(store);
                Storage {
                    store: store.clone(),
                    sessions: Arc::new(sessions),
                    memory: store,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use can_core::{Envelope, Event, Message, RunId, SCHEMA_VERSION, SessionId, Timestamp};

    fn config(path: &std::path::Path, previous: bool) -> ServerConfig {
        let mut text = format!(
            "encryption_key_env = \"NEU\"\n[store]\nkind = \"sqlite\"\npath = {:?}\n",
            path.to_string_lossy()
        );
        if previous {
            text = format!("encryption_previous_key_envs = [\"ALT\"]\n{text}");
        }
        ServerConfig::parse(&text).unwrap()
    }

    #[tokio::test]
    async fn a_key_change_keeps_old_data_readable() {
        let path = std::env::temp_dir().join(format!("can-rotation-{}.db", SessionId::new()));
        let old = |name: &str| match name {
            "NEU" => Some("11".repeat(32)),
            _ => None,
        };
        let session = SessionId::new();
        let envelope = Envelope {
            seq: 0,
            run_id: RunId::new(),
            ts: Timestamp(1),
            schema: SCHEMA_VERSION,
            event: Event::RunStarted {
                input: Message::user("geheim"),
                config_digest: can_core::Digest::of(b"c"),
            },
        };
        let first = config(&path, false).open_store(old).await.unwrap();
        first.store.append(session, &[envelope]).await.unwrap();
        drop(first);

        // Neuer Schlüssel, alter als früherer: das alte Log bleibt lesbar.
        let rotated = |name: &str| match name {
            "NEU" => Some("22".repeat(32)),
            "ALT" => Some("11".repeat(32)),
            _ => None,
        };
        let without_old = config(&path, false).open_store(rotated).await.unwrap();
        assert!(without_old.store.load(session).await.is_err());
        let with_old = config(&path, true).open_store(rotated).await.unwrap();
        assert_eq!(with_old.store.load(session).await.unwrap().len(), 1);

        let missing = config(&path, true).open_store(old).await.err().unwrap();
        assert!(missing.to_string().contains("ALT"), "{missing}");
        let orphan = ServerConfig::parse("encryption_previous_key_envs = [\"ALT\"]").unwrap();
        assert!(orphan.open_store(rotated).await.is_err());
        let _ = std::fs::remove_file(&path);
    }
}
