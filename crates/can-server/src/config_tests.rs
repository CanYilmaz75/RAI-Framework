use super::*;
use can_core::{Decision, InMemoryBank, MemoryStore, SessionId};

const FULL: &str = r#"
listen = "0.0.0.0:9000"
worker = "worker-7"

[store]
kind = "postgres"
url_env = "CAN_DATABASE_URL"

[[agents]]
name = "helfer"
model = "mein-modell"
system = "Du hilfst."
provider = "anthropic"
api_key_env = "MODELL_KEY"
tools = ["read_file", "http_fetch"]
http_allowed_hosts = ["example.com"]
max_steps = 20

[[agents.rules]]
tool = "http_fetch"
decision = "allow"

[[tenants]]
name = "acme"
max_concurrent_runs = 3
max_tokens = 500000

[[tenants.keys]]
key_env = "ACME_ADA_KEY"
user = "ada"
role = "admin"
"#;

fn bank() -> Arc<dyn MemoryBank> {
    Arc::new(InMemoryBank::new())
}

fn env(name: &str) -> Option<String> {
    match name {
        "ACME_ADA_KEY" => Some("ein-langer-api-schluessel".to_owned()),
        "MODELL_KEY" => Some("modell-geheim".to_owned()),
        _ => None,
    }
}

#[test]
fn full_file_parses_and_builds_directory_and_agents() {
    let config = ServerConfig::parse(FULL).unwrap();
    assert_eq!(
        (config.listen.as_str(), config.worker.as_deref()),
        ("0.0.0.0:9000", Some("worker-7"))
    );
    assert!(
        matches!(&config.store, StoreConfig::Postgres { url_env, .. } if url_env == "CAN_DATABASE_URL")
    );
    assert_eq!(
        config.agents[0].rules[0],
        Rule::tool("http_fetch").decide(Decision::Allow)
    );

    let directory = config.directory(env).unwrap();
    let ada = directory
        .authenticate(Some("Bearer ein-langer-api-schluessel"))
        .unwrap();
    assert_eq!((ada.tenant.as_str(), ada.role), ("acme", Role::Admin));
    assert_eq!(
        directory.quota("acme"),
        Quota {
            max_concurrent_runs: 3,
            max_tokens: 500_000,
            max_cost_cents: 0
        }
    );

    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let agents = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(config.agents(&store, &bank(), env))
        .unwrap();
    let tools: Vec<&str> = agents["helfer"]
        .config()
        .tools
        .iter()
        .map(|spec| spec.name.as_str())
        .collect();
    assert_eq!(tools, ["http_fetch", "read_file"]);
    assert_eq!(agents["helfer"].config().limits.max_steps, 20);
}

#[test]
fn defaults_and_rejections() {
    let config = ServerConfig::parse("").unwrap();
    assert_eq!(config.listen, "127.0.0.1:8080");
    assert!(matches!(config.store, StoreConfig::Memory));
    assert!(
        ServerConfig::parse("[[agents]]\nname = \"a\"\nmodel = \"m\"\ntools = [\"rm\"]").is_err()
    );
    assert!(
        ServerConfig::parse("[[agents]]\nname = \"a\"\nmodel = \"m\"\nprovider = \"x\"").is_err()
    );
    let twice = "[[agents]]\nname = \"a\"\nmodel = \"m\"\n[[agents]]\nname = \"a\"\nmodel = \"m\"";
    assert!(
        ServerConfig::parse(twice)
            .unwrap_err()
            .to_string()
            .contains("doppelt")
    );
    assert!(
        ServerConfig::parse("[[tenants]]\nname = \"a\"\n[[tenants.keys]]\nkey = \"geheim\"")
            .is_err()
    );
}

#[test]
fn missing_or_short_keys_are_refused() {
    let config = ServerConfig::parse(FULL).unwrap();
    assert!(
        config
            .directory(|_| None)
            .unwrap_err()
            .to_string()
            .contains("ACME_ADA_KEY")
    );
    assert!(config.directory(|_| Some("kurz".to_owned())).is_err());
}

#[tokio::test]
async fn stores_open_and_missing_database_url_is_reported() {
    let memory = ServerConfig::parse("").unwrap();
    let storage = memory.open_store(env).await.unwrap();
    let (store, sessions) = (storage.store, storage.sessions);
    assert!(storage.memory.all("acme").await.unwrap().is_empty());
    assert!(store.load(SessionId::new()).await.unwrap().is_empty());
    assert!(sessions.list("acme").await.unwrap().is_empty());
    let postgres = ServerConfig::parse(FULL).unwrap();
    assert!(
        postgres
            .open_store(env)
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("CAN_DATABASE_URL")
    );
}

#[tokio::test]
async fn isolation_settings_reach_the_agent() {
    let text = r#"
encryption_key_env = "STORE_KEY"

[secrets]
kind = "files"
dir = "/run/secrets"

[[agents]]
name = "sicher"
model = "m"
tools = ["read_file", "shell", "http_fetch"]
confidential_tools = ["read_file"]
exfiltration_guard = "deny"
blocked_terms = ["Projekt Zeus"]

[agents.sandbox]
mode = "namespaces"
memory_mb = 256
"#;
    let config = ServerConfig::parse(text).unwrap();
    assert!(
        config.agents[0].isolate_workdir,
        "im Dienst ist das getrennte Arbeitsverzeichnis die Vorgabe"
    );
    assert!(config.secret_names().contains(&"STORE_KEY".to_owned()));
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let agents = config.agents(&store, &bank(), env).await.unwrap();
    let agent = agents["sicher"].config();
    assert_eq!(agent.exfiltration_guard, Some(Decision::Deny));
    let confidential: Vec<&str> = agent
        .tools
        .iter()
        .filter(|spec| spec.confidential)
        .map(|spec| spec.name.as_str())
        .collect();
    assert_eq!(confidential, ["read_file"]);

    // Ohne den Schlüssel startet der Dienst nicht; mit einem falschen auch nicht.
    assert!(
        config
            .open_store(env)
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("STORE_KEY")
    );
    let short = |name: &str| (name == "STORE_KEY").then(|| "abc".to_owned());
    assert!(config.open_store(short).await.is_err());
    let good = |name: &str| (name == "STORE_KEY").then(|| "00".repeat(32));
    assert!(config.open_store(good).await.is_ok());

    let both = "[[agents]]\nname = \"a\"\nmodel = \"m\"\n[agents.mcp.x]\ncommand = \"c\"\nurl = \"http://x\"";
    let error = ServerConfig::parse(both)
        .unwrap()
        .agents(&store, &bank(), env)
        .await
        .err()
        .unwrap();
    assert!(error.to_string().contains("genau eines"));
}

#[tokio::test]
async fn coding_tools_memory_and_skills_come_from_the_config() {
    let dir = std::env::temp_dir().join(format!("can-server-skills-{}", SessionId::new()));
    std::fs::create_dir_all(dir.join("skills/release")).unwrap();
    std::fs::write(dir.join("AGENTS.md"), "Antworte auf Deutsch.").unwrap();
    std::fs::write(
        dir.join("skills/release/SKILL.md"),
        "---\nname: release\ndescription: Versionen\n---\nErst testen.",
    )
    .unwrap();
    let text = format!(
        "[[agents]]\nname = \"coder\"\nmodel = \"m\"\nsystem = \"Du programmierst.\"\n\
         tools = [\"read_file\", \"edit_file\", \"ls\", \"glob\", \"grep\", \"write_todos\"]\n\
         memory_file = \"{0}/AGENTS.md\"\nskills_dir = \"{0}/skills\"\n",
        dir.display()
    );
    let config = ServerConfig::parse(&text).unwrap();
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let agents = config.agents(&store, &bank(), env).await.unwrap();
    let agent = agents["coder"].config();
    let tools: Vec<&str> = agent.tools.iter().map(|spec| spec.name.as_str()).collect();
    assert_eq!(
        tools,
        [
            "edit_file",
            "glob",
            "grep",
            "load_skill",
            "ls",
            "read_file",
            "write_todos"
        ]
    );
    let system = agent.system.as_deref().unwrap();
    assert!(system.starts_with("Du programmierst.") && system.contains("Antworte auf Deutsch."));
    assert!(system.contains("- release: Versionen") && !system.contains("Erst testen."));
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn every_provider_kind_is_configurable() {
    let text = r#"
[[agents]]
name = "claude-vertex"
model = "claude-sonnet"
provider = "vertex_anthropic"
project = "mein-projekt"
location = "europe-west1"
token_env = "VERTEX_TOKEN"

[[agents]]
name = "bedrock"
model = "anthropic.claude-v2"
provider = "bedrock"
region = "eu-central-1"
api_key_env = "BEDROCK_KEY"

[[agents]]
name = "lokal"
model = "llama3"
provider = "ollama"
"#;
    let config = ServerConfig::parse(text).unwrap();
    let names = config.secret_names();
    assert!(
        names.contains(&"VERTEX_TOKEN".to_owned()) && names.contains(&"BEDROCK_KEY".to_owned())
    );
    let lookup =
        |name: &str| matches!(name, "VERTEX_TOKEN" | "BEDROCK_KEY").then(|| "geheim".to_owned());
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    assert_eq!(
        config.agents(&store, &bank(), lookup).await.unwrap().len(),
        3
    );

    let unknown =
        ServerConfig::parse("[[agents]]\nname = \"x\"\nmodel = \"m\"\nprovider = \"gpt\"");
    assert!(unknown.unwrap_err().to_string().contains("erlaubt"));
    let incomplete =
        ServerConfig::parse("[[agents]]\nname = \"x\"\nmodel = \"m\"\nprovider = \"bedrock\"")
            .unwrap();
    assert!(
        incomplete
            .agents(&store, &bank(), lookup)
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("region")
    );
}

#[tokio::test]
async fn agents_can_use_earlier_agents_as_blocking_or_background_helpers() {
    let text = r#"
[[agents]]
name = "rechercheur"
model = "m"
provider = "ollama"

[[agents]]
name = "chef"
model = "m"
provider = "ollama"
subagents = ["rechercheur"]
background_agents = ["rechercheur"]
"#;
    let config = ServerConfig::parse(text).unwrap();
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let agents = config.agents(&store, &bank(), env).await.unwrap();
    let tools: Vec<&str> = agents["chef"]
        .config()
        .tools
        .iter()
        .map(|spec| spec.name.as_str())
        .collect();
    assert_eq!(
        tools,
        [
            "rechercheur",
            "rechercheur__cancel",
            "rechercheur__check",
            "rechercheur__list",
            "rechercheur__message",
            "rechercheur__start"
        ]
    );
    let backwards = text.replace("subagents = [\"rechercheur\"]", "subagents = [\"chef\"]");
    let error = ServerConfig::parse(&backwards)
        .unwrap()
        .agents(&store, &bank(), env)
        .await
        .err()
        .unwrap();
    assert!(error.to_string().contains("weiter unten"), "{error}");
}

#[tokio::test]
async fn memory_switches_on_the_memory_tools() {
    let text = "[[agents]]\nname = \"a\"\nmodel = \"m\"\nprovider = \"ollama\"\nmemory = true\n";
    let config = ServerConfig::parse(text).unwrap();
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let agents = config.agents(&store, &bank(), env).await.unwrap();
    let tools: Vec<&str> = agents["a"]
        .config()
        .tools
        .iter()
        .map(|spec| spec.name.as_str())
        .collect();
    assert_eq!(tools, ["forget", "recall", "remember"]);
}
