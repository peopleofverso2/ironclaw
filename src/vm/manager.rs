//! VM service lifecycle manager.
//!
//! Orchestrates service instances: creation (Docker container), start, stop,
//! destroy, and port allocation. Integrates with the service registry for
//! spec lookup and with the health checker for liveness monitoring.
//!
//! ```text
//! ┌──────────────────────────────────────────────────────┐
//! │                VmServiceManager                       │
//! │                                                       │
//! │  deploy(name)  → pull image, create container, start │
//! │  stop(name)    → graceful stop                        │
//! │  destroy(name) → stop + remove container + release    │
//! │  restart(name) → stop + start                         │
//! │  list()        → all instances with status             │
//! │  get(name)     → single instance details               │
//! │                                                       │
//! │  PortAllocator                                        │
//! │    next_port() → u16                                  │
//! │    release(port)                                      │
//! └──────────────────────────────────────────────────────┘
//! ```

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use tokio::sync::RwLock;

use super::config::VmServiceConfig;
use super::error::VmServiceError;
use super::registry::VmServiceRegistry;
use super::service::{HealthStatus, ServiceInstance, ServiceSpec, ServiceState, ServiceSummary};

/// Manages the lifecycle of VM service instances.
pub struct VmServiceManager {
    config: VmServiceConfig,
    registry: VmServiceRegistry,
    instances: Arc<RwLock<HashMap<String, ServiceInstance>>>,
    port_allocator: Arc<RwLock<PortAllocator>>,
}

impl VmServiceManager {
    /// Create a new manager with a registry and config.
    pub fn new(config: VmServiceConfig, registry: VmServiceRegistry) -> Self {
        let port_allocator = PortAllocator::new(config.port_range_start, config.port_range_end);
        Self {
            config,
            registry,
            instances: Arc::new(RwLock::new(HashMap::new())),
            port_allocator: Arc::new(RwLock::new(port_allocator)),
        }
    }

    /// Deploy a service by spec name. Pulls image, creates container, starts it.
    pub async fn deploy(&self, name: &str) -> Result<ServiceSummary, VmServiceError> {
        let spec = self
            .registry
            .get(name)
            .await
            .ok_or_else(|| VmServiceError::NotFound {
                name: name.to_string(),
            })?;

        self.deploy_spec(spec).await
    }

    /// Deploy a service from an explicit spec (not from the registry).
    pub async fn deploy_spec(&self, spec: ServiceSpec) -> Result<ServiceSummary, VmServiceError> {
        // Check limits
        {
            let instances = self.instances.read().await;
            if instances.len() >= self.config.max_services {
                return Err(VmServiceError::LimitReached {
                    max: self.config.max_services,
                });
            }
            if instances.contains_key(&spec.name) {
                return Err(VmServiceError::AlreadyExists {
                    name: spec.name.clone(),
                });
            }
        }

        // Check dependencies are running
        for dep in &spec.depends_on {
            let instances = self.instances.read().await;
            match instances.get(dep) {
                Some(inst) if inst.state == ServiceState::Running => {}
                Some(inst) => {
                    return Err(VmServiceError::InvalidTransition {
                        name: spec.name.clone(),
                        current: "pending".to_string(),
                        target: format!("deploy (dependency '{}' is {})", dep, inst.state),
                    });
                }
                None => {
                    return Err(VmServiceError::InvalidTransition {
                        name: spec.name.clone(),
                        current: "pending".to_string(),
                        target: format!("deploy (dependency '{dep}' not deployed)"),
                    });
                }
            }
        }

        // Allocate port
        let host_port = {
            let mut allocator = self.port_allocator.write().await;
            allocator.allocate()?
        };

        // Create instance
        let mut instance = ServiceInstance::new(spec.clone(), host_port, &self.config.domain);

        // Create and start Docker container
        match self.create_container(&spec, host_port).await {
            Ok(container_id) => {
                instance.container_id = Some(container_id);
                instance.state = ServiceState::Running;
                instance.updated_at = Utc::now();
            }
            Err(e) => {
                // Release port on failure
                let mut allocator = self.port_allocator.write().await;
                allocator.release(host_port);
                return Err(e);
            }
        }

        let summary = ServiceSummary::from(&instance);

        let mut instances = self.instances.write().await;
        instances.insert(spec.name.clone(), instance);

        tracing::info!(
            "Deployed service '{}' on port {} → {}",
            spec.name,
            host_port,
            summary.public_url
        );

        Ok(summary)
    }

    /// Stop a running service (graceful shutdown).
    pub async fn stop(&self, name: &str) -> Result<ServiceSummary, VmServiceError> {
        let mut instances = self.instances.write().await;
        let instance = instances
            .get_mut(name)
            .ok_or_else(|| VmServiceError::NotFound {
                name: name.to_string(),
            })?;

        if instance.state != ServiceState::Running {
            return Err(VmServiceError::InvalidTransition {
                name: name.to_string(),
                current: instance.state.to_string(),
                target: "stopping".to_string(),
            });
        }

        instance.state = ServiceState::Stopping;
        instance.updated_at = Utc::now();

        if let Some(container_id) = &instance.container_id {
            self.stop_container(container_id).await?;
        }

        instance.state = ServiceState::Stopped;
        instance.health = HealthStatus::Unknown;
        instance.updated_at = Utc::now();

        tracing::info!("Stopped service '{name}'");
        Ok(ServiceSummary::from(&*instance))
    }

    /// Destroy a service: stop, remove container, release port.
    pub async fn destroy(&self, name: &str) -> Result<(), VmServiceError> {
        let instance = {
            let mut instances = self.instances.write().await;
            instances
                .remove(name)
                .ok_or_else(|| VmServiceError::NotFound {
                    name: name.to_string(),
                })?
        };

        // Stop container if running
        if let Some(container_id) = &instance.container_id {
            if instance.state == ServiceState::Running || instance.state == ServiceState::Creating {
                let _ = self.stop_container(container_id).await;
            }
            self.remove_container(container_id).await?;
        }

        // Release port
        {
            let mut allocator = self.port_allocator.write().await;
            allocator.release(instance.host_port);
        }

        tracing::info!("Destroyed service '{name}'");
        Ok(())
    }

    /// Restart a service (stop + start).
    pub async fn restart(&self, name: &str) -> Result<ServiceSummary, VmServiceError> {
        // Get spec before stopping
        let spec = {
            let instances = self.instances.read().await;
            let instance = instances
                .get(name)
                .ok_or_else(|| VmServiceError::NotFound {
                    name: name.to_string(),
                })?;
            instance.spec.clone()
        };

        self.destroy(name).await?;
        self.deploy_spec(spec).await
    }

    /// Get a single service instance summary.
    pub async fn get(&self, name: &str) -> Result<ServiceSummary, VmServiceError> {
        let instances = self.instances.read().await;
        instances
            .get(name)
            .map(ServiceSummary::from)
            .ok_or_else(|| VmServiceError::NotFound {
                name: name.to_string(),
            })
    }

    /// List all service instances.
    pub async fn list(&self) -> Vec<ServiceSummary> {
        let instances = self.instances.read().await;
        instances.values().map(ServiceSummary::from).collect()
    }

    /// Get mutable access to instances (used by health checker).
    pub(crate) fn instances(&self) -> &Arc<RwLock<HashMap<String, ServiceInstance>>> {
        &self.instances
    }

    /// Get the config.
    pub fn config(&self) -> &VmServiceConfig {
        &self.config
    }

    /// Get the registry.
    pub fn registry(&self) -> &VmServiceRegistry {
        &self.registry
    }

    /// Get all currently routable services (for the router).
    pub async fn routable_services(&self) -> Vec<(String, u16)> {
        let instances = self.instances.read().await;
        instances
            .values()
            .filter(|i| i.is_routable())
            .map(|i| (i.spec.name.clone(), i.host_port))
            .collect()
    }

    // ── Docker operations (abstracted for testability) ──────────

    /// Create and start a Docker container for the given spec.
    async fn create_container(
        &self,
        spec: &ServiceSpec,
        host_port: u16,
    ) -> Result<String, VmServiceError> {
        let docker =
            crate::sandbox::connect_docker()
                .await
                .map_err(|e| VmServiceError::Docker {
                    reason: e.to_string(),
                })?;

        // Ensure the service network exists
        self.ensure_network(&docker).await?;

        let memory = spec
            .resources
            .memory_mb
            .unwrap_or(self.config.default_memory_mb);
        let cpu_shares = spec
            .resources
            .cpu_shares
            .unwrap_or(self.config.default_cpu_shares);

        // Build port bindings
        let port_binding = bollard::models::PortBinding {
            host_ip: Some("0.0.0.0".to_string()),
            host_port: Some(host_port.to_string()),
        };
        let mut port_bindings = HashMap::new();
        port_bindings.insert(
            format!("{}/tcp", spec.container_port),
            Some(vec![port_binding]),
        );

        // Build env vars
        let env: Vec<String> = spec.env.iter().map(|(k, v)| format!("{k}={v}")).collect();

        // Build volume bindings
        let binds: Vec<String> = spec
            .volumes
            .iter()
            .map(|(host, container)| format!("{host}:{container}"))
            .collect();

        let mut exposed_ports = HashMap::new();
        exposed_ports.insert(
            format!("{}/tcp", spec.container_port),
            HashMap::<(), ()>::new(),
        );

        let host_config = bollard::models::HostConfig {
            memory: Some((memory * 1024 * 1024) as i64),
            cpu_shares: Some(cpu_shares as i64),
            port_bindings: Some(port_bindings),
            binds: if binds.is_empty() { None } else { Some(binds) },
            network_mode: Some(self.config.network.clone()),
            restart_policy: Some(bollard::models::RestartPolicy {
                name: Some(bollard::models::RestartPolicyNameEnum::UNLESS_STOPPED),
                maximum_retry_count: None,
            }),
            security_opt: Some(vec!["no-new-privileges:true".to_string()]),
            ..Default::default()
        };

        let container_name = format!("ironclaw-svc-{}", spec.name);

        let config = bollard::container::Config {
            image: Some(spec.image.clone()),
            env: if env.is_empty() { None } else { Some(env) },
            exposed_ports: Some(exposed_ports),
            host_config: Some(host_config),
            cmd: spec.command.clone(),
            entrypoint: spec.entrypoint.clone(),
            labels: Some(HashMap::from([
                ("ironclaw.service".to_string(), spec.name.clone()),
                ("ironclaw.managed".to_string(), "true".to_string()),
            ])),
            ..Default::default()
        };

        // Remove existing container with same name (idempotent redeploy)
        let _ = docker
            .remove_container(
                &container_name,
                Some(bollard::container::RemoveContainerOptions {
                    force: true,
                    ..Default::default()
                }),
            )
            .await;

        let response = docker
            .create_container(
                Some(bollard::container::CreateContainerOptions {
                    name: &container_name,
                    platform: None,
                }),
                config,
            )
            .await
            .map_err(|e| VmServiceError::Container {
                name: spec.name.clone(),
                reason: e.to_string(),
            })?;

        docker
            .start_container::<String>(&response.id, None)
            .await
            .map_err(|e| VmServiceError::Container {
                name: spec.name.clone(),
                reason: format!("Failed to start: {e}"),
            })?;

        Ok(response.id)
    }

    /// Stop a container by ID.
    async fn stop_container(&self, container_id: &str) -> Result<(), VmServiceError> {
        let docker =
            crate::sandbox::connect_docker()
                .await
                .map_err(|e| VmServiceError::Docker {
                    reason: e.to_string(),
                })?;

        docker
            .stop_container(
                container_id,
                Some(bollard::container::StopContainerOptions { t: 10 }),
            )
            .await
            .map_err(|e| VmServiceError::Container {
                name: container_id.to_string(),
                reason: format!("Failed to stop: {e}"),
            })?;

        Ok(())
    }

    /// Remove a container by ID.
    async fn remove_container(&self, container_id: &str) -> Result<(), VmServiceError> {
        let docker =
            crate::sandbox::connect_docker()
                .await
                .map_err(|e| VmServiceError::Docker {
                    reason: e.to_string(),
                })?;

        docker
            .remove_container(
                container_id,
                Some(bollard::container::RemoveContainerOptions {
                    force: true,
                    ..Default::default()
                }),
            )
            .await
            .map_err(|e| VmServiceError::Container {
                name: container_id.to_string(),
                reason: format!("Failed to remove: {e}"),
            })?;

        Ok(())
    }

    /// Ensure the Docker network exists for inter-service communication.
    async fn ensure_network(&self, docker: &bollard::Docker) -> Result<(), VmServiceError> {
        use bollard::network::CreateNetworkOptions;

        // Check if network already exists
        if docker
            .inspect_network::<String>(&self.config.network, None)
            .await
            .is_ok()
        {
            return Ok(());
        }

        let options = CreateNetworkOptions {
            name: self.config.network.as_str(),
            driver: "bridge",
            labels: HashMap::from([
                ("ironclaw.managed", "true"),
                ("ironclaw.purpose", "vm-services"),
            ]),
            ..Default::default()
        };

        docker
            .create_network(options)
            .await
            .map_err(|e| VmServiceError::Docker {
                reason: format!("Failed to create network '{}': {e}", self.config.network),
            })?;

        tracing::info!("Created Docker network '{}'", self.config.network);
        Ok(())
    }
}

// ── Port allocator ──────────────────────────────────────────────

/// Simple port allocator that tracks used ports within a range.
#[derive(Debug)]
pub(crate) struct PortAllocator {
    start: u16,
    end: u16,
    used: std::collections::HashSet<u16>,
}

impl PortAllocator {
    pub fn new(start: u16, end: u16) -> Self {
        Self {
            start,
            end,
            used: std::collections::HashSet::new(),
        }
    }

    /// Allocate the next available port.
    pub fn allocate(&mut self) -> Result<u16, VmServiceError> {
        for port in self.start..self.end {
            if !self.used.contains(&port) {
                self.used.insert(port);
                return Ok(port);
            }
        }
        Err(VmServiceError::PortExhausted {
            start: self.start,
            end: self.end,
        })
    }

    /// Release a previously allocated port.
    pub fn release(&mut self, port: u16) {
        self.used.remove(&port);
    }

    /// Number of allocated ports.
    #[cfg(test)]
    pub fn allocated_count(&self) -> usize {
        self.used.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_allocator_sequential() {
        let mut alloc = PortAllocator::new(9000, 9005);
        assert_eq!(alloc.allocate().unwrap(), 9000);
        assert_eq!(alloc.allocate().unwrap(), 9001);
        assert_eq!(alloc.allocate().unwrap(), 9002);
        assert_eq!(alloc.allocate().unwrap(), 9003);
        assert_eq!(alloc.allocate().unwrap(), 9004);

        // Exhausted
        let result = alloc.allocate();
        assert!(result.is_err());
    }

    #[test]
    fn port_allocator_release_and_reuse() {
        let mut alloc = PortAllocator::new(9000, 9002);
        let p1 = alloc.allocate().unwrap();
        let _p2 = alloc.allocate().unwrap();

        // Exhausted
        assert!(alloc.allocate().is_err());

        // Release first port
        alloc.release(p1);
        assert_eq!(alloc.allocated_count(), 1);

        // Can allocate again
        let p3 = alloc.allocate().unwrap();
        assert_eq!(p3, p1);
    }
}
