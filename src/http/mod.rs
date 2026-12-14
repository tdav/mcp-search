pub mod auth;
pub mod routes;

use axum::{
    Router, middleware,
    routing::{get, post},
};
use rmcp::transport::{
    StreamableHttpServerConfig,
    streamable_http_server::{session::local::LocalSessionManager, tower::StreamableHttpService},
};
use tokio_util::sync::CancellationToken;
use tower_http::{cors::CorsLayer, limit::RequestBodyLimitLayer, trace::TraceLayer};

use crate::{
    http::auth::{SecurityState, auth_and_rate_limit_middleware},
    mcp::server::McpSearchServer,
    service::search_service::SearchService,
};

pub fn build_router(
    service: SearchService,
    api_keys: Vec<String>,
    allowed_hosts: Vec<String>,
    rate_limit_per_min: u32,
    ct: CancellationToken,
) -> Router {
    let mcp_service_factory_state = service.clone();
    let mut mcp_config = StreamableHttpServerConfig::default().with_cancellation_token(ct);
    if !allowed_hosts.is_empty() {
        mcp_config = mcp_config.with_allowed_hosts(allowed_hosts);
    }
    let mcp_service = StreamableHttpService::new(
        move || Ok(McpSearchServer::new(mcp_service_factory_state.clone())),
        LocalSessionManager::default().into(),
        mcp_config,
    );

    let security_state = SecurityState::new(api_keys, rate_limit_per_min);

    let protected = Router::new()
        .nest_service("/mcp", mcp_service)
        .route("/api/v1/search", post(routes::api_web_search))
        .route("/api/v1/news", post(routes::api_news_search))
        .route("/api/v1/images", post(routes::api_image_search))
        .route("/api/v1/videos", post(routes::api_video_search))
        .route("/api/v1/fetch", post(routes::api_fetch_page))
        .route("/api/v1/search-and-read", post(routes::api_search_and_read))
        .with_state(service.clone())
        .layer(middleware::from_fn_with_state(
            security_state,
            auth_and_rate_limit_middleware,
        ));

    Router::new()
        .route("/healthz", get(routes::healthz))
        .with_state(service)
        .merge(protected)
        .layer(RequestBodyLimitLayer::new(1024 * 1024)) // 1 MiB max incoming request body
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
}
