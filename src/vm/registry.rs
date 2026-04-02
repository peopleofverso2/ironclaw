//! Service catalog: discovers and stores [`ServiceSpec`] definitions.
//!
//! Specs are loaded from:
//! 1. A catalog directory of TOML files (`VM_SERVICES_CATALOG_DIR`)
//! 2. Built-in embedded definitions (common services)
//!
//! The registry is read-only at runtime — add new specs by dropping
//! TOML files into the catalog directory and calling `reload()`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::RwLock;
use tracing;

use super::config::VmServiceConfig;
use super::error::VmServiceError;
use super::service::ServiceSpec;

/// Thread-safe service catalog.
#[derive(Debug, Clone)]
pub struct VmServiceRegistry {
    specs: Arc<RwLock<HashMap<String, ServiceSpec>>>,
    catalog_dir: Option<PathBuf>,
}

impl VmServiceRegistry {
    /// Create a new registry, loading specs from config and builtins.
    pub async fn new(config: &VmServiceConfig) -> Result<Self, VmServiceError> {
        let registry = Self {
            specs: Arc::new(RwLock::new(HashMap::new())),
            catalog_dir: config.catalog_dir.clone(),
        };
        registry.load_builtins().await;
        if let Some(dir) = &config.catalog_dir {
            registry.load_from_directory(dir).await?;
        }
        Ok(registry)
    }

    /// Reload all specs from builtins + catalog directory.
    pub async fn reload(&self) -> Result<(), VmServiceError> {
        {
            let mut specs = self.specs.write().await;
            specs.clear();
        }
        self.load_builtins().await;
        if let Some(dir) = &self.catalog_dir {
            self.load_from_directory(dir).await?;
        }
        Ok(())
    }

    /// Get a spec by name.
    pub async fn get(&self, name: &str) -> Option<ServiceSpec> {
        self.specs.read().await.get(name).cloned()
    }

    /// List all available specs.
    pub async fn list(&self) -> Vec<ServiceSpec> {
        self.specs.read().await.values().cloned().collect()
    }

    /// Search specs by tag.
    pub async fn search_by_tag(&self, tag: &str) -> Vec<ServiceSpec> {
        let tag_lower = tag.to_ascii_lowercase();
        self.specs
            .read()
            .await
            .values()
            .filter(|s| s.tags.iter().any(|t| t.to_ascii_lowercase() == tag_lower))
            .cloned()
            .collect()
    }

    /// Register a custom spec at runtime.
    pub async fn register(&self, spec: ServiceSpec) -> Result<(), VmServiceError> {
        let mut specs = self.specs.write().await;
        if specs.contains_key(&spec.name) {
            return Err(VmServiceError::AlreadyExists {
                name: spec.name.clone(),
            });
        }
        specs.insert(spec.name.clone(), spec);
        Ok(())
    }

    /// Remove a spec by name.
    pub async fn unregister(&self, name: &str) -> Result<ServiceSpec, VmServiceError> {
        let mut specs = self.specs.write().await;
        specs.remove(name).ok_or_else(|| VmServiceError::NotFound {
            name: name.to_string(),
        })
    }

    /// Number of registered specs.
    pub async fn len(&self) -> usize {
        self.specs.read().await.len()
    }

    /// Whether the registry is empty.
    pub async fn is_empty(&self) -> bool {
        self.specs.read().await.is_empty()
    }

    /// Load built-in service specs (common services).
    async fn load_builtins(&self) {
        let builtins = builtin_specs();
        let mut specs = self.specs.write().await;
        for spec in builtins {
            specs.insert(spec.name.clone(), spec);
        }
    }

    /// Load service specs from TOML files in a directory.
    async fn load_from_directory(&self, dir: &Path) -> Result<(), VmServiceError> {
        if !dir.exists() {
            tracing::debug!("Catalog directory does not exist: {}", dir.display());
            return Ok(());
        }

        let entries = std::fs::read_dir(dir).map_err(|e| VmServiceError::Registry {
            reason: format!("Failed to read catalog directory {}: {}", dir.display(), e),
        })?;

        let mut specs = self.specs.write().await;
        for entry in entries {
            let entry = entry.map_err(|e| VmServiceError::Registry {
                reason: format!("Failed to read directory entry: {e}"),
            })?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }

            match load_spec_from_toml(&path) {
                Ok(spec) => {
                    tracing::info!(
                        "Loaded service spec '{}' from {}",
                        spec.name,
                        path.display()
                    );
                    specs.insert(spec.name.clone(), spec);
                }
                Err(e) => {
                    tracing::warn!("Failed to load spec from {}: {}", path.display(), e);
                }
            }
        }

        Ok(())
    }
}

/// Load a single [`ServiceSpec`] from a TOML file.
fn load_spec_from_toml(path: &Path) -> Result<ServiceSpec, VmServiceError> {
    let content = std::fs::read_to_string(path).map_err(|e| VmServiceError::Registry {
        reason: format!("Failed to read {}: {e}", path.display()),
    })?;
    toml::from_str(&content).map_err(|e| VmServiceError::Registry {
        reason: format!("Failed to parse {}: {e}", path.display()),
    })
}

/// Built-in service definitions for common infrastructure.
fn builtin_specs() -> Vec<ServiceSpec> {
    vec![
        ServiceSpec {
            name: "postgres".to_string(),
            display_name: "PostgreSQL".to_string(),
            description: "PostgreSQL relational database".to_string(),
            image: "postgres:16-alpine".to_string(),
            container_port: 5432,
            protocol: super::service::ServiceProtocol::Tcp,
            env: HashMap::from([
                ("POSTGRES_DB".to_string(), "ironclaw".to_string()),
                ("POSTGRES_USER".to_string(), "ironclaw".to_string()),
                ("POSTGRES_PASSWORD".to_string(), "changeme".to_string()),
            ]),
            volumes: HashMap::from([(
                "pgdata".to_string(),
                "/var/lib/postgresql/data".to_string(),
            )]),
            resources: super::service::ResourceOverrides {
                memory_mb: Some(256),
                cpu_shares: None,
            },
            health_check: super::service::HealthCheckSpec {
                path: "/".to_string(),
                timeout_secs: 5,
                retries: 5,
            },
            tags: vec!["database".to_string(), "sql".to_string()],
            autostart: false,
            command: None,
            entrypoint: None,
            depends_on: vec![],
        },
        ServiceSpec {
            name: "redis".to_string(),
            display_name: "Redis".to_string(),
            description: "Redis in-memory data store".to_string(),
            image: "redis:7-alpine".to_string(),
            container_port: 6379,
            protocol: super::service::ServiceProtocol::Tcp,
            env: HashMap::new(),
            volumes: HashMap::new(),
            resources: super::service::ResourceOverrides {
                memory_mb: Some(128),
                cpu_shares: None,
            },
            health_check: super::service::HealthCheckSpec::default(),
            tags: vec!["cache".to_string(), "database".to_string()],
            autostart: false,
            command: None,
            entrypoint: None,
            depends_on: vec![],
        },
        ServiceSpec {
            name: "nginx".to_string(),
            display_name: "Nginx".to_string(),
            description: "Nginx web server / reverse proxy".to_string(),
            image: "nginx:alpine".to_string(),
            container_port: 80,
            protocol: super::service::ServiceProtocol::Http,
            env: HashMap::new(),
            volumes: HashMap::new(),
            resources: super::service::ResourceOverrides {
                memory_mb: Some(64),
                cpu_shares: None,
            },
            health_check: super::service::HealthCheckSpec {
                path: "/".to_string(),
                timeout_secs: 3,
                retries: 3,
            },
            tags: vec!["web".to_string(), "proxy".to_string()],
            autostart: false,
            command: None,
            entrypoint: None,
            depends_on: vec![],
        },
        ServiceSpec {
            name: "minio".to_string(),
            display_name: "MinIO".to_string(),
            description: "S3-compatible object storage".to_string(),
            image: "minio/minio:latest".to_string(),
            container_port: 9000,
            protocol: super::service::ServiceProtocol::Http,
            env: HashMap::from([
                ("MINIO_ROOT_USER".to_string(), "minioadmin".to_string()),
                ("MINIO_ROOT_PASSWORD".to_string(), "minioadmin".to_string()),
            ]),
            volumes: HashMap::from([("minio-data".to_string(), "/data".to_string())]),
            resources: super::service::ResourceOverrides {
                memory_mb: Some(256),
                cpu_shares: None,
            },
            health_check: super::service::HealthCheckSpec {
                path: "/minio/health/live".to_string(),
                timeout_secs: 5,
                retries: 3,
            },
            tags: vec!["storage".to_string(), "s3".to_string()],
            autostart: false,
            command: Some(vec!["server".to_string(), "/data".to_string()]),
            entrypoint: None,
            depends_on: vec![],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> VmServiceConfig {
        VmServiceConfig {
            catalog_dir: None,
            ..VmServiceConfig::default()
        }
    }

    #[tokio::test]
    async fn registry_loads_builtins() {
        let registry = VmServiceRegistry::new(&test_config()).await.unwrap();
        assert!(!registry.is_empty().await);
        assert!(registry.get("postgres").await.is_some());
        assert!(registry.get("redis").await.is_some());
        assert!(registry.get("nginx").await.is_some());
        assert!(registry.get("minio").await.is_some());
    }

    #[tokio::test]
    async fn registry_search_by_tag() {
        let registry = VmServiceRegistry::new(&test_config()).await.unwrap();
        let db_services = registry.search_by_tag("database").await;
        assert!(db_services.len() >= 2);

        let web_services = registry.search_by_tag("web").await;
        assert!(!web_services.is_empty());
    }

    #[tokio::test]
    async fn registry_register_and_unregister() {
        let registry = VmServiceRegistry::new(&test_config()).await.unwrap();
        let spec = ServiceSpec {
            name: "custom-app".to_string(),
            display_name: "Custom App".to_string(),
            description: "test".to_string(),
            image: "myapp:latest".to_string(),
            container_port: 3000,
            protocol: super::super::service::ServiceProtocol::Http,
            env: HashMap::new(),
            volumes: HashMap::new(),
            resources: super::super::service::ResourceOverrides::default(),
            health_check: super::super::service::HealthCheckSpec::default(),
            tags: vec![],
            autostart: false,
            command: None,
            entrypoint: None,
            depends_on: vec![],
        };

        registry.register(spec.clone()).await.unwrap();
        assert!(registry.get("custom-app").await.is_some());

        // Duplicate registration should fail
        let result = registry.register(spec).await;
        assert!(result.is_err());

        // Unregister
        let removed = registry.unregister("custom-app").await.unwrap();
        assert_eq!(removed.name, "custom-app");
        assert!(registry.get("custom-app").await.is_none());
    }

    #[tokio::test]
    async fn registry_reload_clears_and_reloads() {
        let registry = VmServiceRegistry::new(&test_config()).await.unwrap();
        let initial_count = registry.len().await;
        registry.reload().await.unwrap();
        assert_eq!(registry.len().await, initial_count);
    }

    #[tokio::test]
    async fn load_from_toml_file() {
        let dir = tempfile::tempdir().unwrap();
        let spec_toml = r#"
name = "test-svc"
display_name = "Test Service"
description = "A test"
image = "test:latest"
container_port = 8080
"#;
        std::fs::write(dir.path().join("test-svc.toml"), spec_toml).unwrap();

        let config = VmServiceConfig {
            catalog_dir: Some(dir.path().to_path_buf()),
            ..VmServiceConfig::default()
        };
        let registry = VmServiceRegistry::new(&config).await.unwrap();
        let spec = registry.get("test-svc").await.unwrap();
        assert_eq!(spec.display_name, "Test Service");
        assert_eq!(spec.container_port, 8080);
    }
}
