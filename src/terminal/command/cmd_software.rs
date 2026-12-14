use crate::log_info;
use crate::terminal::{CmdContext, CmdError, CmdResult, Command};
use async_trait::async_trait;


pub struct CmdSoftware;

#[async_trait]
impl Command for CmdSoftware {
    fn name(&self) -> &'static str {
        "software"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["software"]
    }

    fn description(&self) -> &'static str {
        "Software verwalten"
    }

    fn usage(&self) -> &'static str {
        "software refresh [--plugins|libs|server_file]"
    }

    async fn execute(&self, ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
        let Some((sub, rest)) = args.split_first() else {
            return Err(CmdError::usage(self.usage()));
        };

        match sub.to_lowercase().as_str() {
            "refresh" => refresh(ctx, rest).await,
            _ => Err(CmdError::usage(self.usage())),
        }
    }
}

async fn refresh(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let sc_ref = ctx.cloud.read().await.get_software_config();
    let sc = sc_ref.read().await;

    match args {
        ["--plugins"] => sc.install_system_plugin_all().await,
        ["--libs"] => sc.install_libs_all().await,
        ["--server_file"] => sc.install_server_file_all().await,
        &_ => {
            sc.install_system_plugin_all().await.map_err(|e| CmdError::usage(e.to_string()))?;
            sc.install_system_plugin_all().await.map_err(|e| CmdError::usage(e.to_string()))?;
            sc.install_libs_all().await
        },
    }.map_err(|e| CmdError::usage(e.to_string()))?;

    log_info!("Software complete refreshed");
    Ok(())
}