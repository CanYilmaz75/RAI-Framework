# Aufzeichnungen

Antworten echter Anbieter, aufgenommen mit

```bash
CAN_LIVE="openai:gpt-5-mini" CAN_LIVE_RECORD=1 cargo test -p can --all-features --test live live_providers
```

Jede Datei `<anbieter>-<szenario>.jsonl` läuft danach bei jedem `cargo test` ohne Netz mit.
Die Dateien enthalten nur Modellantworten, keine Schlüssel. Vor dem Einchecken trotzdem lesen.
