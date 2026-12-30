use crate::engine::app_data_dir;
use crate::server::BridgeConfig;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedConfig {
    pub host: String,
    pub port: u16,
    pub opencode_bin: String,
    pub default_model: String,
    pub attach_url: String,
    pub workdir: String,
    pub timeout_secs: u64,
    pub api_key: String,
    pub auto_start_server: bool,
    pub warm_daemon: bool,
    pub dark_mode: bool,
}

impl Default for PersistedConfig {
    fn default() -> Self {
        let def = BridgeConfig::default();
        Self {
            host: def.host,
            port: def.port,
            opencode_bin: def.opencode_bin,
            default_model: def.default_model,
            attach_url: String::new(),
            workdir: def.workdir.to_string_lossy().to_string(),
            timeout_secs: def.timeout_secs,
            api_key: String::new(),
            auto_start_server: true,
            warm_daemon: true,
            dark_mode: false,
        }
    }
}

pub fn config_file_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn load_persisted_config() -> PersistedConfig {
    let path = config_file_path();
    let Ok(text) = fs::read_to_string(&path) else {
        return PersistedConfig::default();
    };
    serde_json::from_str::<PersistedConfig>(&text).unwrap_or_default()
}

pub fn save_persisted_config(cfg: &PersistedConfig) {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(pretty) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, pretty);
    }
}
