//! VM service definitions and instance types.
//!
//! A **service spec** describes what to deploy (image, ports, env, volumes).
//! A **service instance** is a running (or stopped) realization of a spec,
//! tracked by the [`VmServiceManager`](super::manager::VmServiceManager).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ── Service specification ───────────────────────────────────────

/// Describes a deployable service: image, resources, ports, env.
///
/// Specs are loaded from the catalog (TOML files or embedded definitions)
/// and used by the manager to create container instances.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceSpec {
    /// Unique machine-readable name (used as subdomain: `<name>.services.verso.fr`).
    pub name: String,
    /// Human-readable display name.
    pub display_name: String,
    /// Short description.
    pub description: String,
    /// Docker image (e.g. `nginx:alpine`, `postgres:16`).
    pub image: String,
    /// Container port the service listens on.
    pub container_port: u16,
    /// Optional protocol hint (`http`, `tcp`, `grpc`). Defaults to `http`.
    #[serde(default = "default_protocol")]
    pub protocol: ServiceProtocol,
    /// Environment variables injected into the container.
    #[serde(default)]
    pub env: HashMap<String, String>,
    /// Named volume mounts (`host_path` → `container_path`).
    #[serde(default)]
    pub volumes: HashMap<String, String>,
    /// Resource overrides (use config defaults when absent).
    #[serde(default)]
    pub resources: ResourceOverrides,
    /// Health-check configuration.
    #[serde(default)]
    pub health_check: HealthCheckSpec,
    /// Tags for filtering/searching the catalog.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Whether this service should start automatically on system boot.
    #[serde(default)]
    pub autostart: bool,
    /// Optional command override (Docker CMD).
    pub command: Option<Vec<String>>,
    /// Optional entrypoint override (Docker ENTRYPOINT).
    pub entrypoint: Option<Vec<String>>,
    /// Services this spec depends on (by name). The manager ensures
    /// dependencies are started first.
    #[serde(default)]
    pub depends_on: Vec<String>,
}

fn default_protocol() -> ServiceProtocol {
    ServiceProtocol::Http
}

/// Wire protocol for a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceProtocol {
    Http,
    Tcp,
    Grpc,
}

impl ServiceProtocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Tcp => "tcp",
            Self::Grpc => "grpc",
        }
    }
}

impl std::fmt::Display for ServiceProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Resource overrides that can be set per-spec.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResourceOverrides {
    /// Memory limit in MB (overrides `VmServiceConfig::default_memory_mb`).
    pub memory_mb: Option<u64>,
    /// CPU shares (overrides `VmServiceConfig::default_cpu_shares`).
    pub cpu_shares: Option<u32>,
}

/// Health-check configuration embedded in a spec.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheckSpec {
    /// Path to GET for HTTP health checks (e.g. `/healthz`).
    #[serde(default = "default_health_path")]
    pub path: String,
    /// Timeout per health-check probe in seconds.
    #[serde(default = "default_health_timeout")]
    pub timeout_secs: u64,
    /// Number of consecutive failures before marking unhealthy.
    #[serde(default = "default_health_retries")]
    pub retries: u32,
}

impl Default for HealthCheckSpec {
    fn default() -> Self {
        Self {
            path: default_health_path(),
            timeout_secs: default_health_timeout(),
            retries: default_health_retries(),
        }
    }
}

fn default_health_path() -> String {
    "/healthz".to_string()
}
fn default_health_timeout() -> u64 {
    5
}
fn default_health_retries() -> u32 {
    3
}

// ── Service instance (runtime state) ────────────────────────────

/// A running (or stopped) realization of a [`ServiceSpec`].
#[derive(Debug, Clone)]
pub struct ServiceInstance {
    /// Unique instance identifier.
    pub id: Uuid,
    /// The spec this instance was created from.
    pub spec: ServiceSpec,
    /// Current lifecycle state.
    pub state: ServiceState,
    /// Docker container ID (set after creation).
    pub container_id: Option<String>,
    /// Host port mapped to the container port.
    pub host_port: u16,
    /// Public URL under the Verso domain.
    pub public_url: String,
    /// When the instance was created.
    pub created_at: DateTime<Utc>,
    /// When the instance last transitioned state.
    pub updated_at: DateTime<Utc>,
    /// Current health status.
    pub health: HealthStatus,
    /// Consecutive health-check failure count.
    pub health_failures: u32,
}

impl ServiceInstance {
    /// Create a new instance from a spec with an allocated host port.
    pub fn new(spec: ServiceSpec, host_port: u16, domain: &str) -> Self {
        let now = Utc::now();
        let public_url = format!("https://{}.{}", spec.name, domain);
        Self {
            id: Uuid::new_v4(),
            spec,
            state: ServiceState::Creating,
            container_id: None,
            host_port,
            public_url,
            created_at: now,
            updated_at: now,
            health: HealthStatus::Unknown,
            health_failures: 0,
        }
    }

    /// Whether the instance can accept traffic.
    pub fn is_routable(&self) -> bool {
        self.state == ServiceState::Running && self.health != HealthStatus::Unhealthy
    }
}

/// Lifecycle states for a service instance.
///
/// ```text
/// Creating → Running → Stopping → Stopped
///              ↓                      ↓
///           Failed ←────────────── Failed
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    /// Container is being created / image pulled.
    Creating,
    /// Container is running and (potentially) accepting traffic.
    Running,
    /// Graceful shutdown in progress.
    Stopping,
    /// Container exited cleanly.
    Stopped,
    /// Container exited with an error or was killed.
    Failed,
}

impl ServiceState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Creating => "creating",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

impl std::fmt::Display for ServiceState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Health status of a service instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    /// Not yet checked.
    Unknown,
    /// Last check succeeded.
    Healthy,
    /// Last check failed but below retry threshold.
    Degraded,
    /// Consecutive failures exceeded threshold.
    Unhealthy,
}

impl HealthStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Unhealthy => "unhealthy",
        }
    }
}

impl std::fmt::Display for HealthStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Summary returned by list/status operations.
#[derive(Debug, Clone, Serialize)]
pub struct ServiceSummary {
    pub id: Uuid,
    pub name: String,
    pub display_name: String,
    pub state: ServiceState,
    pub health: HealthStatus,
    pub public_url: String,
    pub host_port: u16,
    pub created_at: DateTime<Utc>,
}

impl From<&ServiceInstance> for ServiceSummary {
    fn from(inst: &ServiceInstance) -> Self {
        Self {
            id: inst.id,
            name: inst.spec.name.clone(),
            display_name: inst.spec.display_name.clone(),
            state: inst.state,
            health: inst.health,
            public_url: inst.public_url.clone(),
            host_port: inst.host_port,
            created_at: inst.created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec() -> ServiceSpec {
        ServiceSpec {
            name: "myapp".to_string(),
            display_name: "My App".to_string(),
            description: "A test service".to_string(),
            image: "nginx:alpine".to_string(),
            container_port: 80,
            protocol: ServiceProtocol::Http,
            env: HashMap::new(),
            volumes: HashMap::new(),
            resources: ResourceOverrides::default(),
            health_check: HealthCheckSpec::default(),
            tags: vec!["web".to_string()],
            autostart: false,
            command: None,
            entrypoint: None,
            depends_on: vec![],
        }
    }

    #[test]
    fn instance_new_sets_public_url() {
        let spec = sample_spec();
        let inst = ServiceInstance::new(spec, 9001, "services.verso.fr");
        assert_eq!(inst.public_url, "https://myapp.services.verso.fr");
        assert_eq!(inst.state, ServiceState::Creating);
        assert_eq!(inst.health, HealthStatus::Unknown);
        assert!(inst.container_id.is_none());
    }

    #[test]
    fn instance_is_routable_only_when_running_and_not_unhealthy() {
        let spec = sample_spec();
        let mut inst = ServiceInstance::new(spec, 9001, "services.verso.fr");

        // Creating + Unknown → not routable
        assert!(!inst.is_routable());

        // Running + Unknown → routable
        inst.state = ServiceState::Running;
        assert!(inst.is_routable());

        // Running + Healthy → routable
        inst.health = HealthStatus::Healthy;
        assert!(inst.is_routable());

        // Running + Unhealthy → not routable
        inst.health = HealthStatus::Unhealthy;
        assert!(!inst.is_routable());

        // Stopped → not routable
        inst.state = ServiceState::Stopped;
        inst.health = HealthStatus::Healthy;
        assert!(!inst.is_routable());
    }

    #[test]
    fn service_state_display() {
        assert_eq!(ServiceState::Running.to_string(), "running");
        assert_eq!(ServiceState::Creating.to_string(), "creating");
        assert_eq!(ServiceState::Failed.to_string(), "failed");
    }

    #[test]
    fn service_summary_from_instance() {
        let spec = sample_spec();
        let inst = ServiceInstance::new(spec, 9001, "services.verso.fr");
        let summary = ServiceSummary::from(&inst);
        assert_eq!(summary.name, "myapp");
        assert_eq!(summary.host_port, 9001);
    }

    #[test]
    fn health_check_spec_defaults() {
        let hc = HealthCheckSpec::default();
        assert_eq!(hc.path, "/healthz");
        assert_eq!(hc.timeout_secs, 5);
        assert_eq!(hc.retries, 3);
    }

    #[test]
    fn protocol_display() {
        assert_eq!(ServiceProtocol::Http.to_string(), "http");
        assert_eq!(ServiceProtocol::Grpc.to_string(), "grpc");
    }
}
