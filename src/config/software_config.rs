use bx::network::url::Url;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use strum::IntoEnumIterator;
use tokio::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::config::cloud_config::CloudConfig;
use crate::types::{SoftwareLink, SoftwareType};
use crate::utils::error::*;
use crate::utils::utils::{Web, WebDownloadResult, Zip};
use crate::{error, log_info, log_warning};

#[derive(Debug)]
pub struct SoftwareConfig {
    system_config: Arc<CloudConfig>,
    software: HashMap<SoftwareLink, Software>,
}

impl SoftwareConfig {
    /// load the Software from a CloudConfig and return a SoftwareConfig Obj.
    pub fn load(system_config: Arc<CloudConfig>) -> SoftwareConfig {
        let software_path = system_config
            .get_cloud_path()
            .get_system_folder()
            .get_software_config_path();

        let mut software = HashMap::new();

        for software_type in SoftwareType::iter() {
            let type_path = software_path.join(software_type.to_string());

            if !type_path.is_dir() {
                continue;
            }

            let name_entries = match fs::read_dir(&type_path) {
                Ok(e) => e,
                Err(e) => {
                    log_warning!("Cannot read dir {}: {}", type_path.display(), e);
                    continue;
                }
            };

            for name_entry in name_entries.flatten() {
                let name_path = name_entry.path();
                if !name_path.is_dir() {
                    continue;
                }

                let version_entries = match fs::read_dir(&name_path) {
                    Ok(e) => e,
                    Err(e) => {
                        log_warning!("Cannot read dir {}: {}", name_path.display(), e);
                        continue;
                    }
                };

                for version_entry in version_entries.flatten() {
                    let version_path = version_entry.path().join("software.json");
                    if version_path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }

                    Self::load_file(&version_path, &mut software);
                }
            }
        }

        SoftwareConfig {
            system_config,
            software,
        }
    }

    fn load_file(path: &PathBuf, map: &mut HashMap<SoftwareLink, Software>) {
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                log_warning!(2, "Failed to read {}: {}", path.display(), e);
                return;
            }
        };

        match serde_json::from_str::<Software>(&content) {
            Ok(s) => {
                let link = s.create_link();
                map.insert(link, s);
            }
            Err(e) => log_warning!(2, "Failed to parse {}: {}", path.display(), e),
        }
    }

    #[deprecated]
    pub fn get() -> SoftwareConfig {
        Self::load(Arc::new(CloudConfig::get()))
    }

    #[deprecated]
    pub fn find_software(link: &SoftwareLink) -> Option<Software> {
        Self::load(Arc::new(CloudConfig::get()))
            .software
            .get(link)
            .cloned()
    }

    /// return all Software
    pub fn get_all(&self) -> &HashMap<SoftwareLink, Software> {
        &self.software
    }

    // Orchestrator — ruft alles in der richtigen Reihenfolge auf
    pub async fn check_and_get(
        system_config: Arc<CloudConfig>,
        url: &String,
    ) -> CloudResult<SoftwareConfig> {
        let software_path = CloudConfig::get()
            .get_cloud_path()
            .get_system_folder()
            .get_software_config_path();

        let needs_install = !software_path.exists()
            || SoftwareType::iter()
                .any(|software_type| !software_path.join(software_type.to_string()).exists());

        if needs_install {
            SoftwareConfig::install_configs(&system_config, url).await?;
        }

        let software_config = SoftwareConfig::load(system_config);

        for software in software_config.software.values() {
            software_config.install_server_file(software, false).await?;
            software_config.install_system_plugin(software, true).await?;
            software_config.install_libs(software, false).await?;
        }

        Ok(software_config)
    }

    pub async fn install_configs(
        system_config: &Arc<CloudConfig>,
        start_url: &String,
    ) -> CloudResult<()> {
        let base_dir = system_config
            .get_cloud_path()
            .get_system_folder()
            .get_software_config_path();

        for software_type in SoftwareType::iter() {
            let type_path = base_dir.join(software_type.to_string());
            if let Err(e) = fs::create_dir_all(&type_path) {
                return Err(error!(CantCreateSoftwareConfigPath, e));
            }
        }

        let index_url = format!("{}config/software/index.json", start_url);
        let index_content = match reqwest::get(&index_url).await {
            Ok(res) => match res.text().await {
                Ok(text) => text,
                Err(e) => return Err(error!(CantFetchSoftwareIndex, e)),
            },
            Err(e) => return Err(error!(CantFetchSoftwareIndex, e)),
        };

        let files: Vec<String> = match serde_json::from_str(&index_content) {
            Ok(f) => f,
            Err(e) => return Err(error!(CantParseSoftwareIndex, e)),
        };

        for file in &files {
            let url = format!("{}config/software/{}", start_url, file);
            let path = base_dir.join(file);

            let mut folder_path = base_dir.join(file);
            folder_path.pop();

            fs::create_dir_all(folder_path).map_err(|e| error!(CantCreateSoftwareConfigPath, e))?;

            match Web::download_file(url.as_str(), &path, false).await {
                WebDownloadResult::Downloaded => {
                    log_info!(5, "Successfully downloaded software config: {}", file)
                }
                WebDownloadResult::Error(e) => {
                    log_warning!(3, "Cant download Software Config: {} Error: {}", file, e)
                }
                WebDownloadResult::Skipped => (),
            }
        }

        Ok(())
    }

    pub async fn install_server_file_all(&self, overwrite: bool) -> CloudResult<()> {
        for software in self.software.values() {
            self.install_server_file(&software, overwrite).await?
        }

        Ok(())
    }

    /// install/download the Jar/exe/binary in the Software Path
    pub async fn install_server_file(&self, software: &Software, overwrite: bool) -> CloudResult<()> {
        let server_path = self.get_software_server_path(&software.create_link());
        fs::create_dir_all(&server_path).map_err(|e| error!(CantCreateSoftwareConfigPath, e))?;

        let software_file_url = software.get_software_file().get_url();
        let jar_path = match Url::extract_extension_from_url(&software_file_url) {
            Some(ext) => server_path.join(format!("{}.{}", software.get_name(), ext)),
            None => server_path.join(software.get_name()),
        };

        match Web::download_file(&software_file_url, &jar_path, overwrite).await {
            WebDownloadResult::Downloaded => log_info!(
                5,
                "Downloaded {}-{}",
                software.get_name(),
                software.get_version()
            ),
            WebDownloadResult::Error(e) => log_warning!(
                "Failed to download {}-{}: {}",
                software.get_name(),
                software.get_version(),
                e
            ),
            WebDownloadResult::Skipped => (),
        }

        Ok(())
    }

    pub async fn install_system_plugin_all(&self, overwrite: bool) -> CloudResult<()> {
        for software in self.software.values() {
            self.install_system_plugin(&software, overwrite).await?
        }

        Ok(())
    }

    /// install/download the Plugin in the Software Path
    pub async fn install_system_plugin(&self, software: &Software, overwrite: bool) -> CloudResult<()> {
        let plugin = software.get_system_plugin();
        if plugin.is_local() {
            return Ok(());
        }

        let mut plugin_path = self.get_software_plugin_path(&software.create_link());
        fs::create_dir_all(&plugin_path).map_err(|e| error!(CantCreateSoftwareConfigPath, e))?;

        plugin_path.push(plugin.get_file_name());

        match Web::download_file(plugin.get_download(), &plugin_path, overwrite).await {
            WebDownloadResult::Downloaded => log_info!(
                5,
                "Downloaded plugin for {}-{}",
                software.get_name(),
                software.get_version()
            ),
            WebDownloadResult::Error(e) => log_warning!(
                "Failed to download plugin for {}-{}: {}",
                software.get_name(),
                software.get_version(),
                e
            ),
            WebDownloadResult::Skipped => (),
        }

        Ok(())
    }

    pub async fn install_libs_all(&self, overwrite: bool) -> CloudResult<()> {
        for software in self.software.values() {
            self.install_libs(&software, overwrite).await?
        }

        Ok(())
    }

    /// install/download the Lib/dependency in the Software Path
    pub async fn install_libs(&self, software: &Software, overwrite: bool) -> CloudResult<()> {
        let mut intern_overwrite = overwrite;
        let lib_path = self.get_software_lib_path(&software.create_link());
        fs::create_dir_all(&lib_path).map_err(|e| error!(CantCreateSoftwareConfigPath, e))?;

        for (url_str, lib_file) in software.get_software_lib() {
            let mut full_path = PathBuf::new();
            if url_str.ends_with(".zip") {
                intern_overwrite = true;
                let url_file_name = match Url::extract_filename_from_url(url_str) {
                    Some(file) => file,
                    None => {
                        log_warning!("No file name found in Url: {}", url_str);
                        continue;
                    }
                };

                full_path = lib_path.join(url_file_name);
            } else {
                full_path = lib_path.join(lib_file);
            }

            match Web::download_file(url_str, &full_path, intern_overwrite).await {
                WebDownloadResult::Downloaded => {
                    if url_str.ends_with(".zip") {
                        match Zip::extract(&full_path, &lib_path, overwrite) {
                            Ok(_) => {
                                if overwrite {
                                    log_info!("Zip archive {} successfully extracted!", url_str);
                                }
                            }
                            Err(e) => {
                                log_warning!("Cant extract Zip archive {} to {:?} Error: {:?}", url_str, &lib_path, e);
                            }
                        }

                        if fs::remove_file(&full_path).is_err() {
                            log_warning!("Cant remove the Zip archive in {:?}", &full_path);
                        };
                    } else {
                        log_info!(5, "Downloaded lib {} to {:?}", url_str, full_path);
                    }
                    continue
                }
                WebDownloadResult::Error(e) => {
                    log_warning!("Failed to download lib {}: {}", url_str, e);
                    continue
                }
                WebDownloadResult::Skipped => {
                    log_info!(9, "Skipped {}", url_str);
                    continue
                },
            }
        }

        Ok(())
    }

    pub fn get_software_folder_path(&self, link: &SoftwareLink) -> PathBuf {
        self.system_config
            .get_cloud_path()
            .get_system_folder()
            .get_software_config_path()
            .join(link.get_software_type().to_string())
            .join(link.get_name())
            .join(link.get_version())
    }

    // todo: change fn name to ..... better
    pub fn get_software_file_path(&self, software: &Software) -> PathBuf {
        let software_files_path = CloudConfig::get()
            .get_cloud_path()
            .get_system_folder()
            .get_software_files_folder_path();

        match Url::extract_extension_from_url(&software.get_software_file().get_url()) {
            Some(ext) => software_files_path.join(format!("{}.{}", software.get_name(), ext)),
            None => software_files_path.join(software.get_name()),
        }
    }

    pub fn get_software_server_path(&self, link: &SoftwareLink) -> PathBuf {
        self.get_software_folder_path(link)
    }

    pub fn get_software_plugin_path(&self, link: &SoftwareLink) -> PathBuf {
        self.get_software_folder_path(link).join("plugin")
    }

    pub fn get_software_lib_path(&self, link: &SoftwareLink) -> PathBuf {
        self.get_software_folder_path(link).join("lib")
    }

    pub fn get_software(&self, link: &SoftwareLink) -> CloudResult<&Software> {
        self.software.get(link).ok_or(error!(CantFindSoftware))
    }

    /*
    pub fn get_software_lib_path(&self, software: &Software) -> HashMap<String, PathBuf> {
        let software_lib_path = self.system_config
            .get_cloud_path()
            .get_system_folder()
            .get_software_lib_folder_path();

        software.software_lib
            .iter()
            .map(|(url_str, path_str)| {
                let path = software_lib_path
                    .join(self.get_name())
                    .join(path_str);
                (url_str.clone(), path)
            })
            .collect()
    }*/
}

// -----------------------------------------------------------
// SoftwareName — entspricht direkt einer .json Datei
// -----------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Software {
    name: String,
    typ: SoftwareType,
    version: String,

    software_file: SoftwareFile,
    environment: Environment,
    max_ram: u32,
    ip_path: String,
    port_path: String,
    system_plugin: SystemPlugin,
    software_lib: HashMap<String, String>,
}

impl Software {
    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn get_typ(&self) -> &SoftwareType {
        &self.typ
    }

    pub fn get_version(&self) -> &str {
        &self.version
    }

    pub fn get_software_file(&self) -> SoftwareFile {
        self.software_file.clone()
    }

    pub fn get_environment(&self) -> Environment {
        self.environment.clone()
    }

    pub fn get_max_ram(&self) -> u32 {
        self.max_ram
    }

    pub fn get_ip_path(&self) -> String {
        self.ip_path.clone()
    }

    pub fn get_port_path(&self) -> String {
        self.port_path.clone()
    }

    pub fn get_system_plugin(&self) -> SystemPlugin {
        self.system_plugin.clone()
    }

    pub fn create_link(&self) -> SoftwareLink {
        SoftwareLink::new(self.typ.clone(), self.name.clone(), self.version.clone())
    }

    pub fn get_software_lib(&self) -> &HashMap<String, String> {
        &self.software_lib
    }
}

// -----------------------------------------------------------
// Hilfstrukturen (unverändert)
// -----------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Environment {
    command: String,
    process_args: Vec<String>,
}

impl Environment {
    pub fn get_command(&self) -> String {
        self.command.clone()
    }
    pub fn get_process_args(&self) -> Vec<String> {
        self.process_args.clone()
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct SoftwareFile {
    url: String,
    file_name: String,
    auto_update: bool,
}

impl SoftwareFile {
    pub fn get_url(&self) -> String {
        self.url.clone()
    }
    pub fn get_file_name(&self) -> String {
        self.file_name.clone()
    }
    pub fn is_auto_update(&self) -> bool {
        self.auto_update
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct SystemPlugin {
    local: bool,
    download: String,
    file_name: String,
    path: String,
}

impl SystemPlugin {
    pub fn is_local(&self) -> bool {
        self.local
    }

    pub fn get_download(&self) -> &str {
        &self.download
    }

    pub fn get_file_name(&self) -> &str {
        &self.file_name
    }

    pub fn get_path(&self) -> &str {
        &self.path
    }
}

pub struct SoftwareConfigRef(Arc<RwLock<SoftwareConfig>>);

impl SoftwareConfigRef {
    pub fn new(software_config: SoftwareConfig) -> SoftwareConfigRef {
        SoftwareConfigRef(Arc::new(RwLock::new(software_config)))
    }

    pub async fn read(&self) -> RwLockReadGuard<'_, SoftwareConfig> {
        self.0.read().await
    }

    pub async fn write(&self) -> RwLockWriteGuard<'_, SoftwareConfig> {
        self.0.write().await
    }

    pub async fn get_software(&self, link: &SoftwareLink) -> CloudResult<Software> {
        let config = self.0.read().await;
        config.get_software(link).cloned()
    }

    pub async fn get_all(&self) -> HashMap<SoftwareLink, Software> {
        let config = self.0.read().await;
        config.get_all().clone()
    }
}

impl Clone for SoftwareConfigRef {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
