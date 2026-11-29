# Stabilität

Can folgt [Semantic Versioning](https://semver.org/lang/de/). Vor 1.0 darf sich in jeder
Minor-Version (0.x) noch etwas ändern; jede Änderung steht im [CHANGELOG](../CHANGELOG.md). Ab
1.0 gilt für die unten genannten Schnittstellen: Innerhalb einer Major-Version kommen nur
Ergänzungen hinzu, nichts Bestehendes bricht.

## Was stabil ist

| Schnittstelle | Zusage | Abgesichert durch |
| --- | --- | --- |
| **Gespeicherte Events** | Logs einer älteren Version bleiben lesbar. Ändert sich das Format, steigt `SCHEMA_VERSION` und alte Events werden beim Laden hochgehoben. | Golden-Datei `crates/can-core/tests/fixtures/events-v1.jsonl` |
| **Datenbankschema** | Migrationen laufen beim Start automatisch und nur vorwärts; alte Datenbanken werden angehoben. | Migrationstests in `can-store` |
| **HTTP-API `/v1`** | Endpunkte, Felder und Statuscodes bleiben. Neue Felder in Antworten und neue Endpunkte können hinzukommen; Clients ignorieren Unbekanntes. | `crates/can-server/src/openapi.json` und Test dagegen |
| **Konfiguration** | `can.toml` und die Dienst-Konfiguration behalten ihre Felder. Neue sind optional. Unbekannte Felder bleiben ein Fehler. | Konfigurationstests |
| **Rust-API `can::prelude`** | Die Typen, Traits und Makros im Prelude. | `missing_docs` ist ein Fehler; Doku-Tests |

Enums wie `Event`, `FinishReason`, `ProviderError` und `ContentBlock` sind `#[non_exhaustive]`:
Neue Varianten sind keine brechende Änderung, ein `match` braucht deshalb einen Rest-Zweig.

## Was nicht stabil ist

- **Die Module `can::core`, `can::runtime`, `can::providers`, `can::tools`, `can::store`**
  und die internen Crates dahinter: Sie zeigen heute alles. Vor 1.0 wird festgelegt, welche
  Teile davon zusätzlich zum Prelude stabil werden; der Rest bleibt austauschbar. Wer bis dahin
  sicher gehen will, nutzt nur das Prelude.
- **`can_runtime::step`** und die Typen `Input`, `Effect`, `Step`: Sie sind öffentlich, damit man
  die Zustandsmaschine testen kann, gehören aber zur inneren Mechanik.
- **Rust-Typen von `can-cli` und `can-server`**: Diese Crates sind Programme; stabil sind ihre
  Befehle, ihre Konfiguration und die HTTP-API, nicht ihre Rust-Schnittstelle.
- **Web-Oberfläche** unter `/` und die Textform von Fehlermeldungen.
- **Kennzahlen unter `/metrics`**: Namen bleiben, neue Labels können hinzukommen.

## Wie geändert wird

1. Etwas Stabiles soll weg: Es wird in einer Minor-Version als veraltet markiert
   (`#[deprecated]`, Hinweis im CHANGELOG und in der OpenAPI) und frühestens mit der nächsten
   Major-Version entfernt.
2. Das gespeicherte Format ändert sich: `SCHEMA_VERSION` erhöhen, Upcasting für die alte Form
   schreiben, eine neue Golden-Datei `events-v<N>.jsonl` dazulegen. Die alte bleibt und muss
   weiter gelesen werden.
3. Die HTTP-API braucht eine brechende Änderung: Sie kommt unter `/v2`; `/v1` bleibt eine
   angekündigte Zeit parallel bestehen.
