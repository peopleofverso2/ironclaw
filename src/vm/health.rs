//! Periodic health checker for VM service instances.
//!
//! Runs on a configurable interval, probing each running service's
//! health endpoint. Updates [`HealthStatus`] and failure counters
//! in the service instances.

use std::sync::Arc;
use std::time::Duration;

use tokio::time;

use super::manager::VmServiceManager;
use super::service::{HealthStatus, ServiceProtocol, ServiceState};

/// Start the background health-check loop.
///
/// Returns a `JoinHandle` that runs until the task is aborted.
pub fn start_health_checker(
    manager: Arc<VmServiceManager>,
    interval_secs: u64,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = time::interval(Duration::from_secs(interval_secs));
        // Skip the first immediate tick
        ticker.tick().await;

        loop {
            ticker.tick().await;
            check_all(&manager).await;
        }
    })
}

/// Run a single health-check pass across all running instances.
async fn check_all(manager: &VmServiceManager) {
    let instances = manager.instances();
    let names: Vec<String> = {
        let guard = instances.read().await;
        guard
            .values()
            .filter(|i| i.state == ServiceState::Running)
            .map(|i| i.spec.name.clone())
            .collect()
    };

    if names.is_empty() {
        return;
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_default();

    for name in &names {
        let (port, protocol, path, retries) = {
            let guard = instances.read().await;
            match guard.get(name) {
                Some(inst) if inst.state == ServiceState::Running => (
                    inst.host_port,
                    inst.spec.protocol,
                    inst.spec.health_check.path.clone(),
                    inst.spec.health_check.retries,
                ),
                _ => continue,
            }
        };

        let healthy = match protocol {
            ServiceProtocol::Http => probe_http(&client, port, &path).await,
            ServiceProtocol::Tcp | ServiceProtocol::Grpc => probe_tcp(port).await,
        };

        // Update instance health status
        let mut guard = instances.write().await;
        if let Some(inst) = guard.get_mut(name) {
            if healthy {
                inst.health = HealthStatus::Healthy;
                inst.health_failures = 0;
            } else {
                inst.health_failures += 1;
                if inst.health_failures >= retries {
                    inst.health = HealthStatus::Unhealthy;
                    tracing::warn!(
                        "Service '{}' is unhealthy ({} consecutive failures)",
                        name,
                        inst.health_failures
                    );
                } else {
                    inst.health = HealthStatus::Degraded;
                    tracing::debug!(
                        "Service '{}' health degraded ({}/{})",
                        name,
                        inst.health_failures,
                        retries
                    );
                }
            }
        }
    }
}

/// HTTP health probe: GET the health endpoint, expect 2xx.
async fn probe_http(client: &reqwest::Client, port: u16, path: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}{path}");
    match client.get(&url).send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

/// TCP health probe: attempt a connection to the port.
async fn probe_tcp(port: u16) -> bool {
    tokio::net::TcpStream::connect(format!("127.0.0.1:{port}"))
        .await
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probe_tcp_closed_port() {
        // A random high port should be closed
        let result = probe_tcp(59999).await;
        assert!(!result);
    }

    #[tokio::test]
    async fn probe_http_unreachable() {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(100))
            .build()
            .unwrap();
        let result = probe_http(&client, 59999, "/healthz").await;
        assert!(!result);
    }
}
