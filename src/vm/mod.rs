//! VM service architecture for `services.verso.fr`.
//!
//! Manages containerized services as deployable units, each accessible
//! via a subdomain of `services.verso.fr` (e.g. `myapp.services.verso.fr`).
//!
//! # Architecture
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────────────────┐
//! │                        services.verso.fr                                │
//! │                                                                         │
//! │   myapp.services.verso.fr ──┐                                          │
//! │   redis.services.verso.fr ──┤     ┌──────────────┐                     │
//! │   api.services.verso.fr   ──┼────▶│ VmServiceRouter │──┐               │
//! │   db.services.verso.fr    ──┘     └──────────────┘   │               │
//! │                                                       ▼               │
//! │   ┌──────────────────────────────────────────────────────────┐        │
//! │   │                   VmServiceManager                        │        │
//! │   │                                                           │        │
//! │   │   deploy(spec) → container + port allocation              │        │
//! │   │   stop(name)   → graceful shutdown                        │        │
//! │   │   destroy(name)→ remove + release port                    │        │
//! │   │   restart(name)→ stop + deploy                            │        │
//! │   │   list()       → all instances                            │        │
//! │   │                                                           │        │
//! │   │   PortAllocator  [9000..9100]                             │        │
//! │   │   HealthChecker  (periodic probes)                        │        │
//! │   └──────────────────────────────────────────────────────────┘        │
//! │                           │                                           │
//! │                           ▼                                           │
//! │   ┌──────────────────────────────────────────────────────────┐        │
//! │   │              VmServiceRegistry (catalog)                  │        │
//! │   │                                                           │        │
//! │   │   Built-in:  postgres, redis, nginx, minio                │        │
//! │   │   Custom:    TOML files in catalog_dir                    │        │
//! │   └──────────────────────────────────────────────────────────┘        │
//! │                           │                                           │
//! │                           ▼                                           │
//! │   ┌──────────────────────────────────────────────────────────┐        │
//! │   │                Docker (bollard)                            │        │
//! │   │                                                           │        │
//! │   │   ironclaw-services network (bridge)                      │        │
//! │   │   ironclaw-svc-<name> containers                          │        │
//! │   │   Memory/CPU limits, restart policies                     │        │
//! │   │   Port mapping: host_port → container_port                │        │
//! │   └──────────────────────────────────────────────────────────┘        │
//! └─────────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! # Usage
//!
//! ```rust,ignore
//! let config = VmServiceConfig::resolve(&settings)?;
//! let registry = VmServiceRegistry::new(&config).await?;
//! let manager = Arc::new(VmServiceManager::new(config.clone(), registry));
//!
//! // Deploy a service from the catalog
//! let summary = manager.deploy("nginx").await?;
//! println!("Deployed at: {}", summary.public_url);
//!
//! // Start the router and health checker
//! let _router = start_router(Arc::clone(&manager), config.router_port, config.domain.clone()).await?;
//! let _health = start_health_checker(Arc::clone(&manager), config.health_interval_secs);
//! ```

pub mod config;
pub mod error;
pub mod health;
pub mod manager;
pub mod registry;
pub mod router;
pub mod service;

pub use config::VmServiceConfig;
pub use error::VmServiceError;
pub use health::start_health_checker;
pub use manager::VmServiceManager;
pub use registry::VmServiceRegistry;
pub use router::start_router;
pub use service::{
    HealthStatus, ServiceInstance, ServiceProtocol, ServiceSpec, ServiceState, ServiceSummary,
};

use std::sync::Arc;

use crate::settings::Settings;

/// Result of VM service system setup.
pub struct VmServiceSetup {
    /// The service manager (None if VM services are disabled).
    pub manager: Option<Arc<VmServiceManager>>,
    /// Handle to the router background task.
    pub router_handle: Option<tokio::task::JoinHandle<()>>,
    /// Handle to the health-checker background task.
    pub health_handle: Option<tokio::task::JoinHandle<()>>,
}

/// Initialize the VM service system.
///
/// If `VM_SERVICES_ENABLED` is false, returns a no-op setup. Otherwise:
/// 1. Resolves config from env vars
/// 2. Creates the service registry (builtins + catalog dir)
/// 3. Creates the service manager
/// 4. Starts the reverse-proxy router
/// 5. Starts the periodic health checker
/// 6. Auto-deploys any services with `autostart: true`
pub async fn setup_vm_services(settings: &Settings) -> VmServiceSetup {
    let config = match VmServiceConfig::resolve(settings) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("VM service config error, disabled: {e}");
            return VmServiceSetup {
                manager: None,
                router_handle: None,
                health_handle: None,
            };
        }
    };

    if !config.enabled {
        tracing::debug!("VM services disabled");
        return VmServiceSetup {
            manager: None,
            router_handle: None,
            health_handle: None,
        };
    }

    // Create registry
    let registry = match VmServiceRegistry::new(&config).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("Failed to create VM service registry: {e}");
            return VmServiceSetup {
                manager: None,
                router_handle: None,
                health_handle: None,
            };
        }
    };

    let router_port = config.router_port;
    let domain = config.domain.clone();
    let health_interval = config.health_interval_secs;

    // Create manager
    let manager = Arc::new(VmServiceManager::new(config, registry));

    // Start router
    let router_handle = match start_router(Arc::clone(&manager), router_port, domain).await {
        Ok(handle) => Some(handle),
        Err(e) => {
            tracing::error!("Failed to start VM service router: {e}");
            None
        }
    };

    // Start health checker
    let health_handle = Some(start_health_checker(Arc::clone(&manager), health_interval));

    // Auto-deploy services with autostart: true
    let autostart_specs: Vec<ServiceSpec> = manager
        .registry()
        .list()
        .await
        .into_iter()
        .filter(|s| s.autostart)
        .collect();

    for spec in autostart_specs {
        let name = spec.name.clone();
        match manager.deploy_spec(spec).await {
            Ok(summary) => {
                tracing::info!("Auto-started service '{}' at {}", name, summary.public_url);
            }
            Err(e) => {
                tracing::warn!("Failed to auto-start service '{name}': {e}");
            }
        }
    }

    tracing::info!("VM service system initialized");

    VmServiceSetup {
        manager: Some(manager),
        router_handle,
        health_handle,
    }
}
