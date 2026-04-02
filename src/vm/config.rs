//! Configuration for the VM service layer.
//!
//! Environment variables:
//! - `VM_SERVICES_ENABLED` — enable/disable the VM service system (default: false)
//! - `VM_SERVICES_DOMAIN` — base domain for service routing (default: services.verso.fr)
//! - `VM_SERVICES_PORT_RANGE_START` — start of port range for service containers (default: 9000)
//! - `VM_SERVICES_PORT_RANGE_END` — end of port range (default: 9100)
//! - `VM_SERVICES_ROUTER_PORT` — port the reverse-proxy router listens on (default: 8080)
//! - `VM_SERVICES_MAX_SERVICES` — maximum number of concurrent services (default: 20)
//! - `VM_SERVICES_HEALTH_INTERVAL_SECS` — seconds between health checks (default: 30)
//! - `VM_SERVICES_DEFAULT_MEMORY_MB` — default memory limit per service container (default: 512)
//! - `VM_SERVICES_DEFAULT_CPU_SHARES` — default CPU shares per service (default: 512)
//! - `VM_SERVICES_NETWORK` — Docker network for inter-service communication (default: ironclaw-services)
//! - `VM_SERVICES_CATALOG_DIR` — directory containing service definition TOML files

use std::path::PathBuf;

use crate::config::helpers::optional_env;
use crate::error::ConfigError;
use crate::settings::Settings;

/// Default base domain for service routing.
pub const DEFAULT_DOMAIN: &str = "services.verso.fr";

/// Default port the reverse-proxy router listens on.
pub const DEFAULT_ROUTER_PORT: u16 = 8080;

/// Default port range for service containers.
pub const DEFAULT_PORT_RANGE_START: u16 = 9000;
pub const DEFAULT_PORT_RANGE_END: u16 = 9100;

/// Default maximum concurrent services.
pub const DEFAULT_MAX_SERVICES: usize = 20;

/// Default health-check interval in seconds.
pub const DEFAULT_HEALTH_INTERVAL_SECS: u64 = 30;

/// Default memory limit per service container in MB.
pub const DEFAULT_MEMORY_MB: u64 = 512;

/// Default CPU shares per service container.
pub const DEFAULT_CPU_SHARES: u32 = 512;

/// Default Docker network name.
pub const DEFAULT_NETWORK: &str = "ironclaw-services";

/// Configuration for the VM service layer.
#[derive(Debug, Clone)]
pub struct VmServiceConfig {
    /// Whether the VM service system is enabled.
    pub enabled: bool,
    /// Base domain for service routing (e.g. `services.verso.fr`).
    /// Each service gets `<name>.services.verso.fr`.
    pub domain: String,
    /// Port the reverse-proxy router listens on.
    pub router_port: u16,
    /// Start of the port range allocated to service containers.
    pub port_range_start: u16,
    /// End of the port range allocated to service containers.
    pub port_range_end: u16,
    /// Maximum number of concurrent services.
    pub max_services: usize,
    /// Seconds between health checks.
    pub health_interval_secs: u64,
    /// Default memory limit per service container (MB).
    pub default_memory_mb: u64,
    /// Default CPU shares per service container.
    pub default_cpu_shares: u32,
    /// Docker network for inter-service communication.
    pub network: String,
    /// Directory containing service-definition TOML files.
    pub catalog_dir: Option<PathBuf>,
    /// Enable TLS termination at the router (requires cert + key).
    pub tls_cert: Option<PathBuf>,
    /// TLS private-key path.
    pub tls_key: Option<PathBuf>,
}

impl Default for VmServiceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            domain: DEFAULT_DOMAIN.to_string(),
            router_port: DEFAULT_ROUTER_PORT,
            port_range_start: DEFAULT_PORT_RANGE_START,
            port_range_end: DEFAULT_PORT_RANGE_END,
            max_services: DEFAULT_MAX_SERVICES,
            health_interval_secs: DEFAULT_HEALTH_INTERVAL_SECS,
            default_memory_mb: DEFAULT_MEMORY_MB,
            default_cpu_shares: DEFAULT_CPU_SHARES,
            network: DEFAULT_NETWORK.to_string(),
            catalog_dir: None,
            tls_cert: None,
            tls_key: None,
        }
    }
}

impl VmServiceConfig {
    /// Resolve from environment variables and settings.
    pub fn resolve(_settings: &Settings) -> Result<Self, ConfigError> {
        let enabled = optional_env("VM_SERVICES_ENABLED")?
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        let domain =
            optional_env("VM_SERVICES_DOMAIN")?.unwrap_or_else(|| DEFAULT_DOMAIN.to_string());

        let router_port = optional_env("VM_SERVICES_ROUTER_PORT")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_ROUTER_PORT);

        let port_range_start = optional_env("VM_SERVICES_PORT_RANGE_START")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_PORT_RANGE_START);

        let port_range_end = optional_env("VM_SERVICES_PORT_RANGE_END")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_PORT_RANGE_END);

        if port_range_start >= port_range_end {
            return Err(ConfigError::InvalidValue {
                key: "VM_SERVICES_PORT_RANGE".to_string(),
                message: format!(
                    "start ({port_range_start}) must be less than end ({port_range_end})"
                ),
            });
        }

        let max_services = optional_env("VM_SERVICES_MAX_SERVICES")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_MAX_SERVICES);

        let health_interval_secs = optional_env("VM_SERVICES_HEALTH_INTERVAL_SECS")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_HEALTH_INTERVAL_SECS);

        let default_memory_mb = optional_env("VM_SERVICES_DEFAULT_MEMORY_MB")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_MEMORY_MB);

        let default_cpu_shares = optional_env("VM_SERVICES_DEFAULT_CPU_SHARES")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_CPU_SHARES);

        let network =
            optional_env("VM_SERVICES_NETWORK")?.unwrap_or_else(|| DEFAULT_NETWORK.to_string());

        let catalog_dir = optional_env("VM_SERVICES_CATALOG_DIR")?.map(PathBuf::from);

        let tls_cert = optional_env("VM_SERVICES_TLS_CERT")?.map(PathBuf::from);
        let tls_key = optional_env("VM_SERVICES_TLS_KEY")?.map(PathBuf::from);

        Ok(Self {
            enabled,
            domain,
            router_port,
            port_range_start,
            port_range_end,
            max_services,
            health_interval_secs,
            default_memory_mb,
            default_cpu_shares,
            network,
            catalog_dir,
            tls_cert,
            tls_key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_values() {
        let cfg = VmServiceConfig::default();
        assert!(!cfg.enabled);
        assert_eq!(cfg.domain, "services.verso.fr");
        assert_eq!(cfg.router_port, 8080);
        assert_eq!(cfg.port_range_start, 9000);
        assert_eq!(cfg.port_range_end, 9100);
        assert_eq!(cfg.max_services, 20);
        assert_eq!(cfg.default_memory_mb, 512);
        assert_eq!(cfg.network, "ironclaw-services");
    }
}
