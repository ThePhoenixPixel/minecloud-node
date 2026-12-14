use bx::network::address::Address;
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Serialize;
use std::collections::HashMap;
use std::error::Error;
use std::fs::File;
use std::path::{Component, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};
use tokio::io::AsyncWriteExt;
use zip::ZipArchive;

use crate::cloud::Cloud;
use crate::utils::error::*;
use crate::{error, log_error};


pub struct Utils;

impl Utils {
    pub fn convert_to_json<T>(value: &T) -> Option<serde_json::Value>
    where
        T: ?Sized + Serialize,
    {
        let json_string = match serde_json::to_string_pretty(value) {
            Ok(json_string) => json_string,
            Err(e) => {
                log_error!("{}", e.to_string());
                return None;
            }
        };

        match serde_json::from_str(json_string.as_str()) {
            Ok(json) => Some(json),
            Err(e) => {
                log_error!("{}", e.to_string());
                None
            }
        }
    }

    pub fn replace_placeholders(
        strings: Vec<String>,
        replacements: &HashMap<&str, String>,
    ) -> Vec<String> {
        strings
            .into_iter()
            .map(|s| {
                let mut result = s.clone();
                for (placeholder, value) in replacements {
                    let placeholder_with_percent = format!("%{}%", placeholder);
                    result = result.replace(&placeholder_with_percent, value);
                }
                result
            })
            .collect()
    }

    pub fn get_path(s: &String) -> PathBuf {
        //check ob relativ '~'
        // or windows C:/..
        // linux zb /home or /opt
        let mut path = PathBuf::new();

        if s.find('~').is_some() {
            path.push(Cloud::get_working_path());
        }
        path.push(s.trim_matches('~'));
        path
    }

    pub fn get_datetime_now() -> String {
        let now: DateTime<Utc> = Utc::now();
        now.format("%Y-%m-%d %H:%M:%S").to_string()
    }

    /// Optional: Nur das Datum "YYYY-MM-DD"
    pub fn get_date_now() -> String {
        let now: DateTime<Utc> = Utc::now();
        now.format("%Y-%m-%d").to_string()
    }

    pub async fn wait_nano(nano: u128) {
        tokio::time::sleep(Duration::from_nanos(nano as u64)).await;
    }

    pub async fn wait_sec(sec: u64) {
        tokio::time::sleep(Duration::from_secs(sec)).await;
    }

    pub fn find_free_port(used_ports: &[u32], mut port: u32, host: &String) -> u32 {
        while used_ports.contains(&port) || !Address::is_port_available(&Address::new(host, &port))
        {
            port += 1;
        }
        port
    }

    pub fn copy_folder_contents(
        from: &PathBuf,
        to: &PathBuf,
        overwrite: bool,
    ) -> Result<(), Box<dyn Error>> {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let entry_path = entry.path();
            let target_path = to.join(entry_path.file_name().ok_or("Invalid file name")?);

            if entry_path.is_dir() {
                fs::create_dir_all(&target_path)?;
                Self::copy_folder_contents(&entry_path, &target_path, overwrite)?;
            } else {
                if !overwrite && target_path.exists() {
                    continue;
                }
                fs::copy(&entry_path, &target_path)?;
            }
        }
        Ok(())
    }
}

pub struct Web;

pub enum WebDownloadResult {
    Downloaded,
    Skipped,
    Error(CloudError),
}

impl Web {
    /// Downloads a file from an URL.
    ///
    /// Features:
    /// - Connection timeout
    /// - HTTP status validation
    /// - Streaming download
    /// - Automatic directory creation
    /// - Temporary file before replacement
    /// - Better error reporting
    pub async fn download_file(
        url: &str,
        file_path: &PathBuf,
        overwrite: bool,
    ) -> WebDownloadResult {

        // Check existing file
        if !overwrite && file_path.exists() {
            return WebDownloadResult::Skipped;
        }

        // Validate URL
        let parsed_url = match reqwest::Url::parse(url) {
            Ok(url) => url,
            Err(e) => {
                return WebDownloadResult::Error(
                    error!(DownloadFailed, format!("Invalid URL: {}", e))
                );
            }
        };

        if !matches!(parsed_url.scheme(), "http" | "https") {
            return WebDownloadResult::Error(
                error!(DownloadFailed, "Unsupported URL protocol")
            );
        }

        // Build HTTP client
        let client = match Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(15))
            .no_brotli()
            .no_gzip()
            .no_deflate()
            .no_zstd()
            .user_agent("MineCloud/1.0")
            .build()
        {
            Ok(client) => client,
            Err(e) => {
                return WebDownloadResult::Error(
                    error!(CantCreateDownloadClient, e.to_string())
                );
            }
        };

        // Send request
        let response = match client
            .get(parsed_url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send()
            .await
        {
            Ok(response) => response,
            Err(e) => {
                let reason = if e.is_timeout() {
                    "Connection timed out"
                } else if e.is_connect() {
                    "Could not connect to server"
                } else if e.is_request() {
                    "Invalid HTTP request"
                } else {
                    "Network error"
                };

                return WebDownloadResult::Error(
                    error!(
                        DownloadFailed,
                        format!("{}: {}", reason, e)
                    )
                );
            }
        };

        // Check HTTP status
        let response = match response.error_for_status() {
            Ok(response) => response,
            Err(e) => {
                return WebDownloadResult::Error(
                    error!(DownloadFailed, format!("HTTP error: {}", e))
                );
            }
        };

        // Create parent directory
        if let Some(parent) = file_path.parent() {
            if let Err(e) = tokio::fs::create_dir_all(parent).await {
                return WebDownloadResult::Error(
                    error!(CantWriteFile, format!("Directory error: {}", e))
                );
            }
        }

        // Generate temporary filename
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();

        let temp_path = file_path.with_file_name(
            format!(".download_{}_{}.part", std::process::id(), timestamp)
        );

        // Create temporary file
        let mut file = match tokio::fs::File::create(&temp_path).await {
            Ok(file) => file,
            Err(e) => {
                return WebDownloadResult::Error(
                    error!(CantWriteFile, format!("Cannot create temporary file: {}", e))
                );
            }
        };

        // Stream download
        let mut response = response;
        let mut downloaded: u64 = 0;

        loop {
            let chunk = match response.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(e) => {
                    let _ = tokio::fs::remove_file(&temp_path).await;

                    return WebDownloadResult::Error(
                        error!(DownloadFailed, format!(
                            "Download interrupted after {} bytes: {}",
                            downloaded, e
                        ))
                    );
                }
            };

            if let Err(e) = file.write_all(&chunk).await {
                let _ = tokio::fs::remove_file(&temp_path).await;

                return WebDownloadResult::Error(
                    error!(CantWriteFile, e.to_string())
                );
            }

            downloaded += chunk.len() as u64;
        }

        // Flush file
        if let Err(e) = file.flush().await {
            let _ = tokio::fs::remove_file(&temp_path).await;

            return WebDownloadResult::Error(
                error!(CantWriteFile, e.to_string())
            );
        }

        drop(file);

        // Check overwrite again
        if !overwrite && file_path.exists() {
            let _ = tokio::fs::remove_file(&temp_path).await;
            return WebDownloadResult::Skipped;
        }

        // Replace destination
        if overwrite && file_path.exists() {
            if let Err(e) = tokio::fs::remove_file(file_path).await {
                let _ = tokio::fs::remove_file(&temp_path).await;

                return WebDownloadResult::Error(
                    error!(CantWriteFile, format!("Cannot replace destination: {}", e))
                );
            }
        }

        if let Err(e) = tokio::fs::rename(&temp_path, file_path).await {
            let _ = tokio::fs::remove_file(&temp_path).await;

            return WebDownloadResult::Error(
                error!(CantWriteFile, format!("Cannot move downloaded file: {}", e))
            );
        }

        WebDownloadResult::Downloaded
    }
}

pub struct Zip;

impl Zip {
    /// Extract a ZIP archive safely into the given folder.
    pub fn extract(
        zip_file_path: &PathBuf,
        out_folder: &PathBuf,
        overwrite: bool,
    ) -> Result<(), Box<dyn Error>> {
        let file = File::open(zip_file_path)?;
        let mut archive = ZipArchive::new(file)?;

        fs::create_dir_all(out_folder)?;

        let root = out_folder.canonicalize()?;

        const MAX_FILES: usize = 10_000;
        const MAX_TOTAL_SIZE: u64 = 1024 * 1024 * 1024;

        if archive.len() > MAX_FILES {
            return Err("Too many files in ZIP archive".into());
        }

        let mut total_size = 0u64;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;

            if entry.unix_mode()
                .map(|mode| mode & 0o170000 == 0o120000)
                .unwrap_or(false)
            {
                return Err("Symbolic links are not allowed".into());
            }

            let name = entry.name().map_err(|e| e)?;
            let relative = PathBuf::from(name.as_ref());

            if relative.components().any(|component| {
                matches!(
                component,
                Component::ParentDir
                    | Component::RootDir
                    | Component::Prefix(_)
            )
            }) {
                return Err("Unsafe ZIP entry path".into());
            }

            let target = root.join(&relative);

            if !target.starts_with(&root) {
                return Err("ZIP path traversal detected".into());
            }

            if entry.is_dir() {
                fs::create_dir_all(&target)?;
                continue;
            }

            total_size = total_size
                .checked_add(entry.size())
                .ok_or("ZIP size overflow")?;

            if total_size > MAX_TOTAL_SIZE {
                return Err("ZIP archive exceeds size limit".into());
            }

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }

            // Skip existing files if overwrite is disabled.
            if !overwrite && target.exists() {
                continue;
            }

            let mut output = File::create(&target)?;
            io::copy(&mut entry, &mut output)?;
        }

        Ok(())
    }

}

