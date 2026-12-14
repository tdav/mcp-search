use std::{net::SocketAddr, time::Duration};

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TransportMode {
    /// Run Axum HTTP server exposing /mcp (Streamable HTTP) and /api/v1/* (REST JSON API)
    Http,
    /// Run MCP server over standard input/output (local CLI mode)
    Stdio,
}

#[derive(Debug, Clone, Parser)]
#[command(
    name = "mcp-search",
    version,
    about = "Autonomous MCP & REST Web Search server in Rust backed by SearXNG"
)]
pub struct CliArgs {
    /// Transport mode: http (MCP Streamable HTTP + REST API) or stdio (local MCP)
    #[arg(long, env = "MCP_TRANSPORT", value_enum, default_value_t = TransportMode::Http)]
    pub transport: TransportMode,

    /// HTTP bind address (e.g. 127.0.0.1:8080)
    #[arg(long, env = "MCP_BIND_ADDR", default_value = "127.0.0.1:8080")]
    pub bind_addr: SocketAddr,

    /// Comma-separated list of API keys for X-API-Key / Bearer authentication
    #[arg(long, env = "MCP_API_KEYS", value_delimiter = ',', default_value = "")]
    pub api_keys: Vec<String>,

    /// Comma-separated allowed Host headers for /mcp (required for public domains on Oracle Cloud)
    #[arg(
        long,
        env = "MCP_ALLOWED_HOSTS",
        value_delimiter = ',',
        default_value = ""
    )]
    pub allowed_hosts: Vec<String>,

    /// Comma-separated SearXNG upstream base URLs (tried in order for failover)
    #[arg(
        long,
        env = "SEARXNG_URLS",
        value_delimiter = ',',
        default_value = "http://127.0.0.1:8888"
    )]
    pub searxng_urls: Vec<String>,

    /// Optional outbound proxy URL (http://, https://, socks5h://)
    #[arg(long, env = "OUTBOUND_PROXY")]
    pub outbound_proxy: Option<String>,

    /// In-memory cache TTL in seconds
    #[arg(long, env = "CACHE_TTL_SECS", default_value_t = 300)]
    pub cache_ttl_secs: u64,

    /// Maximum cached search responses
    #[arg(long, env = "CACHE_MAX_ENTRIES", default_value_t = 2000)]
    pub cache_max_entries: u64,

    /// Max HTTP requests per minute per client IP (0 disables rate limiting)
    #[arg(long, env = "RATE_LIMIT_PER_MIN", default_value_t = 60)]
    pub rate_limit_per_min: u32,

    /// Search upstream timeout in seconds
    #[arg(long, env = "SEARCH_TIMEOUT_SECS", default_value_t = 15)]
    pub search_timeout_secs: u64,

    /// Web page fetch timeout in seconds
    #[arg(long, env = "FETCH_TIMEOUT_SECS", default_value_t = 12)]
    pub fetch_timeout_secs: u64,

    /// Maximum HTML response size in bytes for page fetching
    #[arg(long, env = "FETCH_MAX_BYTES", default_value_t = 2 * 1024 * 1024)]
    pub fetch_max_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub transport: TransportMode,
    pub bind_addr: SocketAddr,
    pub api_keys: Vec<String>,
    pub allowed_hosts: Vec<String>,
    pub searxng_urls: Vec<Url>,
    pub outbound_proxy: Option<String>,
    pub cache_ttl: Duration,
    pub cache_max_entries: u64,
    pub rate_limit_per_min: u32,
    pub search_timeout: Duration,
    pub fetch_timeout: Duration,
    pub fetch_max_bytes: usize,
}

impl AppConfig {
    pub fn from_cli(args: CliArgs) -> Result<Self> {
        let api_keys: Vec<String> = args
            .api_keys
            .into_iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect();

        let allowed_hosts: Vec<String> = args
            .allowed_hosts
            .into_iter()
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .collect();

        let searxng_urls: Vec<Url> = args
            .searxng_urls
            .into_iter()
            .map(|raw| raw.trim().to_string())
            .filter(|raw| !raw.is_empty())
            .map(|raw| {
                Url::parse(&raw).with_context(|| format!("invalid SEARXNG_URLS entry: '{raw}'"))
            })
            .collect::<Result<Vec<_>>>()?;

        if searxng_urls.is_empty() {
            anyhow::bail!("SEARXNG_URLS must contain at least one valid URL");
        }

        let outbound_proxy = args
            .outbound_proxy
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty());

        Ok(Self {
            transport: args.transport,
            bind_addr: args.bind_addr,
            api_keys,
            allowed_hosts,
            searxng_urls,
            outbound_proxy,
            cache_ttl: Duration::from_secs(args.cache_ttl_secs),
            cache_max_entries: args.cache_max_entries,
            rate_limit_per_min: args.rate_limit_per_min,
            search_timeout: Duration::from_secs(args.search_timeout_secs),
            fetch_timeout: Duration::from_secs(args.fetch_timeout_secs),
            fetch_max_bytes: args.fetch_max_bytes.max(16 * 1024),
        })
    }
}
