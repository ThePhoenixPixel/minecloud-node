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


async fn refresh(
    ctx: &CmdContext<'_>,
    args: &[&str],
) -> CmdResult {
    let sc_ref = ctx.cloud.read().await.get_software_config();
    let sc = sc_ref.read().await;

    let force = args.contains(&"--force");
    let options: Vec<&str> = args
        .iter()
        .copied()
        .filter(|arg| *arg != "--force")
        .collect();

    match options.as_slice() {
        ["--plugins"] => {
            sc.install_system_plugin_all(force).await
        }

        ["--libs"] => {
            sc.install_libs_all(force).await
        }

        ["--server_file"] => {
            sc.install_server_file_all(force).await
        }

        [] => {
            sc.install_system_plugin_all(force).await?;
            sc.install_libs_all(force).await?;
            sc.install_server_file_all(force).await
        }

        _ => return Err(CmdError::usage("Invalid refresh arguments")),
    }
        .map_err(|e| CmdError::usage(e.to_string()))?;

    log_info!("Software complete refreshed (force: {})", force);

    Ok(())
}
