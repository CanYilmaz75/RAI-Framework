//! Zustand eines Laufs. Er entsteht ausschließlich durch Falten der Event-Folge.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::event::{Digest, Envelope, Event, FinishReason, Timestamp, ToolCall};
use crate::ids::{CallId, RunId};
use crate::message::{Message, Role, ToolOutput, Usage};
use crate::tool::ToolSpec;

/// Harte Limits eines Laufs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    /// Höchstzahl der Modellanfragen.
    pub max_steps: u32,
    /// Höchstzahl der Token über alle Anfragen.
    pub max_tokens: u64,
    /// Zeitlimit des Laufs.
    pub timeout: Duration,
    /// Höchstzahl der Tool-Aufrufe in einer Antwort.
    pub max_tool_calls_per_step: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_steps: 50,
            max_tokens: 200_000,
            timeout: Duration::from_secs(600),
            max_tool_calls_per_step: 16,
        }
    }
}

/// Unveränderliche Konfiguration, mit der ein Zustand gefaltet wird.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunConfig {
    /// Name des Modells.
    pub model: String,
    /// System-Prompt.
    pub system: Option<String>,
    /// Verfügbare Tools.
    pub tools: Vec<ToolSpec>,
    /// Limits.
    pub limits: Limits,
    /// Höchstzahl der Token pro Antwort.
    pub max_output: Option<u32>,
    /// Zusätzliche Parameter für den Anbieter.
    pub extra: Map<String, Value>,
    /// Kontextfenster des Modells in Token; null heißt unbekannt, dann wird nie kompaktiert.
    #[serde(default)]
    pub context_window: u32,
    /// Token, die für die Antwort des Modells frei bleiben müssen.
    #[serde(default)]
    pub reserve_output: u32,
    /// Schutz vor Datenabfluss: Hat die Sitzung vertrauliche Daten gesehen, gilt für jedes
    /// externe Tool mindestens diese Entscheidung.
    #[serde(default)]
    pub exfiltration_guard: Option<crate::event::Decision>,
}

impl RunConfig {
    /// Prüfsumme der Konfiguration; steht in `RunStarted`.
    pub fn digest(&self) -> Digest {
        Digest::of(serde_json::to_string(self).unwrap_or_default().as_bytes())
    }

    /// Spec eines Tools nach Name.
    pub fn tool(&self, name: &str) -> Option<&ToolSpec> {
        self.tools.iter().find(|spec| spec.name == name)
    }
}

/// Zustände der Zustandsmaschine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Kein Lauf aktiv.
    Idle,
    /// Wartet auf das Modell.
    AwaitModel,
    /// Wartet auf Entscheidungen über Tool-Aufrufe.
    AwaitPolicy,
    /// Tools laufen.
    RunTools,
    /// Der Lauf ist beendet.
    Done,
}

/// Stand eines einzelnen Tool-Aufrufs der aktuellen Modellantwort.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CallStatus {
    /// Vom Modell angefordert.
    Requested,
    /// Wartet auf einen Menschen.
    AwaitingApproval,
    /// Freigegeben.
    Allowed,
    /// Abgelehnt.
    Denied,
    /// Läuft.
    Started,
    /// Fertig.
    Finished {
        /// Ergebnis.
        output: ToolOutput,
        /// Ob das Ergebnis ein Fehler ist.
        is_error: bool,
    },
}

/// Ein Tool-Aufruf und sein Stand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingCall {
    /// Der Aufruf.
    pub call: ToolCall,
    /// Sein Stand.
    pub status: CallStatus,
    /// Hat ein Mensch die Argumente bei der Freigabe geändert?
    #[serde(default)]
    pub edited: bool,
}

impl PendingCall {
    /// Wartet der Aufruf noch auf eine Policy-Entscheidung?
    pub fn is_unresolved(&self) -> bool {
        matches!(
            self.status,
            CallStatus::Requested | CallStatus::AwaitingApproval
        )
    }
}

/// Stand der Kontextverdichtung: alles bis `up_to_seq` ist durch `summary` ersetzt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Compaction {
    /// Letzte zusammengefasste Position.
    pub up_to_seq: u64,
    /// Die Zusammenfassung.
    pub summary: Message,
}

/// Der gesamte Zustand einer Sitzung samt laufendem Lauf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunState {
    /// Konfiguration, mit der gefaltet wird.
    pub config: RunConfig,
    /// Phase des Laufs.
    pub phase: Phase,
    /// Der aktuelle oder letzte Lauf.
    pub run_id: Option<RunId>,
    /// Gesprächsverlauf der Sitzung über alle Läufe.
    pub messages: Vec<Message>,
    /// Position des Events, das die jeweilige Nachricht erzeugt hat; parallel zu `messages`.
    pub message_seqs: Vec<u64>,
    /// Position der Eingabe des aktuellen Laufs, der ursprünglichen Aufgabe.
    pub task_seq: Option<u64>,
    /// Letzte Kontextverdichtung; die Originale bleiben in `messages` und im Store.
    pub compaction: Option<Compaction>,
    /// Zahl der Modellanfragen im aktuellen Lauf.
    pub step: u32,
    /// Tool-Aufrufe der letzten Modellantwort, in der Reihenfolge des Modells.
    pub pending: Vec<PendingCall>,
    /// Token-Verbrauch des aktuellen Laufs.
    pub usage: Usage,
    /// Beginn des aktuellen Laufs.
    pub started_at: Option<Timestamp>,
    /// Position, die das nächste dauerhafte Event bekommt.
    pub next_seq: u64,
    /// Ende des letzten Laufs.
    pub finish: Option<FinishReason>,
    /// Hat ein als vertraulich markiertes Tool in dieser Sitzung Daten geliefert?
    #[serde(default)]
    pub confidential_seen: bool,
    /// Aktueller Plan des Agenten, zuletzt geschrieben über das Planungs-Tool.
    #[serde(default)]
    pub plan: Vec<crate::event::Todo>,
    /// Während des Laufs eingeschobene Nachrichten, die auf eine sichere Stelle im Verlauf
    /// warten: hinter die laufende Modellantwort oder hinter die Tool-Ergebnisse.
    #[serde(default)]
    pub injected: Vec<(u64, Message)>,
}

impl RunState {
    /// Leerer Zustand vor dem ersten Event.
    pub fn new(config: RunConfig) -> Self {
        Self {
            config,
            phase: Phase::Idle,
            run_id: None,
            messages: Vec::new(),
            message_seqs: Vec::new(),
            task_seq: None,
            compaction: None,
            step: 0,
            pending: Vec::new(),
            usage: Usage::default(),
            started_at: None,
            next_seq: 0,
            finish: None,
            confidential_seen: false,
            plan: Vec::new(),
            injected: Vec::new(),
        }
    }

    /// Faltet eine gespeicherte Event-Folge zu einem Zustand.
    pub fn fold(config: RunConfig, log: &[Envelope]) -> Self {
        let mut state = Self::new(config);
        for envelope in log {
            state.apply_envelope(envelope);
        }
        state
    }

    /// Wendet ein dauerhaftes Event samt Position, Lauf und Zeit an.
    pub fn apply_envelope(&mut self, envelope: &Envelope) {
        self.next_seq = envelope.seq;
        self.apply(&envelope.event);
        if matches!(envelope.event, Event::RunStarted { .. }) {
            self.run_id = Some(envelope.run_id);
            self.started_at = Some(envelope.ts);
        }
    }

    /// Die einzige Stelle, die Zustand verändert.
    pub fn apply(&mut self, event: &Event) {
        // Ein dauerhaftes Event belegt die Position `next_seq` und rückt sie um eins weiter.
        let seq = self.next_seq;
        if event.is_durable() {
            self.next_seq = seq.saturating_add(1);
        }
        match event {
            Event::RunStarted { input, .. } => {
                self.push_message(input.clone(), seq);
                self.task_seq = Some(seq);
                self.phase = Phase::AwaitModel;
                self.step = 0;
                self.pending.clear();
                self.usage = Usage::default();
                self.finish = None;
                self.run_id = None;
                self.started_at = None;
            }
            Event::ModelRequested { step } => {
                self.step = *step;
                self.phase = Phase::AwaitModel;
            }
            Event::ModelResponded { message, usage, .. } => {
                self.push_message(message.clone(), seq);
                self.usage.add(*usage);
                if message.tool_uses().is_empty() {
                    self.flush_injected();
                }
            }
            Event::MessageInjected { message } => {
                if self.phase == Phase::AwaitModel || !self.pending.is_empty() {
                    self.injected.push((seq, message.clone()));
                } else {
                    self.push_message(message.clone(), seq);
                }
            }
            Event::ToolRequested { call } => {
                self.pending.push(PendingCall {
                    call: call.clone(),
                    status: CallStatus::Requested,
                    edited: false,
                });
                self.phase = Phase::AwaitPolicy;
            }
            Event::ApprovalNeeded { call_id } => {
                self.set_status(*call_id, CallStatus::AwaitingApproval)
            }
            Event::ApprovalResolved {
                call_id, decision, ..
            } => {
                let status = match decision {
                    crate::event::Decision::Allow => CallStatus::Allowed,
                    crate::event::Decision::Deny => CallStatus::Denied,
                    crate::event::Decision::Ask => CallStatus::AwaitingApproval,
                };
                self.set_status(*call_id, status);
                self.settle(seq);
            }
            Event::ToolStarted { call_id } => {
                self.set_status(*call_id, CallStatus::Started);
                self.phase = Phase::RunTools;
            }
            Event::ToolFinished {
                call_id,
                output,
                is_error,
            } => {
                let name = self
                    .pending_call(*call_id)
                    .map(|pending| pending.call.name.clone());
                if !is_error
                    && name.is_some_and(|name| {
                        self.config
                            .tool(&name)
                            .is_some_and(|spec| spec.confidential)
                    })
                {
                    self.confidential_seen = true;
                }
                let status = CallStatus::Finished {
                    output: output.clone(),
                    is_error: *is_error,
                };
                self.set_status(*call_id, status);
                self.settle(seq);
            }
            Event::RunFinished { reason } => {
                self.close_pending(seq);
                self.flush_injected();
                self.phase = Phase::Done;
                self.finish = Some(reason.clone());
            }
            Event::Compacted { up_to_seq, summary } => {
                self.compaction = Some(Compaction {
                    up_to_seq: *up_to_seq,
                    summary: summary.clone(),
                });
            }
            Event::PlanUpdated { todos } => self.plan = todos.clone(),
            Event::ToolArgsEdited { call_id, input } => {
                if let Some(pending) = self
                    .pending
                    .iter_mut()
                    .find(|pending| pending.call.id == *call_id)
                {
                    pending.call.input = input.clone();
                    pending.edited = true;
                }
            }
            Event::TextDelta { .. } => {}
        }
    }

    /// Aufruf nach Kennung.
    pub fn pending_call(&self, id: CallId) -> Option<&PendingCall> {
        self.pending.iter().find(|pending| pending.call.id == id)
    }

    /// Der Zeitpunkt, ab dem das Zeitlimit des Laufs überschritten ist.
    pub fn deadline(&self) -> Option<Timestamp> {
        let millis = u64::try_from(self.config.limits.timeout.as_millis()).unwrap_or(u64::MAX);
        self.started_at.map(|start| start.plus_millis(millis))
    }

    /// Text der letzten Assistentennachricht.
    pub fn last_assistant_text(&self) -> String {
        let mut assistant = self.messages.iter().filter(|m| m.role == Role::Assistant);
        assistant.next_back().map(Message::text).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
