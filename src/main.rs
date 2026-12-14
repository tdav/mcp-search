use std::sync::Arc;

use anyhow::{Context, Result};
use clap::Parser;
use rmcp::ServiceExt;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use tracing_subscriber::{EnvFilter, fmt};

use mcp_search::{
    config::{AppConfig, CliArgs, TransportMode},
    fetcher::PageFetcher,
    http::build_router,
    mcp::server::McpSearchServer,
    provider::searxng::SearxngProvider,
    service::search_service::SearchService,
};

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();

    // Always write logs to stderr so stdio MCP JSON-RPC traffic on stdout is never corrupted.
    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("mcp_search=info"));
    fmt()
        .with_env_filter(env_filter)
        .with_writer(std::io::stderr)
        .init();

    let args = CliArgs::parse();
    let config = AppConfig::from_cli(args)?;

    let provider = Arc::new(
        SearxngProvider::new(
            config.searxng_urls.clone(),
            config.search_timeout,
            config.outbound_proxy.as_deref(),
        )
        .context("failed to initialize SearxngProvider")?,
    );

    let fetcher = PageFetcher::new(
        config.fetch_timeout,
        config.fetch_max_bytes,
        config.outbound_proxy.as_deref(),
    )
    .context("failed to initialize PageFetcher")?;

    let search_service = SearchService::new(
        provider,
        fetcher,
        config.cache_ttl,
        config.cache_max_entries,
    );

    match config.transport {
        TransportMode::Stdio => {
            info!("starting mcp-search in stdio MCP mode");
            let server = McpSearchServer::new(search_service);
            let running = server
                .serve(rmcp::transport::stdio())
                .await
                .context("failed to start stdio MCP server")?;
            running.waiting().await?;
        }
        TransportMode::Http => {
            if config.api_keys.is_empty() {
                warn!(
                    "MCP_API_KEYS is empty — authentication is DISABLED! Set MCP_API_KEYS before exposing on Oracle Cloud."
                );
            }

            let ct = CancellationToken::new();
            let router = build_router(
                search_service,
                config.api_keys.clone(),
                config.allowed_hosts.clone(),
                config.rate_limit_per_min,
                ct.child_token(),
            );

            let listener = tokio::net::TcpListener::bind(config.bind_addr)
                .await
                .with_context(|| format!("failed to bind to {}", config.bind_addr))?;

            info!(
                bind_addr = %config.bind_addr,
                searxng_count = config.searxng_urls.len(),
                "mcp-search HTTP server listening (MCP: /mcp, REST: /api/v1/*, Health: /healthz)"
            );

            let shutdown_ct = ct.clone();
            tokio::spawn(async move {
                wait_for_shutdown_signal().await;
                info!("shutdown signal received, draining connections");
                shutdown_ct.cancel();
            });

            axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    ct.cancelled().await;
                })
                .await
                .context("HTTP server exited with error")?;
        }
    }

    Ok(())
}

async fn wait_for_shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
