//! Reverse-proxy router for `*.services.verso.fr`.
//!
//! Listens on `VmServiceConfig::router_port` and routes incoming HTTP
//! requests based on the `Host` header subdomain. For example:
//!
//! ```text
//!   myapp.services.verso.fr  →  localhost:9001
//!   redis.services.verso.fr  →  localhost:9002
//! ```
//!
//! The router is a thin axum server that proxies requests to the
//! local host port allocated for each service.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

use super::error::VmServiceError;
use super::manager::VmServiceManager;

/// Shared state for the router.
pub struct RouterState {
    pub manager: Arc<VmServiceManager>,
    pub domain: String,
}

/// Start the reverse-proxy router.
///
/// Binds to `0.0.0.0:{router_port}` and proxies `Host`-based routing.
/// Returns a `JoinHandle` for the background server task.
pub async fn start_router(
    manager: Arc<VmServiceManager>,
    router_port: u16,
    domain: String,
) -> Result<tokio::task::JoinHandle<()>, VmServiceError> {
    let state = Arc::new(RouterState { manager, domain });

    let app = axum::Router::new()
        .fallback(proxy_handler)
        .with_state(state);

    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], router_port));
    let listener =
        tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| VmServiceError::Routing {
                reason: format!("Failed to bind router to {addr}: {e}"),
            })?;

    tracing::info!("VM service router listening on {addr}");

    let handle = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!("VM service router error: {e}");
        }
    });

    Ok(handle)
}

/// Extract the subdomain from the Host header and proxy to the right port.
async fn proxy_handler(State(state): State<Arc<RouterState>>, req: Request<Body>) -> Response {
    // Extract Host header
    let host = match req.headers().get("host").and_then(|h| h.to_str().ok()) {
        Some(h) => h.to_string(),
        None => {
            return (StatusCode::BAD_REQUEST, "Missing Host header").into_response();
        }
    };

    // Strip port from host if present
    let host_name = host.split(':').next().unwrap_or(&host);

    // Extract subdomain: `<name>.services.verso.fr` → `<name>`
    let service_name = match extract_subdomain(host_name, &state.domain) {
        Some(name) => name,
        None => {
            return (
                StatusCode::NOT_FOUND,
                format!("No service matches host: {host_name}"),
            )
                .into_response();
        }
    };

    // Look up the service's host port
    let routable = state.manager.routable_services().await;
    let target_port = match routable.iter().find(|(name, _)| name == &service_name) {
        Some((_, port)) => *port,
        None => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                format!("Service '{service_name}' is not available"),
            )
                .into_response();
        }
    };

    // Build the upstream URL
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");

    let upstream_uri =
        match format!("http://127.0.0.1:{target_port}{path_and_query}").parse::<Uri>() {
            Ok(uri) => uri,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Failed to build upstream URI: {e}"),
                )
                    .into_response();
            }
        };

    // Proxy the request using reqwest
    let client = reqwest::Client::new();
    let method = req.method().clone();
    let headers = req.headers().clone();

    let body_bytes = match axum::body::to_bytes(req.into_body(), 10 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                format!("Failed to read request body: {e}"),
            )
                .into_response();
        }
    };

    let mut upstream_req = client.request(
        reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET),
        upstream_uri.to_string(),
    );

    // Forward relevant headers
    for (key, value) in &headers {
        if key == "host" || key == "transfer-encoding" {
            continue;
        }
        if let Ok(v) = value.to_str() {
            upstream_req = upstream_req.header(key.as_str(), v);
        }
    }

    upstream_req = upstream_req.body(body_bytes);

    match upstream_req.send().await {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16())
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            let mut builder = Response::builder().status(status);

            for (key, value) in resp.headers() {
                builder = builder.header(key.as_str(), value.as_bytes());
            }

            match resp.bytes().await {
                Ok(body) => builder.body(Body::from(body)).unwrap_or_else(|_| {
                    (StatusCode::INTERNAL_SERVER_ERROR, "Response build error").into_response()
                }),
                Err(e) => (
                    StatusCode::BAD_GATEWAY,
                    format!("Failed to read upstream response: {e}"),
                )
                    .into_response(),
            }
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            format!("Upstream request failed: {e}"),
        )
            .into_response(),
    }
}

/// Extract the subdomain from a hostname given the base domain.
///
/// `"myapp.services.verso.fr"` with domain `"services.verso.fr"` → `Some("myapp")`
/// `"services.verso.fr"` with domain `"services.verso.fr"` → `None`
fn extract_subdomain(host: &str, domain: &str) -> Option<String> {
    let suffix = format!(".{domain}");
    if host.ends_with(&suffix) && host.len() > suffix.len() {
        let subdomain = &host[..host.len() - suffix.len()];
        // Only single-level subdomains (no dots)
        if !subdomain.contains('.') && !subdomain.is_empty() {
            return Some(subdomain.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_subdomain_valid() {
        let result = extract_subdomain("myapp.services.verso.fr", "services.verso.fr");
        assert_eq!(result, Some("myapp".to_string()));
    }

    #[test]
    fn extract_subdomain_no_subdomain() {
        let result = extract_subdomain("services.verso.fr", "services.verso.fr");
        assert_eq!(result, None);
    }

    #[test]
    fn extract_subdomain_nested_rejected() {
        let result = extract_subdomain("a.b.services.verso.fr", "services.verso.fr");
        assert_eq!(result, None);
    }

    #[test]
    fn extract_subdomain_different_domain() {
        let result = extract_subdomain("myapp.other.com", "services.verso.fr");
        assert_eq!(result, None);
    }

    #[test]
    fn extract_subdomain_empty() {
        let result = extract_subdomain("", "services.verso.fr");
        assert_eq!(result, None);
    }

    #[test]
    fn extract_subdomain_case_sensitivity() {
        // Subdomains should be matched as-is (DNS is case-insensitive
        // but we normalize elsewhere)
        let result = extract_subdomain("MyApp.services.verso.fr", "services.verso.fr");
        assert_eq!(result, Some("MyApp".to_string()));
    }
}
