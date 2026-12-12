use async_trait::async_trait;

use crate::terminal::{CmdContext, CmdResult, Command};

pub struct CmdReload;

#[async_trait]
impl Command for CmdReload {
    fn name(&self) -> &'static str {
        "reload"
    }

    fn description(&self) -> &'static str {
        "Lässt den Scheduler die Services neu prüfen"
    }

    async fn execute(&self, ctx: &CmdContext<'_>, _args: &[&str]) -> CmdResult {
        let scheduler = ctx.cloud.read().await.get_scheduler().clone();
        scheduler.check_service().await;
        Ok(())
    }
}