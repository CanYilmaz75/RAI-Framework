//! Hilfsschritte beim Falten der Events in [`RunState`].

use crate::ids::CallId;
use crate::message::{ContentBlock, Message, Role, ToolOutput};
use crate::state::{CallStatus, PendingCall, Phase, RunState};

impl RunState {
    pub(crate) fn push_message(&mut self, message: Message, seq: u64) {
        self.messages.push(message);
        self.message_seqs.push(seq);
    }

    pub(crate) fn set_status(&mut self, id: CallId, status: CallStatus) {
        if let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.call.id == id)
        {
            pending.status = status;
        }
    }

    /// Nach jeder Entscheidung und jedem Ergebnis: Sind alle Aufrufe entschieden, geht es in
    /// `RunTools`; sind alle fertig, wandern die Ergebnisse in Aufrufreihenfolge in den Verlauf.
    pub(crate) fn settle(&mut self, seq: u64) {
        if self.pending.is_empty() || self.pending.iter().any(PendingCall::is_unresolved) {
            return;
        }
        self.phase = Phase::RunTools;
        let finished =
            |pending: &PendingCall| matches!(pending.status, CallStatus::Finished { .. });
        if self.pending.iter().all(finished) {
            self.close_pending(seq);
        }
    }

    /// Gibt die eingeschobenen Nachrichten in den Verlauf, sobald das gefahrlos geht.
    pub(crate) fn flush_injected(&mut self) {
        for (seq, message) in std::mem::take(&mut self.injected) {
            self.push_message(message, seq);
        }
    }

    /// Schreibt für jeden offenen Aufruf ein Ergebnis in den Verlauf, damit dieser gültig bleibt.
    pub(crate) fn close_pending(&mut self, seq: u64) {
        if self.pending.is_empty() {
            return;
        }
        let content = self
            .pending
            .drain(..)
            .map(|pending| match pending.status {
                CallStatus::Finished { output, is_error } => ContentBlock::ToolResult {
                    call_id: pending.call.id,
                    output,
                    is_error,
                },
                _ => ContentBlock::ToolResult {
                    call_id: pending.call.id,
                    output: ToolOutput::text(
                        "Der Lauf endete, bevor dieses Tool ein Ergebnis lieferte.",
                    ),
                    is_error: true,
                },
            })
            .collect();
        self.push_message(
            Message {
                role: Role::Tool,
                content,
            },
            seq,
        );
        self.flush_injected();
    }
}
