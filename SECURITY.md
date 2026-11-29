# Sicherheit

## Lücken melden

Bitte melde Sicherheitslücken **nicht** in einem öffentlichen Issue, sondern über
[GitHub Security Advisories](https://github.com/CanYilmaz75/RAI-Framework/security/advisories/new)
(„Report a vulnerability“). Wir bestätigen den Eingang innerhalb von 3 Werktagen und melden uns
spätestens nach 14 Tagen mit einer Einschätzung und einem Zeitplan für die Behebung.

Hilfreich sind: betroffene Version oder Commit, Konfiguration, Schritte zum Nachstellen und die
erwartete Wirkung. Nach der Veröffentlichung einer Korrektur nennen wir dich gern im
CHANGELOG, wenn du das möchtest.

## Unterstützte Versionen

Bis zur Version 1.0 bekommt nur die jeweils neueste veröffentlichte Version Korrekturen. Ab 1.0
die neueste Minor-Version jeder unterstützten Major-Version.

## Was Can schützt, und was nicht

Can geht davon aus, dass **das Modell nicht vertrauenswürdig ist**: Was es vorschlägt, kann aus
eingeschleusten Inhalten stammen (Prompt Injection). Deshalb gilt:

| Schutz | Wie |
| --- | --- |
| Freigaben | Schreibende und externe Tools fragen nach, solange keine Regel etwas anderes sagt; ohne Mensch wird aus „fragen“ „ablehnen“ |
| Dateien | Datei-Tools bleiben im Arbeitsverzeichnis; Symlinks werden vor der Prüfung aufgelöst |
| HTTP | Nur erlaubte Hosts; private und lokale Adressen sind gesperrt, auch nach Weiterleitungen |
| Programme | `shell` in einer Sandbox (Namespaces oder Docker) mit Grenzen für Speicher und Prozesse |
| WASM-Tools | Kein Zugriff außer dem freigegebenen: Dateien, Hosts, Secrets; Speicher- und Rechenbudget |
| Datenabfluss | Nach vertraulichen Daten werden externe Tools strenger behandelt |
| Secrets | Nie in Konfigurationsdateien; im Log werden bekannte Werte geschwärzt |
| Dienst | Schlüssel pro Nutzer, Rollen, Mandantentrennung, Kontingente |
| Speicher | Verschlüsselung im Ruhezustand (ChaCha20-Poly1305), Hash-Kette gegen Manipulation |

Nicht abgedeckt sind:

- `shell` ohne Sandbox: Das Programm läuft mit den Rechten des Prozesses.
- Wettläufe im Dateisystem: Wer neben dem Agenten im Arbeitsverzeichnis Symlinks anlegen kann,
  kann zwischen Prüfung und Zugriff umlenken. Das Arbeitsverzeichnis gehört dem Agenten allein.
- MCP-Server: Sie laufen mit eigenen Rechten; Can prüft nur, welche ihrer Tools wie freigegeben
  werden.
- Inhalte der Modellantworten: Can filtert Eingaben (`blocked_terms`), bewertet aber nicht,
  ob eine Antwort stimmt.
- TLS zum Dienst: `can-server` spricht HTTP; davor gehört ein Proxy mit TLS.

## Prüfungen im Projekt

- `cargo deny check` im CI: bekannte Lücken (RustSec), Lizenzen, Herkunft der Abhängigkeiten
- Tests für Pfadausbruch, Symlinks, gesperrte Adressen, WASM-Grenzen, Mandantentrennung und Rollen
- `unsafe` ist im ganzen Workspace verboten, `unwrap`/`expect` außerhalb von Tests ebenso
