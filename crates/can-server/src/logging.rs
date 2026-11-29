//! Ausgabe der Protokollmeldungen auf die Standardfehlerausgabe.
//!
//! `RUST_LOG` wählt, was erscheint (Vorgabe `info`), `CAN_LOG_FORMAT=json` schreibt eine
//! JSON-Zeile je Meldung, etwa für Loki oder Elasticsearch.

use tracing_subscriber::EnvFilter;

/// Form der Meldungen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFormat {
    /// Lesbarer Text.
    Text,
    /// Eine JSON-Zeile je Meldung.
    Json,
}

impl LogFormat {
    /// Aus dem Wert von `CAN_LOG_FORMAT`; Unbekanntes und Fehlendes ergibt Text.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("json") => Self::Json,
            _ => Self::Text,
        }
    }
}

/// Richtet die Ausgabe einmal für den Prozess ein; spätere Aufrufe ändern nichts.
pub fn init(format: LogFormat, filter: Option<&str>) {
    let filter = filter
        .and_then(|filter| EnvFilter::try_new(filter).ok())
        .unwrap_or_else(|| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr);
    let _ = match format {
        LogFormat::Json => builder.json().try_init(),
        LogFormat::Text => builder.try_init(),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_comes_from_the_setting() {
        assert_eq!(LogFormat::from_setting(Some("json")), LogFormat::Json);
        assert_eq!(LogFormat::from_setting(Some(" JSON ")), LogFormat::Json);
        assert_eq!(LogFormat::from_setting(Some("text")), LogFormat::Text);
        assert_eq!(LogFormat::from_setting(None), LogFormat::Text);
    }

    #[test]
    fn init_is_safe_to_call_twice_and_with_a_bad_filter() {
        init(LogFormat::Json, Some("can_server=debug"));
        init(LogFormat::Text, Some("[[kaputt"));
        tracing::info!("Protokoll eingerichtet");
    }
}
