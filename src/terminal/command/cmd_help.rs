use async_trait::async_trait;

use crate::log_info;
use crate::terminal::{CmdContext, CmdError, CmdResult, Command};


pub struct CmdHelp;

#[async_trait]
impl Command for CmdHelp {
    fn name(&self) -> &'static str {
        "help"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["?"]
    }

    fn description(&self) -> &'static str {
        "Zeigt alle Befehle oder die Hilfe zu einem Befehl"
    }

    fn usage(&self) -> &'static str {
        "help [befehl]"
    }

    async fn execute(&self, ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
        match args {
            [] => {
                log_info!("Verfügbare Befehle:");
                for command in ctx.registry.all() {
                    log_info!("  {:<10} {}", command.name(), command.description());
                }
                log_info!("  exit       Cloud beenden (auch: stop, Strg+C)");
                Ok(())
            }
            [name, ..] => match ctx.registry.get(&name.to_lowercase()) {
                Some(command) => {
                    log_info!("{}: {}", command.name(), command.description());
                    if !command.usage().is_empty() {
                        log_info!("Benutzung: {}", command.usage());
                    }
                    Ok(())
                }
                None => Err(CmdError::UnknownCommand(name.to_string())),
            },
        }
    }
}