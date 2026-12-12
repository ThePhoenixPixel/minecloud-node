use async_trait::async_trait;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;

pub use crate::terminal::cmd::Cmd;
use crate::types::CloudRef;
use crate::utils::error::CloudError;

mod cmd;
mod command;


pub type CmdResult<T = ()> = Result<T, CmdError>;

#[derive(Debug)]
pub enum CmdError {
    UnknownCommand(String),
    Usage(String),
    Failed(CloudError),
}

impl CmdError {
    pub fn usage(msg: impl Into<String>) -> Self {
        CmdError::Usage(msg.into())
    }
}

impl fmt::Display for CmdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CmdError::UnknownCommand(name) => {
                write!(f, "Unbekannter Befehl '{}'. Mit 'help' siehst du alle Befehle.", name)
            }
            CmdError::Usage(usage) => write!(f, "Benutzung: {}", usage),
            CmdError::Failed(e) => write!(f, "{}", e),
        }
    }
}

impl std::error::Error for CmdError {}

impl From<CloudError> for CmdError {
    fn from(e: CloudError) -> Self {
        CmdError::Failed(e)
    }
}

pub struct CmdContext<'a> {
    pub cloud: CloudRef,
    pub registry: &'a CommandRegistry,
}

#[async_trait]
pub trait Command: Send + Sync {
    fn name(&self) -> &'static str;

    fn aliases(&self) -> &'static [&'static str] {
        &[]
    }

    fn description(&self) -> &'static str;

    /// z.B. "service list [--online]"
    fn usage(&self) -> &'static str {
        ""
    }

    /// `args` enthält NUR die Argumente, nicht den Befehlsnamen selbst.
    async fn execute(&self, ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult;

    /// Vorschläge für Tab-Completion. Das letzte Element von `args` ist das
    /// gerade getippte (evtl. leere) Wort.
    fn complete(&self, _args: &[&str]) -> Vec<String> {
        Vec::new()
    }
}

/// Hilfsfunktion für `complete`: alle Optionen, die mit `current` anfangen.
pub fn candidates(options: &[&str], current: &str) -> Vec<String> {
    options
        .iter()
        .filter(|o| o.starts_with(current))
        .map(|o| o.to_string())
        .collect()
}

#[derive(Default)]
pub struct CommandRegistry {
    commands: BTreeMap<&'static str, Arc<dyn Command>>,
    aliases: HashMap<&'static str, &'static str>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<C: Command + 'static>(&mut self, command: C) -> &mut Self {
        let name = command.name();
        for alias in command.aliases() {
            self.aliases.insert(alias, name);
        }
        self.commands.insert(name, Arc::new(command));
        self
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Command>> {
        let name = self.aliases.get(name).copied().unwrap_or(name);
        self.commands.get(name).cloned()
    }

    /// Alle Befehle, alphabetisch sortiert.
    pub fn all(&self) -> Vec<Arc<dyn Command>> {
        self.commands.values().cloned().collect()
    }

    pub async fn dispatch(&self, cloud: CloudRef, line: &str) -> CmdResult {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let Some((name, args)) = parts.split_first() else {
            return Ok(());
        };

        let name = name.to_lowercase();
        let command = self
            .get(&name)
            .ok_or_else(|| CmdError::UnknownCommand(name.clone()))?;

        let ctx = CmdContext { cloud, registry: self };
        command.execute(&ctx, args).await
    }

    pub fn complete(&self, line: &str) -> Vec<String> {
        let ends_with_space = line.ends_with(char::is_whitespace);
        let parts: Vec<&str> = line.split_whitespace().collect();

        match parts.as_slice() {
            [] => self.commands.keys().map(|n| n.to_string()).collect(),
            [first] if !ends_with_space => {
                let names: Vec<&str> = self.commands.keys().copied().collect();
                candidates(&names, &first.to_lowercase())
            }
            [first, rest @ ..] => match self.get(&first.to_lowercase()) {
                Some(command) => {
                    let mut args = rest.to_vec();
                    if ends_with_space {
                        args.push("");
                    }
                    command.complete(&args)
                }
                None => Vec::new(),
            },
        }
    }
}
