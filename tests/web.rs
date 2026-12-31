#![cfg(feature = "web")]
#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use gpowl::config::Config;
use gpowl::sampler::{Collector, Sampler};
use gpowl::web::{router, AppState};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn app(token: Option<&str>) -> (axum::Router, Sampler, tokio::sync::watch::Sender<bool>) {
    let sampler =
        Sampler::start(Collector::new(gpowl::backend::demo()), &Config::default()).unwrap();
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let state = AppState::new(
        sampler.subscribe(),
        sampler.history(),
        token.map(String::from),
        true,
        stopped,
    );
    (router(state), sampler, stop)
}

async fn call(
    router: &axum::Router,
    path: &str,
    host: &str,
    token: Option<&str>,
) -> (StatusCode, String) {
    let mut request = Request::get(path).header(header::HOST, host);
    if let Some(t) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    assert!(response
        .headers()
        .contains_key(header::CONTENT_SECURITY_POLICY));
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn serves_assets_and_api() {
    let (app, _sampler, _stop) = app(None);
    for path in ["/", "/app.js", "/app.css", "/healthz"] {
        assert_eq!(
            call(&app, path, "localhost", None).await.0,
            StatusCode::OK,
            "{path}"
        );
    }
    let (status, body) = call(&app, "/api/v1/snapshot", "127.0.0.1:9835", None).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["gpus"].as_array().unwrap().len(), 2);
    assert!(call(&app, "/api/v1/history", "localhost", None)
        .await
        .1
        .contains("demo-0"));
    assert!(call(&app, "/metrics", "localhost", None)
        .await
        .1
        .contains("gpowl_gpu_info"));
}

#[tokio::test]
async fn enforces_token() {
    let (app, _sampler, _stop) = app(Some("s3cret"));
    for path in [
        "/api/v1/snapshot",
        "/api/v1/history",
        "/api/v1/stream",
        "/metrics",
    ] {
        assert_eq!(
            call(&app, path, "localhost", None).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(&app, path, "localhost", Some("nope")).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        call(&app, "/api/v1/snapshot?token=s3cret", "localhost", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, "/api/v1/snapshot", "localhost", Some("s3cret"))
            .await
            .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn rejects_dns_rebinding() {
    let (app, _sampler, _stop) = app(None);
    let (status, _) = call(&app, "/api/v1/snapshot", "attacker.example", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
