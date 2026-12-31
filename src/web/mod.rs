//! Embedded dashboard and HTTP API. Assets are compiled into the binary.

use crate::export;
use crate::history::History;
use crate::model::Snapshot;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use subtle::ConstantTimeEq;
use tokio::sync::{mpsc, watch, Semaphore};
use tokio_stream::wrappers::ReceiverStream;

/// Upper bound on concurrent live streams.
const MAX_STREAMS: usize = 64;

#[derive(Clone)]
pub struct AppState {
    pub snapshots: watch::Receiver<Arc<Snapshot>>,
    pub history: Arc<RwLock<History>>,
    token: Option<Arc<str>>,
    /// Reject foreign `Host` headers (DNS rebinding) on loopback binds.
    loopback_only: bool,
    streams: Arc<Semaphore>,
    shutdown: watch::Receiver<bool>,
}

impl AppState {
    pub fn new(
        snapshots: watch::Receiver<Arc<Snapshot>>,
        history: Arc<RwLock<History>>,
        token: Option<String>,
        loopback_only: bool,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self {
            snapshots,
            history,
            token: token.filter(|t| !t.is_empty()).map(Into::into),
            loopback_only,
            streams: Arc::new(Semaphore::new(MAX_STREAMS)),
            shutdown,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("refusing to listen on {0} without authentication; set --token (or GPOWL_TOKEN), or pass --allow-insecure")]
    Unprotected(SocketAddr),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Refuses an exposed, unauthenticated server unless explicitly allowed.
pub fn check_exposure(
    address: SocketAddr,
    token: Option<&str>,
    allow_insecure: bool,
) -> Result<(), ServeError> {
    if address.ip().is_loopback() || allow_insecure || token.is_some_and(|t| !t.is_empty()) {
        Ok(())
    } else {
        Err(ServeError::Unprotected(address))
    }
}

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/api/v1/snapshot", get(snapshot))
        .route("/api/v1/history", get(history))
        .route("/api/v1/stream", get(stream))
        .route("/metrics", get(metrics))
        .route_layer(middleware::from_fn_with_state(state.clone(), authorize));
    Router::new()
        .route(
            "/",
            get(|| async { asset("text/html", include_str!("../../web/index.html")) }),
        )
        .route(
            "/app.css",
            get(|| async { asset("text/css", include_str!("../../web/app.css")) }),
        )
        .route(
            "/app.js",
            get(|| async { asset("text/javascript", include_str!("../../web/app.js")) }),
        )
        .route("/healthz", get(|| async { "ok" }))
        .merge(protected)
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> Result<(), ServeError> {
    let mut shutdown = state.shutdown.clone();
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async move {
            let _ = shutdown.wait_for(|stop| *stop).await;
        })
        .await?;
    Ok(())
}

fn asset(mime: &'static str, body: &'static str) -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, format!("{mime}; charset=utf-8"))],
        body,
    )
}

fn is_local_host(host: &str) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default()
    };
    name.eq_ignore_ascii_case("localhost")
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Host validation and security headers for every response.
async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let host_ok = !state.loopback_only
        || request
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .is_some_and(is_local_host);
    let mut response = if host_ok {
        next.run(request).await
    } else {
        (StatusCode::FORBIDDEN, "unexpected Host header").into_response()
    };
    for (name, value) in [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

/// Bearer token check. The token is never accepted in the URL, which would
/// leak into logs and browser history.
async fn authorize(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if let Some(expected) = &state.token {
        let given = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "));
        let ok = given.is_some_and(|g| bool::from(g.as_bytes().ct_eq(expected.as_bytes())));
        if !ok {
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Bearer")],
                "a valid bearer token is required",
            )
                .into_response();
        }
    }
    next.run(request).await
}

async fn snapshot(State(state): State<AppState>) -> Response {
    let current = state.snapshots.borrow().clone();
    Json(&*current).into_response()
}

async fn history(State(state): State<AppState>) -> Response {
    let history = state
        .history
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Json(history.all()).into_response()
}

async fn metrics(State(state): State<AppState>) -> Response {
    let text = export::prometheus(&state.snapshots.borrow());
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        text,
    )
        .into_response()
}

/// Server-sent events: the current snapshot, then every new one. Slow clients
/// skip to the latest value instead of queueing.
async fn stream(State(state): State<AppState>) -> Response {
    let Ok(permit) = state.streams.clone().try_acquire_owned() else {
        return (StatusCode::SERVICE_UNAVAILABLE, "too many streams").into_response();
    };
    let (sender, receiver) = mpsc::channel::<Result<Event, Infallible>>(1);
    let mut snapshots = state.snapshots.clone();
    let mut shutdown = state.shutdown.clone();
    tokio::spawn(async move {
        let _permit = permit;
        snapshots.mark_changed();
        loop {
            tokio::select! {
                changed = snapshots.changed() => if changed.is_err() { break },
                _ = shutdown.wait_for(|stop| *stop) => break,
                () = sender.closed() => break,
            }
            let current = snapshots.borrow_and_update().clone();
            let Ok(event) = Event::default().json_data(&*current) else {
                break;
            };
            tokio::select! {
                sent = sender.send(Ok(event)) => if sent.is_err() { break },
                _ = shutdown.wait_for(|stop| *stop) => break,
            }
        }
    });
    Sse::new(ReceiverStream::new(receiver))
        .keep_alive(KeepAlive::default())
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_validation() {
        for ok in ["localhost", "localhost:9835", "127.0.0.1:1", "[::1]:9835"] {
            assert!(is_local_host(ok), "{ok}");
        }
        for bad in ["evil.example", "127.0.0.1.evil.example", "10.0.0.1", ""] {
            assert!(!is_local_host(bad), "{bad}");
        }
    }

    #[test]
    fn exposure_requires_token() {
        let public = SocketAddr::from(([0, 0, 0, 0], 1));
        assert!(check_exposure(public, None, false).is_err());
        assert!(check_exposure(public, Some(""), false).is_err());
        assert!(check_exposure(public, Some("s"), false).is_ok());
        assert!(check_exposure(public, None, true).is_ok());
    }
}
