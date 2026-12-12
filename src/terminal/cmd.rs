use colored::{ColoredString, Colorize};
use std::io::Write;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::terminal::command::cmd_help::CmdHelp;
use crate::terminal::command::cmd_reload::CmdReload;
use crate::terminal::command::cmd_service::CmdService;
use crate::terminal::CommandRegistry;
use crate::types::CloudRef;
use crate::{log_error, log_info};

pub struct Cmd {
    prefix: ColoredString,
    cloud: CloudRef,
    registry: CommandRegistry,
}

impl Cmd {
    pub fn new(prefix: &ColoredString, cloud: CloudRef) -> Cmd {
        let mut registry = CommandRegistry::new();

        registry
            .register(CmdHelp)
            .register(CmdService)
            .register(CmdReload);

        Cmd {
            prefix: prefix.clone(),
            cloud,
            registry,
        }
    }

    pub fn get_registry(&self) -> &CommandRegistry {
        &self.registry
    }

    pub async fn start(&self) {
        let mut lines = BufReader::new(tokio::io::stdin()).lines();

        loop {
            self.print_prompt();

            let line = tokio::select! {
                result = lines.next_line() => match result {
                    Ok(Some(line)) => line,
                    Ok(None) => {
                        // stdin ist zu (systemd, docker ohne -it, screen ohne Eingabe ...).
                        // Nicht beenden und nicht im Kreis drehen: auf Strg+C warten.
                        log_info!("Keine Konsole verfügbar, die Cloud läuft weiter. Beenden mit Strg+C.");
                        let _ = tokio::signal::ctrl_c().await;
                        break;
                    }
                    Err(e) => {
                        log_error!("Fehler beim Lesen der Eingabe: {}", e);
                        break;
                    }
                },
                _ = tokio::signal::ctrl_c() => {
                    println!();
                    break;
                }
            };

            let line = line.trim();

            if matches!(line.to_lowercase().as_str(), "exit" | "stop") {
                break;
            }

            if let Err(e) = self.registry.dispatch(self.cloud.clone(), line).await {
                log_error!("{}", e);
            }
        }

        let mut cloud = self.cloud.write().await;
        cloud.disable().await;
    }

    fn print_prompt(&self) {
        print!("{} ", format!("{} >>", self.prefix).blue());
        let _ = std::io::stdout().flush();
    }
}