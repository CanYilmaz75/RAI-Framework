# Erste Schritte

Can lässt sich auf drei Arten nutzen: als Programm im Terminal, als Bibliothek in eigenem
Rust-Code und als Dienst für viele Nutzer. Alle drei teilen dieselbe Laufzeit.

Voraussetzung ist Rust (stabile Version, mindestens 1.88). Für die Beispiele ohne Modell braucht
es nichts weiter.

## 1. Ohne Modell ausprobieren

```bash
cargo run -p can-runtime --example minimal
```

Das Beispiel nutzt den `FakeProvider`, der fest vorgegebene Antworten liefert. So sieht man
Events, Tool-Aufrufe und Freigaben, ohne Schlüssel und ohne Kosten.

## 2. Im Terminal

Mit einem lokalen Modell über Ollama:

```bash
cargo run -p can-cli -- chat --provider ollama --model llama3.2 "Was steht in README.md?"
```

Mit einem Anbieter in der Cloud steht der Schlüssel in einer Umgebungsvariablen, nie in einer
Datei:

```bash
export ANTHROPIC_API_KEY=...
cargo run -p can-cli -- chat --provider anthropic --model claude-haiku-5-5 "Fasse README.md zusammen"
```

- Ohne Frage beginnt ein Gespräch, das Zeile für Zeile liest.
- Lesen ist erlaubt; vor dem Schreiben, vor `shell` und vor HTTP fragt `can` nach.
- Sitzungen liegen in `can.db`. Ein abgebrochener Lauf geht mit `can resume <kennung>` weiter.
- Dauerhafte Einstellungen gehören in `can.toml`, Vorlage: [`can.example.toml`](../can.example.toml).
- Mit `memory = true` merkt sich der Agent Dinge über Sitzungen hinweg.

## 3. Als Bibliothek

```toml
[dependencies]
can = { git = "https://github.com/CanYilmaz75/RAI-Framework", features = ["providers", "sqlite"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust
use can::prelude::*;

/// Liefert die Temperatur in einer Stadt.
#[tool(effect = "read_only")]
async fn temperature(city: String) -> Result<String, ToolError> {
    Ok(format!("In {city} sind es 21 Grad."))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let provider = can::providers::ProviderSettings {
        kind: "anthropic".into(),
        ..Default::default()
    }
    .build(&|name| std::env::var(name).ok())?;
    let agent = Agent::builder()
        .provider_arc(provider)
        .model("claude-haiku-5-5")
        .tool(temperature)
        .build()?;
    let outcome = agent.complete(SessionId::new(), "Wie warm ist es in Köln?").await?;
    match outcome.reason {
        FinishReason::Completed => println!("{}", outcome.text),
        reason => eprintln!("Lauf ohne Ergebnis beendet: {reason:?}"),
    }
    Ok(())
}
```

- `complete` liefert nur das Ergebnis; scheitert das Modell, steht der Grund in `outcome.reason`. `run` liefert den Event-Strom, über den man Text
  mitliest und Freigaben erteilt (`run.resolve(call_id, Decision::Allow)`).
- Ohne Angabe gilt die sichere Policy: Lesen ja, alles andere nur nach Rückfrage. `complete`
  läuft ohne Mensch, dort wird jede Rückfrage zur Ablehnung.
- Mit `SqliteStore` oder `PostgresStore` überleben Sitzungen einen Neustart.

## 4. Als Dienst

```bash
cp can-server.example.toml can-server.toml   # anpassen
export CAN_MODEL_KEY=...                     # Schlüssel des Modellanbieters
export ACME_ADA_KEY=$(openssl rand -hex 24)  # API-Schlüssel eines Nutzers
cargo run -p can-server -- can-server.toml
```

```bash
curl -s -H "Authorization: Bearer $ACME_ADA_KEY" -H 'content-type: application/json' \
  -d '{"agent": "helfer", "input": "Hallo"}' http://127.0.0.1:8080/v1/sessions
```

Die Antwort nennt die `session_id`. Den Verlauf liefert `GET /v1/sessions/{id}/events` als
Server-Sent Events, die Web-Oberfläche liegt unter `/`, die API-Beschreibung unter
`/openapi.json`. Für mehrere Worker, Backups und Überwachung siehe [Betrieb](betrieb.md).
