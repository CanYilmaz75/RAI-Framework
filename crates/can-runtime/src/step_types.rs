//! Ein- und Ausgaben der Schrittfunktion.

use can_core::{
    Approver, CallId, Decision, Event, Message, ProviderError, Request, StopReason, Timestamp,
    ToolCall, ToolOutput, Usage,
};

/// Ergebnis eines Schritts: Events zum Speichern und Anwenden, Effekte zum Ausführen.
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    /// Events, die zu speichern sind.
    pub events: Vec<Event>,
    /// Effekte, die der Treiber ausführen soll.
    pub effects: Vec<Effect>,
}

/// Was von außen in die Zustandsmaschine kommt. Jedes Effekt-Ergebnis ist ein `Input`.
#[derive(Debug)]
pub enum Input {
    /// Ein neuer Lauf mit dieser Eingabe.
    Start(Message),
    /// Nach dem Falten eines gespeicherten Logs: der Zustand entscheidet, was fehlt.
    Resume,
    /// Das Modell hat geantwortet.
    ModelDone {
        /// Die Antwort.
        message: Message,
        /// Verbrauch.
        usage: Usage,
        /// Warum das Modell aufgehört hat.
        stop: StopReason,
    },
    /// Die Modellanfrage ist gescheitert.
    ModelFailed(ProviderError),
    /// Über einen Aufruf wurde entschieden.
    PolicyDecided {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Die Entscheidung.
        decision: Decision,
        /// Wer entschieden hat.
        by: Approver,
    },
    /// Der Aufruf ist schon vor der Policy gescheitert: unbekanntes Tool oder ungültige Argumente.
    ToolRejected {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Grund für das Modell.
        message: String,
    },
    /// Ein Tool ist fertig.
    ToolDone {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Ergebnis.
        output: ToolOutput,
        /// Ob das Ergebnis ein Fehler ist.
        is_error: bool,
    },
    /// Ein fataler Tool-Fehler beendet den Lauf.
    ToolFatal {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Beschreibung des Fehlers.
        message: String,
    },
    /// Ein Mensch gibt den Aufruf frei, aber mit geänderten Argumenten.
    ApprovedWithEdit {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Die geänderten Argumente.
        input: serde_json::Value,
    },
    /// Eine Nachricht, die während des Laufs dazukommt.
    Inject(Message),
    /// Die Zusammenfassung des Verlaufs bis `up_to_seq` liegt vor.
    Compacted {
        /// Letzte zusammengefasste Position.
        up_to_seq: u64,
        /// Die Zusammenfassung.
        summary: Message,
    },
    /// Die Zusammenfassung ist gescheitert.
    CompactFailed(String),
    /// Der Lauf soll abbrechen.
    Cancel,
    /// Die Uhr ist vorgerückt; prüft das Zeitlimit.
    Tick(Timestamp),
}

/// Was der Treiber ausführen soll.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Das Modell mit dieser Anfrage aufrufen.
    CallModel(Request),
    /// Die Policy zu diesem Aufruf fragen.
    CheckPolicy(ToolCall),
    /// Das Tool ausführen.
    RunTool(ToolCall),
    /// Den Verlauf bis `up_to_seq` mit dieser Anfrage zusammenfassen lassen.
    Compact {
        /// Letzte zusammenzufassende Position.
        up_to_seq: u64,
        /// Die Anfrage an das Modell.
        request: Request,
    },
}
