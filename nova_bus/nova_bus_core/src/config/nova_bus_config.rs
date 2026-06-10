// =============================================================================
// nova_bus_core/src/config/nova_bus_config.rs
// =============================================================================

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::error::{NovaBusError, Result};
use crate::config::zone_config::ZoneConfig;
use crate::config::permission_config::PermissionMap;

/// Top-level NovaBus configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NovaBusConfig {
    pub nova_bus: NovaBusSettings,

    #[serde(default)]
    pub zones: HashMap<String, ZoneConfig>,

    #[serde(default)]
    pub permissions: HashMap<String, PermissionMap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NovaBusSettings {
    /// Project name for iceoryx2 service namespacing.
    /// Priority order:
    ///   1. --nova-bus-project CLI arg  (set via NOVA_BUS_PROJECT_NAME env before parsing)
    ///   2. This field in JSON
    ///   3. "default" fallback
    #[serde(default)]
    pub project_name: Option<String>,

    #[serde(default = "default_version")]
    pub version: String,

    #[serde(default = "default_log_path")]
    pub log_path: String,

    #[serde(default = "default_log_level")]
    pub log_level: String,

    #[serde(default = "default_true")]
    pub metrics_enabled: bool,

    #[serde(default = "default_metrics_interval")]
    pub metrics_interval_ms: u64,
}

impl NovaBusSettings {
    /// Resolve project name with full priority chain:
    ///   1. NOVA_BUS_PROJECT_NAME env var
    ///   2. project_name field in JSON
    ///   3. "default"
    pub fn resolved_project_name(&self) -> String {
        std::env::var("NOVA_BUS_PROJECT_NAME")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| self.project_name.clone())
            .unwrap_or_else(|| "default".to_string())
    }
}

fn default_version()          -> String  { "1.0.0".to_string() }
fn default_log_path()         -> String  { "./logs/novabus/zones.log".to_string() }
fn default_log_level()        -> String  { "info".to_string() }
fn default_true()             -> bool    { true }
fn default_metrics_interval() -> u64     { 1000 }

impl NovaBusConfig {
    /// Load from an inline JSON string (passed by NovaSupervisor at boot).
    pub fn from_json_str(s: &str) -> Result<Self> {
        serde_json::from_str(s).map_err(|e| NovaBusError::ConfigParseError {
            reason: e.to_string(),
        })
    }

    /// Load from a JSON file path (used by CLI and standalone testing).
    pub fn from_file(path: &str) -> Result<Self> {
        let content = std::fs::read_to_string(path).map_err(|e| {
            NovaBusError::ConfigParseError {
                reason: format!("cannot read '{}': {}", path, e),
            }
        })?;
        Self::from_json_str(&content)
    }
}