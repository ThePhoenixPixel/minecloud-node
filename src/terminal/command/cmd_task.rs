use async_trait::async_trait;

use crate::manager::TaskManagerRef;
use crate::terminal::{candidates, CmdContext, CmdError, CmdResult, Command};
use crate::types::{Installer, SoftwareLink, SoftwareType, Task, TaskRef, Template};
use crate::{log_info, log_warning};

pub struct CmdTask;

const SUBCOMMANDS: &[&str] = &["create", "delete", "list", "info", "setup", "reload"];
const ACTIONS: &[&str] = &["add", "set", "remove", "clear"];
const SET_ATTRIBUTES: &[&str] = &[
    "name",
    "split",
    "delete_on_stop",
    "static_service",
    "software",
    "max_ram",
    "start_port",
    "min_service_count",
    "installer",
];
const LIST_ATTRIBUTES: &[&str] = &["node", "group", "template"];
const INSTALLERS: &[&str] = &[
    "install_all",
    "install_all_desc",
    "install_random",
    "install_random_with_priority",
];

const USAGE: &str = "task list
task info <name>
task create <name> <proxy|backend> <software> [version]
task delete <name>
task setup <name> set <name|split|delete_on_stop|static_service|max_ram|start_port|min_service_count|installer> <wert>
task setup <name> set software <proxy|backend> <software> [version]
task setup <name> add <node|group> <name>
task setup <name> add template <prefix> <name> <priority>
task setup <name> remove <node|group> <name>
task setup <name> remove template <prefix> <name>
task setup <name> clear <node|group|template>
task reload";

#[async_trait]
impl Command for CmdTask {
    fn name(&self) -> &'static str {
        "task"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["tasks"]
    }

    fn description(&self) -> &'static str {
        "Tasks erstellen, anzeigen und bearbeiten"
    }

    fn usage(&self) -> &'static str {
        USAGE
    }

    async fn execute(&self, ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
        let Some((sub, rest)) = args.split_first() else {
            return Err(CmdError::usage(USAGE));
        };

        match sub.to_lowercase().as_str() {
            "create" => create(ctx, rest).await,
            "delete" => delete(ctx, rest).await,
            "list" => list(ctx).await,
            "info" => info(ctx, rest).await,
            "setup" => setup(ctx, rest).await,
            "reload" => reload(ctx).await,
            _ => Err(CmdError::usage(USAGE)),
        }
    }

    fn complete(&self, args: &[&str]) -> Vec<String> {
        match args {
            [] => candidates(SUBCOMMANDS, ""),
            [current] => candidates(SUBCOMMANDS, current),
            ["create", _, current] => candidates(&["proxy", "backend"], current),
            ["setup", _, current] => candidates(ACTIONS, current),
            ["setup", _, action, current] => match action.to_lowercase().as_str() {
                "set" => candidates(SET_ATTRIBUTES, current),
                "add" | "remove" | "clear" => candidates(LIST_ATTRIBUTES, current),
                _ => Vec::new(),
            },
            ["setup", _, action, attribute, current]
            if action.eq_ignore_ascii_case("set") && attribute.eq_ignore_ascii_case("installer") =>
                {
                    candidates(INSTALLERS, current)
                }
            ["setup", _, action, attribute, current]
            if action.eq_ignore_ascii_case("set")
                && attribute.eq_ignore_ascii_case("software") =>
                {
                    candidates(&["proxy", "backend"], current)
                }
            _ => Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Unterbefehle
// ---------------------------------------------------------------------------

async fn create(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let (name, typ, software, version) = match args {
        [name, typ, software] => (*name, *typ, *software, None),
        [name, typ, software, version] => (*name, *typ, *software, Some(*version)),
        _ => {
            return Err(CmdError::usage(
                "task create <name> <proxy|backend> <software> [version]",
            ));
        }
    };

    let link = resolve_software(ctx, parse_software_type(typ)?, software, version).await?;

    let task_manager = task_manager(ctx).await;
    let mut guard = task_manager.write().await;
    if guard.is_task_exists(name) {
        return Err(CmdError::usage(format!("Task '{}' existiert bereits", name)));
    }
    let task_ref = guard.create_task(name.to_string(), link).await?;
    drop(guard);

    log_info!("Task | {} | erfolgreich erstellt", task_ref.get_name().await);
    Ok(())
}

async fn delete(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let [name] = args else {
        return Err(CmdError::usage("task delete <name>"));
    };

    let task_manager = task_manager(ctx).await;
    let mut guard = task_manager.write().await;
    if !guard.is_task_exists(name) {
        return Err(not_found(name));
    }
    guard.delete(name);

    log_info!("Task | {} | erfolgreich gelöscht", name);
    Ok(())
}

async fn list(ctx: &CmdContext<'_>) -> CmdResult {
    let task_manager = task_manager(ctx).await;
    let tasks = task_manager.read().await.get_all_tasks();

    if tasks.is_empty() {
        log_info!("Keine Tasks vorhanden.");
        return Ok(());
    }

    let mut rows = Vec::new();
    for task_ref in &tasks {
        let task = task_ref.read().await;
        let software = task.get_software();
        let nodes = if task.get_nodes().is_empty() {
            "alle".to_string()
        } else {
            task.get_nodes().join(", ")
        };
        rows.push((
            task.get_name(),
            format!(
                "{}/{} {}",
                software.get_software_type(),
                software.get_name(),
                software.get_version()
            ),
            task.get_min_service_count(),
            task.is_static_service(),
            nodes,
        ));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));

    log_info!("Name | Software | Min Services | Static | Nodes");
    for (name, software, min_services, is_static, nodes) in rows {
        log_info!(
            "{} | {} | {} | {} | {}",
            name,
            software,
            min_services,
            is_static,
            nodes
        );
    }
    Ok(())
}

async fn info(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let [name] = args else {
        return Err(CmdError::usage("task info <name>"));
    };

    let task_manager = task_manager(ctx).await;
    let task_ref = find_task(&task_manager, name).await?;
    let task = task_ref.read().await;

    let json = serde_json::to_string_pretty(&*task)
        .map_err(|e| CmdError::usage(format!("Task kann nicht angezeigt werden: {}", e)))?;
    println!("{}", json);
    Ok(())
}

async fn reload(ctx: &CmdContext<'_>) -> CmdResult {
    let scheduler = ctx.cloud.read().await.get_scheduler().clone();
    scheduler.check_service().await;
    Ok(())
}

// ---------------------------------------------------------------------------
// task setup <name> <add|set|remove|clear> <attribut> [werte...]
// ---------------------------------------------------------------------------

async fn setup(ctx: &CmdContext<'_>, args: &[&str]) -> CmdResult {
    let [name, action, attribute, values @ ..] = args else {
        return Err(CmdError::usage(
            "task setup <name> <add|set|remove|clear> <attribut> [werte]",
        ));
    };
    let action = action.to_lowercase();
    let attribute = attribute.to_lowercase();

    let task_manager = task_manager(ctx).await;
    let task_ref = find_task(&task_manager, name).await?;

    // Mit einer Kopie arbeiten und am Ende speichern, update_task schreibt die Datei
    // und aktualisiert den TaskRef, den die Services benutzen.
    let mut task: Task = task_ref.read().await.clone();

    match action.as_str() {
        "add" => setup_add(&mut task, &attribute, values)?,
        "set" => setup_set(ctx, &mut task, &attribute, values).await?,
        "remove" => setup_remove(&mut task, &attribute, values)?,
        "clear" => setup_clear(&mut task, &attribute)?,
        _ => {
            return Err(CmdError::usage(
                "task setup <name> <add|set|remove|clear> <attribut> [werte]",
            ));
        }
    }

    // Umbenennen darf keinen anderen Task überschreiben
    let new_name = task.get_name();
    if new_name != *name && task_manager.read().await.is_task_exists(&new_name) {
        return Err(CmdError::usage(format!(
            "Task '{}' existiert bereits, Name nicht geändert",
            new_name
        )));
    }

    task_manager.write().await.update_task(name, task).await?;
    Ok(())
}

fn setup_add(task: &mut Task, attribute: &str, values: &[&str]) -> CmdResult {
    match attribute {
        "node" => {
            let [node] = values else {
                return Err(CmdError::usage("task setup <name> add node <name>"));
            };
            if task.get_nodes().iter().any(|n| n == node) {
                return Err(CmdError::usage(format!("Node '{}' ist schon eingetragen", node)));
            }
            task.add_node(node.to_string());
            log_info!("Node erfolgreich hinzugefügt");
        }
        "group" => {
            let [group] = values else {
                return Err(CmdError::usage("task setup <name> add group <name>"));
            };
            if task.get_group_names().iter().any(|g| g == group) {
                return Err(CmdError::usage(format!("Group '{}' ist schon eingetragen", group)));
            }
            task.add_group(group.to_string());
            log_info!("Group erfolgreich hinzugefügt");
        }
        "template" => {
            let [prefix, name, priority] = values else {
                return Err(CmdError::usage(
                    "task setup <name> add template <prefix> <name> <priority>",
                ));
            };
            let priority: u32 = priority
                .parse()
                .map_err(|_| CmdError::usage("Die Priority muss eine ganze Zahl sein"))?;
            if has_template(task, prefix, name) {
                return Err(CmdError::usage("Dieses Template ist schon eingetragen"));
            }

            let template = Template::new(prefix, name, priority, false);
            template.create();
            task.add_template(template);
            log_info!("Template erfolgreich hinzugefügt");
        }
        _ => return Err(unknown_attribute(attribute, LIST_ATTRIBUTES)),
    }
    Ok(())
}

async fn setup_set(
    ctx: &CmdContext<'_>,
    task: &mut Task,
    attribute: &str,
    values: &[&str],
) -> CmdResult {
    if attribute == "software" {
        let (typ, software, version) = match values {
            [typ, software] => (*typ, *software, None),
            [typ, software, version] => (*typ, *software, Some(*version)),
            _ => {
                return Err(CmdError::usage(
                    "task setup <name> set software <proxy|backend> <software> [version]",
                ));
            }
        };
        let link = resolve_software(ctx, parse_software_type(typ)?, software, version).await?;
        task.set_software(link);
        log_info!("Software erfolgreich gesetzt");
        return Ok(());
    }

    let [value] = values else {
        return Err(CmdError::usage(format!(
            "task setup <name> set {} <wert>",
            attribute
        )));
    };

    match attribute {
        "name" => task.set_name(value.to_string()),
        "split" => {
            let mut chars = value.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => task.set_split(c),
                _ => return Err(CmdError::usage("Bitte gib als Split genau ein Zeichen an")),
            }
        }
        "delete_on_stop" => task.set_delete_on_stop(parse_bool(value)?),
        "static_service" => task.set_static_service(parse_bool(value)?),
        "max_ram" => task.set_max_ram(parse_number(value, "eine ganze Zahl (MB)")?),
        "start_port" => {
            let port: u16 = parse_number(value, "eine Zahl zwischen 0 und 65535")?;
            task.set_start_port(port as u32);
        }
        "min_service_count" => task.set_min_service_count(parse_number(value, "eine ganze Zahl")?),
        "installer" => task.set_installer(parse_installer(value)?),
        _ => return Err(unknown_attribute(attribute, SET_ATTRIBUTES)),
    }

    log_info!("{} wurde geändert", attribute);
    Ok(())
}

fn setup_remove(task: &mut Task, attribute: &str, values: &[&str]) -> CmdResult {
    match attribute {
        "node" => {
            let [node] = values else {
                return Err(CmdError::usage("task setup <name> remove node <name>"));
            };
            if !task.get_nodes().iter().any(|n| n == node) {
                return Err(CmdError::usage(format!("Node '{}' ist nicht eingetragen", node)));
            }
            task.remove_node(&node.to_string());
            log_info!("Node erfolgreich entfernt");
        }
        "group" => {
            let [group] = values else {
                return Err(CmdError::usage("task setup <name> remove group <name>"));
            };
            if !task.get_group_names().iter().any(|g| g == group) {
                return Err(CmdError::usage(format!("Group '{}' ist nicht eingetragen", group)));
            }
            task.remove_group(&group.to_string());
            log_info!("Group erfolgreich entfernt");
        }
        "template" => {
            let [prefix, name] = values else {
                return Err(CmdError::usage(
                    "task setup <name> remove template <prefix> <name>",
                ));
            };
            if !has_template(task, prefix, name) {
                return Err(CmdError::usage("Dieses Template ist nicht eingetragen"));
            }
            task.remove_template(&Template::new(prefix, name, 1, false));
            log_info!("Template erfolgreich entfernt");
        }
        _ => return Err(unknown_attribute(attribute, LIST_ATTRIBUTES)),
    }
    Ok(())
}

fn setup_clear(task: &mut Task, attribute: &str) -> CmdResult {
    match attribute {
        "node" => {
            task.set_nodes(Vec::new());
            log_info!("Alle Nodes erfolgreich entfernt");
        }
        "group" => {
            task.clear_groups();
            log_info!("Alle Groups erfolgreich entfernt");
        }
        "template" => {
            task.clear_templates();
            log_warning!("Alle Templates entfernt");
        }
        _ => return Err(unknown_attribute(attribute, LIST_ATTRIBUTES)),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Hilfsfunktionen
// ---------------------------------------------------------------------------

async fn task_manager(ctx: &CmdContext<'_>) -> TaskManagerRef {
    ctx.cloud.read().await.get_task_manager()
}

async fn find_task(task_manager: &TaskManagerRef, name: &str) -> CmdResult<TaskRef> {
    task_manager
        .read()
        .await
        .get_from_name(name)
        .map_err(|_| not_found(name))
}

fn not_found(name: &str) -> CmdError {
    CmdError::usage(format!("Task '{}' nicht gefunden", name))
}

fn unknown_attribute(attribute: &str, options: &[&str]) -> CmdError {
    CmdError::usage(format!(
        "Unbekanntes Attribut '{}'. Möglich: {}",
        attribute,
        options.join(", ")
    ))
}

fn has_template(task: &Task, prefix: &str, name: &str) -> bool {
    task.get_templates()
        .iter()
        .any(|t| t.get_prefix().as_str() == prefix && t.get_name().as_str() == name)
}

fn parse_bool(value: &str) -> CmdResult<bool> {
    value
        .parse()
        .map_err(|_| CmdError::usage("Bitte gib 'true' oder 'false' an"))
}

fn parse_number<T: std::str::FromStr>(value: &str, expected: &str) -> CmdResult<T> {
    value
        .parse()
        .map_err(|_| CmdError::usage(format!("Bitte gib {} an", expected)))
}

fn parse_software_type(value: &str) -> CmdResult<SoftwareType> {
    match value.to_lowercase().as_str() {
        "proxy" => Ok(SoftwareType::Proxy),
        "backend" => Ok(SoftwareType::Backend),
        _ => Err(CmdError::usage("Der Software-Typ muss 'proxy' oder 'backend' sein")),
    }
}

fn parse_installer(value: &str) -> CmdResult<Installer> {
    match value.to_lowercase().as_str() {
        "install_all" => Ok(Installer::InstallAll),
        "install_all_desc" => Ok(Installer::InstallAllDesc),
        "install_random" => Ok(Installer::InstallRandom),
        "install_random_with_priority" => Ok(Installer::InstallRandomWithPriority),
        _ => Err(CmdError::usage(format!(
            "Ungültiger Installer. Möglich: {}",
            INSTALLERS.join(", ")
        ))),
    }
}

/// Sucht die Software in der SoftwareConfig. Ohne Version muss sie eindeutig sein.
async fn resolve_software(
    ctx: &CmdContext<'_>,
    typ: SoftwareType,
    name: &str,
    version: Option<&str>,
) -> CmdResult<SoftwareLink> {
    let software_config = ctx.cloud.read().await.get_software_config();
    let config = software_config.read().await;

    let mut matches: Vec<&SoftwareLink> = config
        .get_all()
        .keys()
        .filter(|link| {
            link.get_software_type() == &typ
                && link.get_name().eq_ignore_ascii_case(name)
                && version.map_or(true, |v| link.get_version() == v)
        })
        .collect();
    matches.sort_by(|a, b| a.get_version().cmp(b.get_version()));

    match matches.as_slice() {
        [link] => Ok((*link).clone()),
        [] => Err(CmdError::usage(format!(
            "Software '{}' ({}) nicht gefunden{}",
            name,
            typ,
            version.map(|v| format!(" in Version {}", v)).unwrap_or_default()
        ))),
        many => {
            let versions: Vec<&str> = many.iter().map(|l| l.get_version()).collect();
            Err(CmdError::usage(format!(
                "Mehrere Versionen von '{}' vorhanden, bitte Version angeben: {}",
                name,
                versions.join(", ")
            )))
        }
    }
}