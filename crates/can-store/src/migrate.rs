//! Schema und Migrationen. Die Version steht in `PRAGMA user_version`.

use rusqlite::Connection;

/// Jede Migration hebt die Version um eins; neue kommen ans Ende.
const MIGRATIONS: &[&str] = &[
    "
CREATE TABLE sessions (
  id          TEXT PRIMARY KEY,
  created_at  INTEGER NOT NULL,
  config_json TEXT NOT NULL,
  status      TEXT NOT NULL,      -- running, finished, failed
  owner       TEXT,               -- Schreiber, der die Sitzung gerade führt
  heartbeat   INTEGER             -- Ablauf seiner Sperre in Millisekunden
);
CREATE TABLE events (
  session_id  TEXT NOT NULL REFERENCES sessions(id),
  seq         INTEGER NOT NULL,
  ts          INTEGER NOT NULL,
  schema      INTEGER NOT NULL,
  kind        TEXT NOT NULL,
  payload     TEXT NOT NULL,      -- JSON
  PRIMARY KEY (session_id, seq)
);
CREATE TABLE blobs (
  digest TEXT PRIMARY KEY,        -- Inhaltsadresse
  bytes  BLOB NOT NULL
);
",
    "ALTER TABLE events ADD COLUMN chain TEXT;",
    "
CREATE TABLE memories (
  id         TEXT PRIMARY KEY,
  namespace  TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  text       TEXT NOT NULL        -- bei Verschlüsselung versiegelt
);
CREATE INDEX memories_namespace ON memories (namespace, created_at);
",
];

/// Stellt WAL-Modus und volle Synchronisierung ein und bringt das Schema auf den neuesten Stand.
pub(crate) fn prepare(connection: &mut Connection) -> rusqlite::Result<()> {
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let version = usize::try_from(version).unwrap_or(0);
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(version) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(migration)?;
        transaction.pragma_update(
            None,
            "user_version",
            i64::try_from(index + 1).unwrap_or(i64::MAX),
        )?;
        transaction.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_creates_tables_and_is_repeatable() {
        let mut connection = Connection::open_in_memory().unwrap();
        prepare(&mut connection).unwrap();
        prepare(&mut connection).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        let tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('sessions', 'events', 'blobs')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 3);
    }

    #[test]
    fn a_database_from_the_first_version_is_upgraded_without_losing_data() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(MIGRATIONS[0]).unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        connection
            .execute_batch(
                "INSERT INTO sessions VALUES ('s1', 1, '{}', 'finished', NULL, NULL);
                 INSERT INTO events VALUES ('s1', 0, 1, 1, 'run_started', '{}');",
            )
            .unwrap();
        prepare(&mut connection).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        let kept: (String, Option<String>) = connection
            .query_row(
                "SELECT payload, chain FROM events WHERE session_id = 's1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(kept, ("{}".to_owned(), None));
        let memories: i64 = connection
            .query_row("SELECT count(*) FROM memories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(memories, 0);
    }
}
