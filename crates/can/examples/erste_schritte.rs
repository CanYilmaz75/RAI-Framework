//! Das Beispiel aus `docs/erste-schritte.md`. Start:
//! `ANTHROPIC_API_KEY=… cargo run -p can --features providers --example erste_schritte`

use can::prelude::*;

/// Liefert die Temperatur in einer Stadt.
#[tool(effect = "read_only")]
async fn temperature(city: String) -> Result<String, ToolError> {
    Ok(format!("In {city} sind es 21 Grad."))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let provider = can::providers::ProviderSettings {
        kind: "anthropic".into(),
        ..Default::default()
    }
    .build(&|name| std::env::var(name).ok())?;
    let agent = Agent::builder()
        .provider_arc(provider)
        .model("claude-haiku-5-5")
        .tool(temperature)
        .build()?;
    let outcome = agent
        .complete(SessionId::new(), "Wie warm ist es in Köln?")
        .await?;
    match outcome.reason {
        FinishReason::Completed => println!("{}", outcome.text),
        reason => eprintln!("Lauf ohne Ergebnis beendet: {reason:?}"),
    }
    Ok(())
}
