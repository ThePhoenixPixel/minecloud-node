use async_trait::async_trait;
use std::fmt::Display;

use crate::log_info;
use crate::manager::TaskManagerRef;
use crate::terminal::{candidates, CmdContext, CmdError, CmdResult, Command};
use crate::types::{EntityId, ServicePlayerStatus, ServiceProcessRef, TaskRef};

pub struct CmdService;

const SUBCOMMANDS: &[&str] = &["list", "info", "start", "stop", "restart"];

const USAGE: &str = "service list [--online|--on]
service info <name|id>
service start <task> [anzahl]
service stop <name|id>
service stop all
service stop task <task>
service restart <name|id>";

const STOP_MSG: &str = "Stopped from console";

#[async_trait]
impl Command for CmdService {
    fn name(&self) -> &'static str {
        "service"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["services"]
    }

    fn description(&self) -> &'static str {
        "Services anzeigen, starten und stoppen"
    }

    fn usage(&self) -> &'static str {
        USAGE
    }

    async fn execute(&self, ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
        let Some((sub, rest)) = args.split_first() else {
            return Err(CmdError::usage(USAGE));
        };

        match sub.to_lowercase().as_str() {
            "list" => list(ctx, rest).await,
            "info" => info(ctx, rest).await,
            "start" => start(ctx, rest).await,
            "stop" => stop(ctx, rest).await,
            "restart" => restart(ctx, rest).await,
            _ => Err(CmdError::usage(USAGE)),
        }
    }

    fn complete(&self, args: &[&str]) -> Vec<String> {
        match args {
            [] => candidates(SUBCOMMANDS, ""),
            [current] => candidates(SUBCOMMANDS, current),
            [sub, current] => match sub.to_lowercase().as_str() {
                "list" => candidates(&["--online"], current),
                "stop" => candidates(&["all", "task"], current),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// service list
// ---------------------------------------------------------------------------

async fn list(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let only_online = match args {
        [] => false,
        [flag] if matches!(flag.to_lowercase().as_str(), "--online" | "--on") => true,
        _ => return Err(CmdError::usage("service list [--online|--on]")),
    };

    let service_manager = ctx.cloud.read().await.get_node_manager().get_service_manager();
    let services = service_manager.read().await.filter_services(|_| true).await;

    let mut rows = Vec::new();
    for service in &services {
        let s = service.read().await;
        if only_online && !s.is_running() {
            continue;
        }
        rows.push((
            s.get_name().to_string(),
            s.get_task_name().to_string(),
            s.get_status().to_string(),
            s.get_current_players(),
            s.get_server_listener().to_string(),
        ));
    }

    if rows.is_empty() {
        log_info!("Keine Services gefunden");
        return Ok(());
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));

    let name_w = rows.iter().map(|r| r.0.len()).max().unwrap_or(4).max(4);
    let task_w = rows.iter().map(|r| r.1.len()).max().unwrap_or(4).max(4);
    let status_w = rows.iter().map(|r| r.2.len()).max().unwrap_or(6).max(6);

    let header = format!(
        "{:<name_w$} | {:<task_w$} | {:<status_w$} | Spieler | Adresse",
        "Name", "Task", "Status"
    );
    log_info!("{}", header);
    for (name, task, status, players, address) in rows {
        let line = format!(
            "{:<name_w$} | {:<task_w$} | {:<status_w$} | {:>7} | {}",
            name, task, status, players, address
        );
        log_info!("{}", line);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// service info <name|id>
// ---------------------------------------------------------------------------

async fn info(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let [input] = args else {
        return Err(CmdError::usage("service info <name|id>"));
    };

    let service_ref = find_service(ctx, input).await?;
    let player_status = {
        let service_manager = ctx.cloud.read().await.get_node_manager().get_service_manager();
        service_manager.read().await.get_service_player_status(&service_ref).await.unwrap_or(ServicePlayerStatus::Full(101))
    };


    let s = service_ref.read().await;

    log_info!("Service {}", s.get_name());
    row("ID", s.get_id());
    row("Task", s.get_task_name());
    row("Status", s.get_status());
    row("Node", s.get_parent_node());
    row("Spieler", s.get_current_players());
    row("Spieler Status", player_status);
    row("Gestartet", time(s.get_started_at()));
    row("Gestoppt", time(s.get_stopped_at()));
    row("Idle seit", time(s.get_idle_since()));
    row("Server", s.get_server_listener().to_string());
    row("Plugin", s.get_plugin_listener().to_string());
    row("Cloud", s.get_cloud_listener().to_string());
    row("Pfad", s.get_path().display());
    Ok(())
}

// ---------------------------------------------------------------------------
// service start <task> [anzahl]
// ---------------------------------------------------------------------------

async fn start(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let (task_name, count) = parse_start_args(args)?;

    let task_ref = find_task(ctx, task_name).await?;
    // Kopie nehmen, damit beim Start kein Lock auf dem Task gehalten wird
    let task = task_ref.read().await.clone();

    let node_manager = ctx.cloud.read().await.get_node_manager();
    if !node_manager.is_responsible_for_task(&task).await {
        return Err(CmdError::usage(format!(
            "Task '{}' darf auf dieser Node nicht laufen",
            task_name
        )));
    }

    for i in 1..=count {
        node_manager
            .start_service_from_task(&task)
            .await
            .map_err(|e| {
                CmdError::usage(format!(
                    "Service {}/{} von Task '{}' konnte nicht gestartet werden: {}",
                    i, count, task_name, e
                ))
            })?;
        log_info!("Service {}/{} von Task {} wird gestartet", i, count, task_name);
    }
    Ok(())
}

fn parse_start_args<'a>(args: &[&'a str]) -> CmdResult<(&'a str, usize)> {
    match args {
        [task] => Ok((*task, 1)),
        [task, count] => {
            let count: usize = count
                .parse()
                .map_err(|_| CmdError::usage("Die Anzahl muss eine ganze Zahl sein"))?;
            Ok((*task, count))
        }
        _ => Err(CmdError::usage("service start <task> [anzahl]")),
    }
}

// ---------------------------------------------------------------------------
// service stop <name|id> | all | task <task>
// ---------------------------------------------------------------------------

async fn stop(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    match args {
        ["all"] => stop_all(ctx).await,
        ["task", task] => stop_task(ctx, task).await,
        [input] => stop_one(ctx, input).await,
        _ => Err(CmdError::usage(
            "service stop <name|id> | service stop all | service stop task <task>",
        )),
    }
}

async fn stop_one(ctx: &CmdContext<'_>, input: &str) -> CmdResult {
    let service_ref = find_service(ctx, input).await?;
    // Guard wieder freigeben, bevor gestoppt wird (der Stop braucht Schreibzugriff)
    let (id, name, started) = {
        let s = service_ref.read().await;
        (*s.get_id(), s.get_name().to_string(), s.is_start())
    };

    if !started {
        return Err(CmdError::usage(format!("Service '{}' läuft nicht", name)));
    }

    log_info!("Stoppe Service {}...", name);
    let node_manager = ctx.cloud.read().await.get_node_manager();
    node_manager.stop_service(id, STOP_MSG).await;
    log_info!("Service {} gestoppt", name);
    Ok(())
}

async fn stop_task(ctx: &CmdContext<'_>, task_name: &str) -> CmdResult {
    let service_manager = ctx.cloud.read().await.get_node_manager().get_service_manager();
    let services = service_manager
        .read()
        .await
        .filter_services(|s| s.is_start() && s.get_task_name() == task_name)
        .await;

    if services.is_empty() {
        return Err(CmdError::usage(format!(
            "Keine laufenden Services von Task '{}'",
            task_name
        )));
    }

    let node_manager = ctx.cloud.read().await.get_node_manager();
    for service in services {
        let (id, name) = {
            let s = service.read().await;
            (*s.get_id(), s.get_name().to_string())
        };
        log_info!("Stoppe Service {}...", name);
        node_manager.stop_service(id, STOP_MSG).await;
    }
    log_info!("Alle Services von Task {} gestoppt", task_name);
    Ok(())
}

async fn stop_all(ctx: &CmdContext<'_>) -> CmdResult {
    let service_manager = ctx.cloud.read().await.get_node_manager().get_service_manager();
    let count = service_manager
        .read()
        .await
        .filter_services(|s| s.is_start())
        .await
        .len();

    if count == 0 {
        log_info!("Keine laufenden Services");
        return Ok(());
    }

    log_info!("Stoppe {} Services...", count);
    let node_manager = ctx.cloud.read().await.get_node_manager();
    node_manager.stop_all_local_services(STOP_MSG).await;
    log_info!("Alle Services gestoppt");
    Ok(())
}

// ---------------------------------------------------------------------------
// service restart <name|id>
// ---------------------------------------------------------------------------

/// Stoppt den Service und startet einen neuen aus derselben Task.
/// Bei Tasks mit `delete_on_stop` wird der alte Service beim Stoppen gelöscht,
/// deshalb gibt es hier bewusst keinen "gleichen" Service wieder.
async fn restart(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let [input] = args else {
        return Err(CmdError::usage("service restart <name|id>"));
    };

    let service_ref = find_service(ctx, input).await?;
    let (id, name, task_name, started) = {
        let s = service_ref.read().await;
        (
            *s.get_id(),
            s.get_name().to_string(),
            s.get_task_name().to_string(),
            s.is_start(),
        )
    };

    // Vor dem Stoppen prüfen, ob es die Task noch gibt, sonst wäre der Service weg
    let task_ref = find_task(ctx, &task_name).await?;
    let task = task_ref.read().await.clone();

    let node_manager = ctx.cloud.read().await.get_node_manager();

    if started {
        log_info!("Stoppe Service {}...", name);
        node_manager.stop_service(id, STOP_MSG).await;
    }

    log_info!("Starte neuen Service von Task {}...", task_name);
    node_manager
        .start_service_from_task(&task)
        .await
        .map_err(|e| {
            CmdError::usage(format!(
                "Service von Task '{}' konnte nicht gestartet werden: {}",
                task_name, e
            ))
        })?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Hilfsfunktionen
// ---------------------------------------------------------------------------

async fn task_manager(ctx: &CmdContext<'_>) -> TaskManagerRef {
    ctx.cloud.read().await.get_task_manager()
}

/// Sucht einen lokalen Service über seine ID (UUID) oder seinen Namen.
async fn find_service(ctx: &CmdContext<'_>, input: &str) -> CmdResult<ServiceProcessRef> {
    let service_manager = ctx.cloud.read().await.get_node_manager().get_service_manager();
    let guard = service_manager.read().await;

    if let Ok(id) = input.parse::<EntityId>() {
        return guard.find_from_id(&id).ok_or_else(|| not_found(input));
    }

    let found = guard
        .filter_services(|s| s.get_name().eq_ignore_ascii_case(input))
        .await;
    found.into_iter().next().ok_or_else(|| not_found(input))
}

async fn find_task(ctx: &CmdContext<'_>, name: &str) -> CmdResult<TaskRef> {
    task_manager(ctx)
        .await
        .get_task_ref_from_name(name)
        .await
        .map_err(|_| CmdError::usage(format!("Task '{}' nicht gefunden", name)))
}

fn not_found(input: &str) -> CmdError {
    CmdError::usage(format!("Service '{}' nicht gefunden", input))
}

fn row(label: &str, value: impl Display) {
    let line = format!("  {:<10} {}", label, value);
    log_info!("{}", line);
}

fn time(value: Option<impl Display>) -> String {
    value.map(|v| v.to_string()).unwrap_or_else(|| "-".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::CommandRegistry;

    fn registry() -> CommandRegistry {
        let mut r = CommandRegistry::new();
        r.register(CmdService);
        r
    }

    #[test]
    fn completion() {
        let r = registry();
        assert_eq!(r.complete("service "), vec!["list", "info", "start", "stop", "restart"]);
        assert_eq!(r.complete("service st"), vec!["start", "stop"]);
        assert_eq!(r.complete("service stop "), vec!["all", "task"]);
        assert_eq!(r.complete("service list --o"), vec!["--online"]);
        assert!(r.complete("service info ").is_empty());
    }

    #[test]
    fn start_args() {
        assert_eq!(parse_start_args(&["Lobby"]).unwrap(), ("Lobby", 1));
        assert_eq!(parse_start_args(&["Lobby", "3"]).unwrap(), ("Lobby", 3));
        assert!(parse_start_args(&[]).is_err());
        assert!(parse_start_args(&["Lobby", "0"]).is_err());
        assert!(parse_start_args(&["Lobby", "21"]).is_err());
        assert!(parse_start_args(&["Lobby", "x"]).is_err());
        assert!(parse_start_args(&["a", "1", "2"]).is_err());
    }

    #[test]
    fn time_format() {
        assert_eq!(time(None::<String>), "-");
        assert_eq!(time(Some(5)), "5");
    }
}