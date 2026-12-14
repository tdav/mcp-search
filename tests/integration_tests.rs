use std::{sync::Arc, time::Duration};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use url::Url;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
};

use mcp_search::{
    fetcher::PageFetcher, http::build_router, provider::searxng::SearxngProvider,
    service::search_service::SearchService,
};

fn build_test_app(
    searxng_urls: Vec<Url>,
    api_keys: Vec<String>,
    rate_limit_per_min: u32,
) -> axum::Router {
    let provider =
        Arc::new(SearxngProvider::new(searxng_urls, Duration::from_secs(5), None).unwrap());
    let fetcher = PageFetcher::new(Duration::from_secs(5), 512 * 1024, None).unwrap();
    let service = SearchService::new(provider, fetcher, Duration::from_secs(60), 100);
    build_router(
        service,
        api_keys,
        vec![
            "search.example.com".into(),
            "127.0.0.1".into(),
            "localhost".into(),
        ],
        rate_limit_per_min,
        CancellationToken::new(),
    )
}

#[tokio::test]
async fn rest_search_auth_cache_and_mapping() {
    let mock_server = MockServer::start().await;

    let sample_searxng_body = json!({
        "query": "rust mcp",
        "results": [
            {
                "url": "https://docs.rs/rmcp",
                "title": "rmcp - Rust MCP SDK",
                "content": "Official Rust SDK for Model Context Protocol",
                "engine": "duckduckgo",
                "engines": ["duckduckgo", "brave"],
                "score": 4.2
            }
        ],
        "answers": ["rmcp is the official Rust SDK"],
        "infoboxes": [
            {
                "infobox": "Model Context Protocol",
                "content": "Open protocol for AI tools",
                "engine": "wikipedia",
                "urls": [{"url": "https://modelcontextprotocol.io"}]
            }
        ],
        "corrections": [],
        "suggestions": ["rmcp streamable http"],
        "unresponsive_engines": [["google", "timeout"]]
    });

    Mock::given(method("GET"))
        .and(path("/search"))
        .and(query_param("q", "rust mcp"))
        .and(query_param("format", "json"))
        .and(query_param("categories", "general"))
        .respond_with(ResponseTemplate::new(200).set_body_json(sample_searxng_body))
        .expect(1) // Second request MUST be served from moka cache!
        .mount(&mock_server)
        .await;

    let app = build_test_app(
        vec![Url::parse(&mock_server.uri()).unwrap()],
        vec!["secret-token-123".into()],
        60,
    );

    // 1. Unauthorized without API key
    let req_unauth = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/search")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"query":"rust mcp"}"#))
        .unwrap();
    let resp_unauth = app.clone().oneshot(req_unauth).await.unwrap();
    assert_eq!(resp_unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. Authorized with X-API-Key (cache miss)
    let req_ok = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/search")
        .header("content-type", "application/json")
        .header("x-api-key", "secret-token-123")
        .body(Body::from(r#"{"q":"rust mcp","num":5}"#))
        .unwrap();
    let resp_ok = app.clone().oneshot(req_ok).await.unwrap();
    assert_eq!(resp_ok.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(resp_ok.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["cached"], false);
    assert_eq!(json["total_returned"], 1);
    assert_eq!(json["results"][0]["title"], "rmcp - Rust MCP SDK");
    assert_eq!(json["answers"][0], "rmcp is the official Rust SDK");
    assert_eq!(json["infoboxes"][0]["title"], "Model Context Protocol");
    assert_eq!(json["unresponsive_engines"][0], "google");

    // 3. Authorized with Bearer token (same query -> cache hit!)
    let req_cached = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/search")
        .header("content-type", "application/json")
        .header("authorization", "Bearer secret-token-123")
        .body(Body::from(r#"{"query":"rust mcp","limit":5}"#))
        .unwrap();
    let resp_cached = app.oneshot(req_cached).await.unwrap();
    assert_eq!(resp_cached.status(), StatusCode::OK);

    let bytes2 = axum::body::to_bytes(resp_cached.into_body(), usize::MAX)
        .await
        .unwrap();
    let json2: Value = serde_json::from_slice(&bytes2).unwrap();
    assert_eq!(json2["cached"], true);
}

#[tokio::test]
async fn searxng_failover_switches_to_backup_instance() {
    let primary = MockServer::start().await;
    let backup = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/search"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&primary)
        .await;

    Mock::given(method("GET"))
        .and(path("/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "query": "oracle cloud",
            "results": [
                {
                    "url": "https://www.oracle.com/cloud/",
                    "title": "Oracle Cloud Infrastructure",
                    "content": "Cloud platform",
                    "engine": "brave"
                }
            ]
        })))
        .mount(&backup)
        .await;

    let app = build_test_app(
        vec![
            Url::parse(&primary.uri()).unwrap(),
            Url::parse(&backup.uri()).unwrap(),
        ],
        vec![],
        60,
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/search")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"query":"oracle cloud"}"#))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["results"][0]["title"], "Oracle Cloud Infrastructure");
}

#[tokio::test]
async fn fetch_endpoint_blocks_oci_imds_ssrf() {
    let mock_server = MockServer::start().await;
    let app = build_test_app(
        vec![Url::parse(&mock_server.uri()).unwrap()],
        vec!["k".into()],
        60,
    );

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/fetch")
        .header("content-type", "application/json")
        .header("x-api-key", "k")
        .body(Body::from(
            r#"{"url":"http://169.254.169.254/opc/v2/instance/"}"#,
        ))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rate_limiter_enforces_limit() {
    let mock_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "query": "test",
            "results": []
        })))
        .mount(&mock_server)
        .await;

    let app = build_test_app(
        vec![Url::parse(&mock_server.uri()).unwrap()],
        vec![],
        2, // Only 2 requests/min allowed
    );

    for expected in [
        StatusCode::OK,
        StatusCode::OK,
        StatusCode::TOO_MANY_REQUESTS,
    ] {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/search")
            .header("content-type", "application/json")
            .header("x-forwarded-for", "203.0.113.10")
            .body(Body::from(r#"{"query":"test"}"#))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), expected);
    }
}

#[tokio::test]
async fn healthz_is_accessible_without_api_key() {
    let mock_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/healthz"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&mock_server)
        .await;

    let app = build_test_app(
        vec![Url::parse(&mock_server.uri()).unwrap()],
        vec!["strict-key".into()],
        60,
    );

    let req = Request::builder()
        .method(Method::GET)
        .uri("/healthz")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["upstream_searxng"], "ok");
}

#[tokio::test]
async fn mcp_streamable_http_requires_auth_and_initializes() {
    let mock_server = MockServer::start().await;
    let app = build_test_app(
        vec![Url::parse(&mock_server.uri()).unwrap()],
        vec!["mcp-key-999".into()],
        60,
    );

    let init_payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": {
                "name": "test-client",
                "version": "0.1.0"
            }
        }
    });

    // Without key -> 401
    let req_no_auth = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(Body::from(init_payload.to_string()))
        .unwrap();
    let resp_no_auth = app.clone().oneshot(req_no_auth).await.unwrap();
    assert_eq!(resp_no_auth.status(), StatusCode::UNAUTHORIZED);

    // With valid Bearer key and allowed custom public Host -> 200 OK
    let req_init = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header("host", "search.example.com")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("authorization", "Bearer mcp-key-999")
        .body(Body::from(init_payload.to_string()))
        .unwrap();
    let resp_init = app.oneshot(req_init).await.unwrap();
    let status = resp_init.status();
    let has_session = resp_init.headers().contains_key("mcp-session-id");
    let body_bytes = axum::body::to_bytes(resp_init.into_body(), usize::MAX)
        .await
        .unwrap();
    let body_text = String::from_utf8_lossy(&body_bytes);
    assert_eq!(status, StatusCode::OK, "unexpected response: {body_text}");
    assert!(
        has_session,
        "missing mcp-session-id header; body: {body_text}"
    );
}
