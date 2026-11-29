//! Anbieterneutrales Nachrichtenformat. Jeder Provider übersetzt in beide Richtungen.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::event::ToolCall;
use crate::ids::CallId;

/// Absender einer Nachricht.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Anweisungen an das Modell.
    System,
    /// Der Mensch oder die aufrufende Anwendung.
    User,
    /// Das Modell.
    Assistant,
    /// Ergebnisse von Tools.
    Tool,
}

/// Eine Nachricht im Gesprächsverlauf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// Absender.
    pub role: Role,
    /// Inhalt in Blöcken.
    pub content: Vec<ContentBlock>,
}

/// Ein Inhaltsblock einer Nachricht.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ContentBlock {
    /// Text.
    Text(String),
    /// Ein Bild.
    Image {
        /// MIME-Typ, etwa `image/png`.
        media_type: String,
        /// Bilddaten.
        data: Bytes,
    },
    /// Ein Tool-Aufruf des Modells.
    ToolUse {
        /// Kennung des Aufrufs.
        id: CallId,
        /// Name des Tools.
        name: String,
        /// Argumente als JSON.
        input: Value,
    },
    /// Das Ergebnis eines Tool-Aufrufs.
    ToolResult {
        /// Kennung des Aufrufs.
        call_id: CallId,
        /// Das Ergebnis.
        output: ToolOutput,
        /// Ob das Ergebnis ein Fehler ist.
        is_error: bool,
    },
    /// Gedankengang des Modells, falls der Anbieter ihn liefert.
    Reasoning {
        /// Der Text.
        text: String,
        /// Signatur, die unverändert zurück an den Anbieter muss.
        signature: Option<String>,
    },
}

impl Message {
    /// Nutzernachricht aus reinem Text.
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: vec![ContentBlock::Text(text.into())],
        }
    }

    /// Assistentennachricht aus reinem Text.
    pub fn assistant(text: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: vec![ContentBlock::Text(text.into())],
        }
    }

    /// Alle Textblöcke aneinandergehängt.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for block in &self.content {
            if let ContentBlock::Text(text) = block {
                out.push_str(text);
            }
        }
        out
    }

    /// Alle Tool-Aufrufe der Nachricht in ihrer Reihenfolge.
    pub fn tool_uses(&self) -> Vec<ToolCall> {
        self.content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::ToolUse { id, name, input } => Some(ToolCall {
                    id: *id,
                    name: name.clone(),
                    input: input.clone(),
                }),
                _ => None,
            })
            .collect()
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self::user(text)
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self::user(text)
    }
}

/// Ergebnis eines Tools: eine Liste aus Text- und Bildblöcken.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ToolOutput(pub Vec<OutputBlock>);

/// Ein Block einer Tool-Ausgabe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[non_exhaustive]
pub enum OutputBlock {
    /// Text.
    Text(String),
    /// Ein Bild.
    Image {
        /// MIME-Typ, etwa `image/png`.
        media_type: String,
        /// Bilddaten.
        data: Bytes,
    },
}

impl ToolOutput {
    /// Ausgabe aus einem einzelnen Textblock.
    pub fn text(text: impl Into<String>) -> Self {
        Self(vec![OutputBlock::Text(text.into())])
    }

    /// Alle Textblöcke aneinandergehängt.
    pub fn as_text(&self) -> String {
        let mut out = String::new();
        for block in &self.0 {
            if let OutputBlock::Text(text) = block {
                out.push_str(text);
            }
        }
        out
    }
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self::text(text)
    }
}

impl From<&str> for ToolOutput {
    fn from(text: &str) -> Self {
        Self::text(text)
    }
}

/// Rohdaten, als Hex-Text serialisiert.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bytes(pub Vec<u8>);

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut hex = String::with_capacity(self.0.len() * 2);
        for byte in &self.0 {
            hex.push_str(&format!("{byte:02x}"));
        }
        serializer.serialize_str(&hex)
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let hex = String::deserialize(deserializer)?;
        if !hex.is_ascii() || hex.len() % 2 != 0 {
            return Err(serde::de::Error::custom("ungültige Hex-Daten"));
        }
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
            .collect::<Result<Vec<u8>, _>>()
            .map(Bytes)
            .map_err(|_| serde::de::Error::custom("ungültige Hex-Daten"))
    }
}

/// Token-Verbrauch einer oder mehrerer Modellantworten.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Token der Eingabe.
    pub input_tokens: u64,
    /// Token der Ausgabe.
    pub output_tokens: u64,
    /// Davon aus dem Prompt-Cache gelesen.
    pub cached_tokens: u64,
}

impl Usage {
    /// Addiert einen weiteren Verbrauch, ohne überzulaufen.
    pub fn add(&mut self, other: Usage) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cached_tokens = self.cached_tokens.saturating_add(other.cached_tokens);
    }

    /// Eingabe- plus Ausgabe-Token.
    pub fn total(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// Preise eines Modells je Million Token, in einer frei gewählten Währung. Das Framework
/// enthält keine fest einkodierten Preise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pricing {
    #[serde(default)]
    /// Preis je Million Token der Eingabe.
    pub input_per_million: f64,
    #[serde(default)]
    /// Preis je Million Token der Ausgabe.
    pub output_per_million: f64,
    /// Preis für Eingabe-Token aus dem Cache; ohne Angabe gilt der Eingabepreis.
    pub cached_per_million: Option<f64>,
}

impl Pricing {
    /// Kosten eines Verbrauchs.
    pub fn cost(&self, usage: Usage) -> f64 {
        let cached = usage.cached_tokens.min(usage.input_tokens);
        let fresh = usage.input_tokens - cached;
        let cached_price = self.cached_per_million.unwrap_or(self.input_per_million);
        (fresh as f64 * self.input_per_million
            + cached as f64 * cached_price
            + usage.output_tokens as f64 * self.output_per_million)
            / 1_000_000.0
    }
}

/// Grund, aus dem das Modell seine Antwort beendet hat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// Das Modell ist fertig.
    EndTurn,
    /// Das Modell wartet auf Tool-Ergebnisse.
    ToolUse,
    /// Die Ausgabegrenze wurde erreicht.
    MaxTokens,
    /// Ein anderer Grund.
    Other,
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
