# Changelog

## Unveröffentlicht

Wird Version 0.1.0. Das Release entsteht mit einem Tag `v0.1.0` (Workflow `release.yml`).

### Vorbereitung auf 1.0

- Öffentliche Schnittstelle vollständig dokumentiert; `missing_docs` ist in den Bibliotheken ein Fehler
- Gespeichertes Event-Format als Golden-Datei festgeschrieben, Migrationstest für alte SQLite-Datenbanken
- OpenAPI mit vollständigen Schemas, Kennungen und Fehlerantworten; Test prüft die Vollständigkeit
- Sicherheit: `cargo deny` in der CI; die Prüfung fand elf Meldungen, behoben durch rusqlite 0.43,
  wasmtime 51 und url 2.5.9; Zugriffsmatrix-Tests über alle Endpunkte; weitere Pfadangriffe; `SECURITY.md`
- Schlüsselwechsel für die Verschlüsselung im Ruhezustand: `encryption_previous_key_envs`
- Verbindungspool für PostgreSQL (`store.pool_size`); Durchsatz im Lasttest von 67 auf 251 Läufe/s
- Lasttest mit zwei Workern (`tests/load.rs`), Live-Tests gegen echte Anbieter mit Aufzeichnung und Replay
- Dienst: Protokoll auf stderr als Text oder JSON (`RUST_LOG`, `CAN_LOG_FORMAT`), sauberes Ende auf `SIGTERM`
- Dokumentation: Erste Schritte, Betrieb, Stabilität; Vorlage `deploy/` mit Docker Compose
- Release-Workflow: Binaries und Container-Image bei jedem Tag `v*`
- Neue Abhängigkeit: `tracing-subscriber` (Ausgabe der vorhandenen `tracing`-Meldungen)
- Geändert: rusqlite 0.43; wer im selben Programm selbst rusqlite nutzt, braucht dieselbe Version (nur eine libsqlite3 pro Programm)

### Hintergrund-Agenten, Nachrichten im Lauf, Zeitpläne, Gedächtnis

- Hintergrund-Sub-Agenten mit eigener Sitzung: `BackgroundAgents` mit Tools zum Starten, Abfragen,
  Nachschicken, Abbrechen und Auflisten; im Dienst `subagents` und `background_agents`
- Nachrichten während eines Laufs: `Run::inject`, Event `MessageInjected`; im Dienst `mode` mit
  `reject`, `queue`, `inject` und `interrupt`
- Geplante Läufe im Dienst: `[[schedules]]` mit Cron-Ausdrücken, Schutz vor Doppelstarts über
  mehrere Worker, `GET /v1/schedules`
- Durchsuchbares Gedächtnis über Sitzungen hinweg: `MemoryBank` in SQLite und PostgreSQL, Tools
  `remember`, `recall`, `forget`, Namensraum pro Mandant (`Agent::run_in`), `/v1/memories`
- Geändert: eine Nachricht an eine Sitzung mit laufendem Lauf ergibt ohne `mode` jetzt 409 statt 429

### Phase 6: WASM-Sandbox, alle Anbieter, Lizenz

- Tools als WebAssembly-Module (WASI Preview 1) mit Freigaben für Dateien, Netzwerk-Hosts und
  Secrets, Speichergrenze und Rechenbudget; Beispiel-Tool unter `wasm/demo-tool`
- Anbieter: Gemini (API und Vertex AI), Claude auf Vertex AI, Amazon Bedrock, Voreinstellungen für
  Ollama, OpenRouter, Groq, Mistral, DeepSeek, xAI, Together, Fireworks und Perplexity;
  `ProviderSettings` für CLI und Dienst
- MIT-Lizenz
- Neue Abhängigkeiten: `wasmtime`, `wasmtime-wasi`

### Arbeit an Code

- Tools `ls`, `glob`, `grep`, `edit_file`
- Planungs-Tool `write_todos`; der Plan steht als Event `PlanUpdated` im Log und im Zustand
- Gedächtnis (`AGENTS.md`) immer im System-Prompt, Skills (`SKILL.md`) bei Bedarf über `load_skill`
- Verzweigen: `Agent::fork`, `can fork`, `POST /v1/sessions/{id}/fork`
- Freigabe mit geänderten Argumenten: `Run::approve_with`, Event `ToolArgsEdited`, in CLI und API

### Weiterer Ausbau

- `Fallback`-Provider, Azure OpenAI, `Pricing`
- `Agent::complete_structured`: Endantwort als JSON nach Schema
- Sitzungen löschen: `Store::delete`, `DELETE /v1/sessions/{id}`
- Dienst: Kosten je Lauf, Kostenbudget, Webhook am Laufende, `/openapi.json`
- CLI: `can inspect`, `can eval` mit `--replay`
- Fassaden-Crate `can`

### Isolation und Sicherheit

- Sandbox für `shell` über Namespaces oder Container; Arbeitsverzeichnis pro Sitzung
- Schutz vor Datenabfluss nach vertraulichen Tool-Ausgaben; Inhaltsfilter für Ein- und Ausgaben
- Verschlüsselung im Ruhezustand und Hash-Kette in SQLite und PostgreSQL, Prüf-Endpunkt
- Secrets aus Umgebung, Dateien oder Vault; Bearer-Token für MCP über HTTP
- Server-Konfiguration: Sandbox, MCP-Server, vertrauliche Tools, gesperrte Begriffe
- Neue Abhängigkeit: `chacha20poly1305`

### Dienst

- `can-server`: HTTP-API für Sitzungen, Nachrichten, Event-Strom mit Wiederaufsetzen, Freigaben,
  Abbruch und Fortsetzen; API-Schlüssel, Rollen, Mandantentrennung, Kontingente,
  Idempotenz-Schlüssel, Prometheus-Kennzahlen, Web-Oberfläche
- Übernahme unterbrochener Läufe durch einen anderen Worker
- Sitzungsverzeichnis in PostgreSQL, `Dockerfile`, CI-Workflow mit PostgreSQL

### Fundament für den Betrieb

- `Digest` ist SHA-256 statt FNV
- Secrets werden aus Events, Log, Kanal und Modellanfragen geschwärzt
- Bricht eine Modellantwort mittendrin ab, wird der Schritt bis zu zweimal neu angefragt
- `shell` beendet beim Abbruch die ganze Prozessgruppe und behält höchstens 1 MiB je Ausgabestrom;
  der SSE-Parser verwirft überlange Zeilen
- Große Tool-Ausgaben liegen vollständig als Blob im Store
- Sitzungssperre mit Heartbeat wird erzwungen
- `PostgresStore` für viele gleichzeitige Schreiber
- Neue Abhängigkeiten: `sha2`, `tokio-postgres`, `axum`

### Umbenennung

- Das Projekt heißt jetzt Can: Crates `can-*`, Binary `can`, Umgebungsvariablen `CAN_*`,
  Datenbank `can.db`

### Phase 5: Kontext und Parallelität

- Kompaktierung ab 80 % des Kontextfensters und nach `ContextTooLong`, mit Vorstufe, die alte
  Tool-Ausgaben durch eine Vorschau ersetzt; Event `Compacted`, das Log bleibt vollständig
- Lesende Tools einer Antwort laufen parallel (höchstens vier), Ergebnisse in Aufrufreihenfolge
- `SubAgent`: ein Agent als Tool mit eigenem Budget und eigener Policy
- Abbruch gibt laufenden Tools fünf Sekunden zum Aufräumen
- `Retry`: Wiederholung bei Rate-Limit, Überlast und Netzwerkfehlern mit Backoff und Jitter

### Phase 4: MCP und zweiter Provider

- MCP-Client über stdio und HTTP; Tools heißen `<server>__<tool>`; Beispielserver `can-mcp-echo`
- Anthropic-Provider hinter dem Feature `anthropic`
- Gemeinsame Provider-Testsuite gegen einen lokalen Server
- Bilder in Nutzernachrichten für beide Provider, `can chat --image`
- Tool `http_fetch` mit Host-Freigabeliste und Sperre privater Adressen
- Konfigurationsdatei `can.toml`: Provider, Modell, Limits, Regeln, HTTP-Hosts, MCP-Server

### Phase 3: Speicher, Fortsetzen, Record/Replay

- `can-store`: `SqliteStore` mit Schema für Sitzungen, Events und Blobs, Migrationen beim
  Öffnen, WAL und `synchronous = FULL`; gemeinsame Testsuite mit `MemoryStore`
- `Agent::resume` und `can resume <id>` setzen einen unterbrochenen Lauf fort; ein nicht
  idempotentes Tool läuft dabei nie doppelt
- `Recording` schreibt Modellantworten in eine Datei, `FakeProvider::from_recording` spielt sie ab
- `can chat` speichert Sitzungen in SQLite (`--db`, `--session`, `--record`)
- Test, der den Lauf nach jedem einzelnen Event abbricht und fortsetzt

### Phase 2: Tool-Makro und Policy

- `can-macros`: `#[tool]` leitet Name, Beschreibung und JSON-Schema aus einer `async fn` ab
- Argumente werden vor der Policy gegen das Schema geprüft; ungültige gehen als Tool-Fehler
  mit Feldpfad ans Modell zurück
- `RuleSet`: Regeln pro Tool-Name, Wirkung und Argumentmuster, die strengste gewinnt
- `can-tools`: `write_file` und `shell` (direkter Programmstart, bereinigte Umgebung)
- `can-cli`: fragt bei `Ask` im Terminal nach

### Phase 1: Kern und erster Lauf

- Workspace mit sieben Crates, `rust-toolchain.toml` und `scripts/check.sh`
- `can-core`: Datenmodell, `RunState::apply`, Traits `Provider`, `Tool`, `Store`, `Policy`,
  `Clock`, dazu `MemoryStore`, `ManualClock` und der Chunk-Assembler
- `can-providers`: `FakeProvider` und OpenAI-kompatibler Provider mit eigenem SSE-Parser
- `can-runtime`: reine Schrittfunktion, Treiber, `Agent`-Builder, Limits für Schritte,
  Token, Zeit und Tool-Aufrufe, Abbruch, Freigaben über `Run::resolve`
- `can-tools`: `read_file`, begrenzt auf das Arbeitsverzeichnis
- `can-cli`: `can chat` streamt die Antwort ins Terminal
