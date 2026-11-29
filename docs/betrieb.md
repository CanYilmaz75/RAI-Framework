# Betrieb

Diese Anleitung beschreibt `can-server` im Dauerbetrieb: Aufbau, Konfiguration, mehrere Worker,
Sicherung, Überwachung, Schlüsselwechsel und Updates.

## Aufbau

```
Clients ──HTTPS──> Proxy mit TLS ──HTTP──> can-server (1..n Worker) ──> PostgreSQL
                                               │
                                               └──> Modellanbieter, MCP-Server, erlaubte Hosts
```

- `can-server` spricht nur HTTP. TLS, Rate-Limits pro IP und Zugangsbeschränkungen nach außen
  gehören in den Proxy davor (nginx, Caddy, Traefik, ein Load Balancer).
- Für mehr als einen Worker ist PostgreSQL Pflicht. SQLite eignet sich für einen einzelnen
  Prozess, `memory` nur zum Ausprobieren.
- Eine lauffähige Vorlage mit PostgreSQL steht in [`deploy/`](../deploy/).

## Konfiguration

Die Datei ([Vorlage](../can-server.example.toml)) nennt nur die **Namen** von Variablen, nie
Schlüssel. Die Werte kommen aus `[secrets]`: aus der Umgebung (`env`, Vorgabe), aus Dateien
(`files`, etwa Docker- oder Kubernetes-Secrets unter `/run/secrets`) oder aus Vault (`vault`).

| Variable | Wirkung |
| --- | --- |
| `RUST_LOG` | Was protokolliert wird, Vorgabe `info`; etwa `can_server=debug,info` |
| `CAN_LOG_FORMAT` | `json` für eine JSON-Zeile je Meldung, sonst Text; Ausgabe auf stderr |

Beim Start prüft der Dienst die ganze Datei und bricht mit einer klaren Meldung ab, wenn etwas
fehlt: unbekannte Felder, Tools, Agenten oder Mandanten in Zeitplänen, fehlende Variablen,
ungültige Schlüssel.

## Mehrere Worker

- Jeder Worker braucht eine eindeutige Kennung (`worker`, Vorgabe ist der Rechnername).
- Alle Worker nutzen dieselbe Datenbank und dieselbe Konfiguration.
- Ein Lauf gehört immer genau einem Worker; das sichert eine Sperre pro Sitzung, die alle zehn
  Sekunden verlängert wird. Fällt ein Worker aus, übernimmt ein anderer dessen Läufe, sobald
  die Sperre abgelaufen ist (30 Sekunden). Jeder Worker sucht alle 15 Sekunden danach.
- Zeitpläne starten pro Zeitpunkt nur einmal, egal wie viele Worker laufen.
- `store.pool_size` (Vorgabe 8) legt die Datenbankverbindungen je Worker fest, jeweils für Store
  und Sitzungsverzeichnis. Bei n Workern braucht PostgreSQL also mindestens 2 · n · pool_size
  freie Verbindungen.
- Hintergrund-Aufgaben von Sub-Agenten und eingereihte Nachrichten leben im Speicher ihres
  Workers. Fällt er aus, sind sie weg; ihre Sitzungen bleiben in der Datenbank.

Richtwert aus dem Lasttest (`crates/can-server/tests/load.rs`, ein Rechner, zwei Worker,
Fake-Modell): rund 250 Läufe pro Sekunde mit PostgreSQL. Im Betrieb begrenzt fast immer das
Modell, nicht der Dienst.

## Sicherung und Wiederherstellung

**PostgreSQL:** Alle Daten liegen in den Tabellen `can_*` (Events, Blobs, Sitzungen, Gedächtnis).

```bash
pg_dump --format=custom --table='can_*' "$CAN_DATABASE_URL" > can-$(date +%F).dump
```

```bash
pg_restore --clean --if-exists --dbname="$CAN_DATABASE_URL" can-2026-11-29.dump
```

**SQLite:** Die Datei läuft im WAL-Modus. Eine konsistente Kopie im laufenden Betrieb:

```bash
sqlite3 can.db ".backup can-$(date +%F).db"
```

Nach einer Wiederherstellung zeigt `GET /v1/sessions/{id}/verify` (Rolle `admin`) oder
`can inspect <kennung>`, ob die Hash-Kette eines Logs unverändert ist. Ohne den passenden
Schlüssel sind verschlüsselte Sicherungen nicht lesbar: Schlüssel getrennt von den Daten sichern.

## Überwachung

`GET /metrics` liefert Kennzahlen im Prometheus-Format, `GET /healthz` antwortet mit `ok`.

| Kennzahl | Bedeutung |
| --- | --- |
| `can_runs_started_total` | gestartete Läufe |
| `can_runs_finished_total{reason}` | beendete Läufe nach Grund (`completed`, `limit_reached`, `cancelled`, `error`) |
| `can_runs_running` | Läufe, die gerade auf diesem Worker laufen |
| `can_approvals_pending` | offene Rückfragen |
| `can_approvals_resolved_total` | beantwortete Rückfragen |
| `can_tokens_total{tenant}` | verbrauchte Token je Mandant |
| `can_cost_total{tenant}` | Kosten je Mandant (mit `pricing`) |

Vorschläge für Alarme:

```yaml
groups:
  - name: can
    rules:
      - alert: CanFehlerquote
        expr: sum(rate(can_runs_finished_total{reason="error"}[10m]))
              / sum(rate(can_runs_finished_total[10m])) > 0.1
        for: 10m
      - alert: CanRueckfragenStauen
        expr: sum(can_approvals_pending) > 20
        for: 30m
      - alert: CanWorkerAus
        expr: up{job="can-server"} == 0
        for: 2m
```

Der Webhook je Mandant (`webhook_url`) meldet jedes Laufende mit Grund, Token und Kosten; er
eignet sich für Abrechnung und Benachrichtigungen.

## Schlüssel wechseln

**API-Schlüssel der Nutzer:** neuen Schlüssel als weiteren Eintrag unter `[[tenants.keys]]`
eintragen, Worker neu starten, Clients umstellen, alten Eintrag entfernen, wieder neu starten.

**Schlüssel des Modellanbieters:** Wert der Variablen (oder des Secrets) ändern und die Worker
nacheinander neu starten. Laufende Sitzungen gehen danach weiter.

**Schlüssel für die Verschlüsselung im Ruhezustand:**

1. Neuen Schlüssel erzeugen: `openssl rand -hex 32`.
2. Bisherige Variable unter `encryption_previous_key_envs` eintragen, die neue unter
   `encryption_key_env`:

   ```toml
   encryption_key_env = "CAN_STORE_KEY_2026_11"
   encryption_previous_key_envs = ["CAN_STORE_KEY_2026_05"]
   ```

3. Worker neu starten. Neue Daten bekommen den neuen Schlüssel, alte bleiben mit dem früheren
   lesbar. Events werden nie umgeschrieben; den früheren Schlüssel daher so lange behalten, wie
   es mit ihm versiegelte Sitzungen gibt.

## Updates

- Vor jedem Update eine Sicherung ziehen.
- Migrationen laufen beim Start automatisch. Mehrere Worker dürfen gleichzeitig starten; eine
  Sperre in der Datenbank sorgt dafür, dass nur einer migriert.
- Worker nacheinander austauschen. Was ein beendeter Worker hielt, übernimmt ein anderer.
- Gespeicherte Events bleiben über Versionen hinweg lesbar; siehe [Stabilität](stabilitaet.md).
- Rückwärts geht es nicht automatisch: Nach einer Migration braucht eine ältere Version die
  Sicherung von vorher.

## Abschalten

Auf `SIGTERM` oder `SIGINT` nimmt der Dienst keine neuen Verbindungen mehr an und beendet sich, sobald die
offenen Anfragen fertig sind. Läufe, die dabei unterbrochen werden, setzt ein anderer Worker oder
der nächste Start fort.
