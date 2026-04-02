//! Error types for the VM service layer.

use uuid::Uuid;

/// Errors originating from VM service operations.
#[derive(Debug, thiserror::Error)]
pub enum VmServiceError {
    #[error("Service '{name}' not found")]
    NotFound { name: String },

    #[error("Service '{name}' already exists")]
    AlreadyExists { name: String },

    #[error("Service instance {id} not found")]
    InstanceNotFound { id: Uuid },

    #[error("Service '{name}' is in state {current}, cannot transition to {target}")]
    InvalidTransition {
        name: String,
        current: String,
        target: String,
    },

    #[error("Container error for service '{name}': {reason}")]
    Container { name: String, reason: String },

    #[error("Health check failed for service '{name}': {reason}")]
    HealthCheckFailed { name: String, reason: String },

    #[error("Routing error: {reason}")]
    Routing { reason: String },

    #[error("Configuration error: {reason}")]
    Config { reason: String },

    #[error("Port allocation failed: no ports available in range {start}-{end}")]
    PortExhausted { start: u16, end: u16 },

    #[error("Service limit reached: max {max} services allowed")]
    LimitReached { max: usize },

    #[error("Docker error: {reason}")]
    Docker { reason: String },

    #[error("Registry error: {reason}")]
    Registry { reason: String },
}
