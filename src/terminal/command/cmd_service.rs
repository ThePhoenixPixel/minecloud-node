use async_trait::async_trait;

use crate::log_info;
use crate::terminal::{candidates, CmdContext, CmdError, CmdResult, Command};

pub struct CmdService;

#[async_trait]
impl Command for CmdService {
    fn name(&self) -> &'static str {
        "service"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["services"]
    }

    fn description(&self) -> &'static str {
        "Locale Services anzeigen"
    }

    fn usage(&self) -> &'static str {
        "service list [--online|--on]"
    }

    async fn execute(&self, ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
        match args {
            ["list"] => list(ctx, false).await,
            ["list", "--online" | "--on"] => list(ctx, true).await,
            _ => Err(CmdError::usage(self.usage())),
        }
    }

    fn complete(&self, args: &[&str]) -> Vec<String> {
        match args {
            [] => candidates(&["list"], ""),
            [current] => candidates(&["list"], current),
            ["list", current] => candidates(&["--online"], current),
            _ => Vec::new(),
        }
    }
}

async fn list(ctx: &CmdContext<'_>, only_online: bool) -> CmdResult {
    let service_manager = ctx.cloud.read().await.get_node_manager().get_service_manager();
    let services = service_manager.read().await.filter_services(|_| true).await;

    log_info!("Name | Status | Spieler | Server Address | Plugin Listener");

    let mut shown: u32 = 0;
    for service in &services {
        let s = service.read().await;
        if only_online && !s.is_running() {
            continue;
        }
        log_info!(
            "{} | {:?} | {} | {} | {}",
            s.get_name(),
            s.get_status(),
            s.get_current_players(),
            s.get_server_listener().to_string(),
            s.get_plugin_listener().to_string()
        );
        shown += 1;
    }

    if shown == 0 {
        log_info!("No services found");
    }
    Ok(())
}