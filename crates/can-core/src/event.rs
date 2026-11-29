//! Events: der gesamte Zustand eines Laufs ergibt sich aus ihrer geordneten Folge.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ids::{CallId, RunId};
use crate::message::{Message, StopReason, ToolOutput, Usage};

/// Aktuelle Version des Event-Formats.
pub const SCHEMA_VERSION: u16 = 1;

/// Zeitpunkt in Millisekunden seit der Unix-Epoche, immer aus dem `Clock`-Trait.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Timestamp(pub u64);

impl Timestamp {
    /// Zeitpunkt `millis` Millisekunden später, ohne Überlauf.
    pub fn plus_millis(self, millis: u64) -> Self {
        Self(self.0.saturating_add(millis))
    }

    /// Millisekunden von `earlier` bis `self`; null, falls `earlier` später liegt.
    pub fn millis_since(self, earlier: Timestamp) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

/// Inhaltsadresse: SHA-256 über die Bytes, als Hex.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Digest(pub String);

impl Digest {
    /// Berechnet die Prüfsumme über `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        use sha2::Digest as _;
        let hash = sha2::Sha256::digest(bytes);
        Self(hash.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Ein vom Modell angeforderter Tool-Aufruf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Kennung, unter der das Ergebnis zurückgeht.
    pub id: CallId,
    /// Name des Tools.
    pub name: String,
    /// Argumente als JSON.
    pub input: Value,
}

/// Entscheidung der Policy. Die Ordnung ist die Strenge: `Allow < Ask < Deny`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Ohne Rückfrage ausführen.
    Allow,
    /// Einen Menschen fragen.
    Ask,
    /// Nicht ausführen.
    Deny,
}

/// Wer über einen Tool-Aufruf entschieden hat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Approver {
    /// Eine Regel der Policy.
    Rule,
    /// Ein Mensch.
    Human,
}

/// Welches harte Limit einen Lauf beendet hat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    /// Zu viele Modellanfragen.
    Steps,
    /// Zu viele Token.
    Tokens,
    /// Zeitlimit überschritten.
    Time,
    /// Zu viele Tool-Aufrufe in einer Antwort.
    ToolCalls,
}

/// Grund für das Ende eines Laufs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum FinishReason {
    /// Das Modell hat ohne weitere Tool-Aufrufe geantwortet.
    Completed,
    /// Ein Limit wurde erreicht.
    LimitReached {
        /// Welches.
        limit: LimitKind,
    },
    /// Abgebrochen, von außen oder durch Verwerfen des Laufs.
    Cancelled,
    /// Fehler, der den Lauf beendet hat.
    Error {
        /// Beschreibung.
        message: String,
    },
}

/// Name des Planungs-Tools. Ruft das Modell es erfolgreich auf, wird sein Argument zum Plan
/// der Sitzung und als `PlanUpdated` festgehalten.
pub const PLAN_TOOL: &str = "write_todos";

/// Stand einer Aufgabe im Plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    /// Noch offen.
    Pending,
    /// In Arbeit.
    InProgress,
    /// Erledigt.
    Completed,
}

/// Eine Aufgabe im Plan des Agenten.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    /// Was zu tun ist.
    pub content: String,
    /// Stand.
    pub status: TodoStatus,
}

/// Ein Event samt Position, Lauf, Zeit und Formatversion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// Lückenlos pro Sitzung. Flüchtige Events tragen die Position des letzten dauerhaften.
    pub seq: u64,
    /// Lauf, zu dem das Event gehört.
    pub run_id: RunId,
    /// Zeitpunkt des Schreibens.
    pub ts: Timestamp,
    /// Schema-Version des Events; ältere werden beim Laden hochgehoben.
    pub schema: u16,
    /// Das Event selbst.
    pub event: Event,
}

/// Alles, was in einem Lauf passiert.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Event {
    /// Ein Lauf beginnt mit dieser Eingabe.
    RunStarted {
        /// Eingabe des Nutzers.
        input: Message,
        /// Prüfsumme der Konfiguration, mit der der Lauf startete.
        config_digest: Digest,
    },
    /// Eine Modellanfrage ging hinaus.
    ModelRequested {
        /// Zähler der Modellanfrage im Lauf.
        step: u32,
    },
    /// Flüchtig: wird nicht gespeichert, der volle Text steht in `ModelResponded`.
    TextDelta {
        /// Zähler der Modellanfrage im Lauf.
        step: u32,
        /// Neuer Text seit dem letzten Delta.
        text: String,
    },
    /// Die vollständige Antwort des Modells.
    ModelResponded {
        /// Zähler der Modellanfrage im Lauf.
        step: u32,
        /// Die Antwort.
        message: Message,
        /// Verbrauch dieser Anfrage.
        usage: Usage,
        /// Warum das Modell aufgehört hat.
        stop: StopReason,
    },
    /// Das Modell möchte ein Tool aufrufen.
    ToolRequested {
        /// Der Aufruf.
        call: ToolCall,
    },
    /// Der Aufruf wartet auf einen Menschen.
    ApprovalNeeded {
        /// Betroffener Aufruf.
        call_id: CallId,
    },
    /// Über den Aufruf wurde entschieden.
    ApprovalResolved {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Die Entscheidung.
        decision: Decision,
        /// Wer entschieden hat.
        by: Approver,
    },
    /// Das Tool läuft.
    ToolStarted {
        /// Betroffener Aufruf.
        call_id: CallId,
    },
    /// Das Tool ist fertig.
    ToolFinished {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Ergebnis, eventuell gekürzt.
        output: ToolOutput,
        /// Ob das Ergebnis ein Fehler ist.
        is_error: bool,
    },
    /// Der Verlauf bis zu einer Position wurde zusammengefasst.
    Compacted {
        /// Letzte Position, die die Zusammenfassung abdeckt.
        up_to_seq: u64,
        /// Die Zusammenfassung.
        summary: Message,
    },
    /// Eine Nachricht kam während des laufenden Laufs dazu. Sie geht vor der nächsten
    /// Modellanfrage in den Verlauf, ohne einen Tool-Aufruf von seinem Ergebnis zu trennen.
    MessageInjected {
        /// Die Nachricht.
        message: Message,
    },
    /// Der Plan der Sitzung wurde neu geschrieben.
    PlanUpdated {
        /// Der vollständige neue Plan.
        todos: Vec<Todo>,
    },
    /// Ein Mensch hat bei der Freigabe die Argumente des Aufrufs geändert.
    ToolArgsEdited {
        /// Betroffener Aufruf.
        call_id: CallId,
        /// Die geänderten Argumente.
        input: Value,
    },
    /// Der Lauf ist beendet.
    RunFinished {
        /// Warum.
        reason: FinishReason,
    },
}

impl Event {
    /// Dauerhafte Events werden gespeichert, flüchtige nur an den Event-Kanal gegeben.
    pub fn is_durable(&self) -> bool {
        !matches!(self, Event::TextDelta { .. })
    }

    /// Stabiler Name der Variante, etwa für die Spalte `kind` im Store.
    pub fn kind(&self) -> &'static str {
        match self {
            Event::RunStarted { .. } => "run_started",
            Event::ModelRequested { .. } => "model_requested",
            Event::TextDelta { .. } => "text_delta",
            Event::ModelResponded { .. } => "model_responded",
            Event::ToolRequested { .. } => "tool_requested",
            Event::ApprovalNeeded { .. } => "approval_needed",
            Event::ApprovalResolved { .. } => "approval_resolved",
            Event::ToolStarted { .. } => "tool_started",
            Event::ToolFinished { .. } => "tool_finished",
            Event::Compacted { .. } => "compacted",
            Event::MessageInjected { .. } => "message_injected",
            Event::PlanUpdated { .. } => "plan_updated",
            Event::ToolArgsEdited { .. } => "tool_args_edited",
            Event::RunFinished { .. } => "run_finished",
        }
    }
}

#[cfg(test)]
#[path = "event_tests.rs"]
mod tests;
