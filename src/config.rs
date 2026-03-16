use config::{Config, ConfigError, Environment, File};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoxIMConfig {
    #[serde(default)]
    pub enabled: bool,
    
    // Connection config
    pub platform_url: String,
    pub username: String,
    pub password: String,
    
    // WebSocket config
    #[serde(default)]
    pub ws_url: String,
    
    // HTTP config
    #[serde(default = "default_timeout")]
    pub timeout: f64,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    
    // WebSocket config
    #[serde(default = "default_reconnect_interval")]
    pub reconnect_interval: f64,
    #[serde(default = "default_max_reconnect_attempts")]
    pub max_reconnect_attempts: u32,
    #[serde(default = "default_auto_reconnect")]
    pub auto_reconnect: bool,
    #[serde(default = "default_heartbeat_interval")]
    pub heartbeat_interval: f64,
    
    #[serde(default)]
    pub debug: bool,
    #[serde(default = "default_log_level")]
    pub log_level: String,
    
    #[serde(flatten)]
    pub extra: std::collections::HashMap<String, String>,
}

fn default_timeout() -> f64 { 30.0 }
fn default_max_retries() -> u32 { 3 }
fn default_reconnect_interval() -> f64 { 5.0 }
fn default_max_reconnect_attempts() -> u32 { 5 }
fn default_auto_reconnect() -> bool { true }
fn default_heartbeat_interval() -> f64 { 30.0 }
fn default_log_level() -> String { "INFO".to_string() }

impl BoxIMConfig {
    pub fn api_base_url(&self) -> String {
        format!("{}/api", self.platform_url.trim_end_matches('/'))
    }

    pub fn ws_base_url(&self) -> String {
        if !self.ws_url.is_empty() {
            return self.ws_url.clone();
        }
        
        let platform_url = self.platform_url.trim_end_matches('/');
        let ws_base = platform_url
            .replace("http://", "ws://")
            .replace("https://", "wss://");
        format!("{}/ws", ws_base)
    }
}

pub struct ConfigLoader;

impl ConfigLoader {
    pub fn load() -> Result<BoxIMConfig, ConfigError> {
        let env_prefix = "BOXIM";
        
        let config_builder = Config::builder()
            // Default values
            .set_default("timeout", 30.0)?
            .set_default("max_retries", 3)?
            .set_default("reconnect_interval", 5.0)?
            .set_default("max_reconnect_attempts", 5)?
            .set_default("auto_reconnect", true)?
            .set_default("heartbeat_interval", 30.0)?
            .set_default("log_level", "INFO")?
            .set_default("debug", false)?;

        // Check for config files
        let config_files = vec![
            "boxim_config.yaml",
            "boxim_config.yml",
            "boxim_config.json",
            "config/boxim.yaml",
            "config/boxim.json",
        ];

        let mut builder = config_builder;
        for file in config_files {
            if Path::new(file).exists() {
                builder = builder.add_source(File::with_name(file));
                break;
            }
        }

        // Environment variables
        builder = builder.add_source(Environment::with_prefix(env_prefix));

        builder.build()?.try_deserialize()
    }
}
