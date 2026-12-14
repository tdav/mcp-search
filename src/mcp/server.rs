use rmcp::{ServerHandler, handler::server::wrapper::Parameters, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::{
    models::{
        fetch::{DEFAULT_FETCH_MAX_CHARS, FetchRequest},
        search::{SafeSearch, SearchCategory, SearchQuery, TimeRange},
    },
    service::search_service::SearchService,
};

#[derive(Clone)]
pub struct McpSearchServer {
    service: SearchService,
}

impl McpSearchServer {
    pub fn new(service: SearchService) -> Self {
        Self { service }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WebSearchParams {
    /// Search query string (supports search operators like `site:rust-lang.org`).
    pub query: String,
    /// Maximum number of results to return (1..=50, default: 10).
    pub limit: Option<usize>,
    /// Pagination page number (1..=20, default: 1).
    pub page: Option<u32>,
    /// Language code, e.g. `en`, `ru`, `de`, `all`.
    pub language: Option<String>,
    /// Optional recency filter: `day`, `month`, or `year`.
    pub time_range: Option<TimeRange>,
    /// SafeSearch level: `off`, `moderate` (default), or `strict`.
    pub safesearch: Option<SafeSearch>,
    /// Optional explicit SearXNG engine names, e.g. `["duckduckgo", "wikipedia"]`.
    pub engines: Option<Vec<String>>,
    /// Optional category override: `web` (default), `it`, `science`.
    pub category: Option<SearchCategory>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NewsSearchParams {
    /// News search query string.
    pub query: String,
    /// Maximum number of news articles to return (1..=50, default: 10).
    pub limit: Option<usize>,
    /// Pagination page number (1..=20, default: 1).
    pub page: Option<u32>,
    /// Language code, e.g. `en`, `ru`.
    pub language: Option<String>,
    /// Recency filter: `day`, `month`, or `year`.
    pub time_range: Option<TimeRange>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImageSearchParams {
    /// Image search query string.
    pub query: String,
    /// Maximum number of images to return (1..=50, default: 10).
    pub limit: Option<usize>,
    /// Pagination page number (1..=20, default: 1).
    pub page: Option<u32>,
    /// SafeSearch level: `off`, `moderate` (default), or `strict`.
    pub safesearch: Option<SafeSearch>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VideoSearchParams {
    /// Video search query string.
    pub query: String,
    /// Maximum number of videos to return (1..=50, default: 10).
    pub limit: Option<usize>,
    /// Pagination page number (1..=20, default: 1).
    pub page: Option<u32>,
    /// Language code, e.g. `en`, `ru`.
    pub language: Option<String>,
    /// Recency filter: `day`, `month`, or `year`.
    pub time_range: Option<TimeRange>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FetchPageParams {
    /// Public HTTP/HTTPS URL to fetch and extract as clean Markdown.
    pub url: String,
    /// Maximum number of characters to return (200..=50000, default: 12000).
    pub max_chars: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchAndReadParams {
    /// Search query string.
    pub query: String,
    /// Number of top search results to fetch and convert to Markdown (1..=5, default: 3).
    pub read_top: Option<usize>,
    /// Maximum characters extracted per fetched page (200..=50000, default: 6000).
    pub max_chars_per_page: Option<usize>,
    /// Language code, e.g. `en`, `ru`.
    pub language: Option<String>,
    /// Recency filter: `day`, `month`, or `year`.
    pub time_range: Option<TimeRange>,
}

#[tool_router]
impl McpSearchServer {
    #[tool(
        description = "Search the web using self-hosted SearXNG. Returns structured organic results, instant answers, infoboxes, and suggestions (similar to Serper.dev and Brave Web Search)."
    )]
    async fn web_search(
        &self,
        Parameters(p): Parameters<WebSearchParams>,
    ) -> Result<String, String> {
        let query = SearchQuery {
            query: p.query,
            category: p.category.unwrap_or(SearchCategory::Web),
            limit: p.limit.unwrap_or(10),
            page: p.page.unwrap_or(1),
            language: p.language,
            time_range: p.time_range,
            safesearch: p.safesearch.unwrap_or_default(),
            engines: p.engines,
        };

        let resp = self
            .service
            .search(query)
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_string_pretty(&resp).map_err(|e| e.to_string())
    }

    #[tool(
        description = "Search recent news articles across global publishers with optional time_range filtering."
    )]
    async fn news_search(
        &self,
        Parameters(p): Parameters<NewsSearchParams>,
    ) -> Result<String, String> {
        let query = SearchQuery {
            query: p.query,
            category: SearchCategory::News,
            limit: p.limit.unwrap_or(10),
            page: p.page.unwrap_or(1),
            language: p.language,
            time_range: p.time_range,
            safesearch: SafeSearch::Moderate,
            engines: None,
        };

        let resp = self
            .service
            .search(query)
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_string_pretty(&resp).map_err(|e| e.to_string())
    }

    #[tool(description = "Search web images and return image URLs, thumbnails, and source links.")]
    async fn image_search(
        &self,
        Parameters(p): Parameters<ImageSearchParams>,
    ) -> Result<String, String> {
        let query = SearchQuery {
            query: p.query,
            category: SearchCategory::Images,
            limit: p.limit.unwrap_or(10),
            page: p.page.unwrap_or(1),
            language: None,
            time_range: None,
            safesearch: p.safesearch.unwrap_or_default(),
            engines: None,
        };

        let resp = self
            .service
            .search(query)
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_string_pretty(&resp).map_err(|e| e.to_string())
    }

    #[tool(
        description = "Search videos across the web with metadata such as duration and thumbnails."
    )]
    async fn video_search(
        &self,
        Parameters(p): Parameters<VideoSearchParams>,
    ) -> Result<String, String> {
        let query = SearchQuery {
            query: p.query,
            category: SearchCategory::Videos,
            limit: p.limit.unwrap_or(10),
            page: p.page.unwrap_or(1),
            language: p.language,
            time_range: p.time_range,
            safesearch: SafeSearch::Moderate,
            engines: None,
        };

        let resp = self
            .service
            .search(query)
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_string_pretty(&resp).map_err(|e| e.to_string())
    }

    #[tool(
        description = "Fetch a public web page and extract its main content as clean Markdown (SSRF-protected). Useful for reading full documentation or articles found via search."
    )]
    async fn fetch_page(
        &self,
        Parameters(p): Parameters<FetchPageParams>,
    ) -> Result<String, String> {
        let req = FetchRequest {
            url: p.url,
            max_chars: p.max_chars.unwrap_or(DEFAULT_FETCH_MAX_CHARS),
        };

        let resp = self
            .service
            .fetch_page(req)
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_string_pretty(&resp).map_err(|e| e.to_string())
    }

    #[tool(
        description = "Search the web and concurrently fetch clean Markdown from the top results in a single call (LLM Context / RAG helper similar to Brave LLM Context)."
    )]
    async fn search_and_read(
        &self,
        Parameters(p): Parameters<SearchAndReadParams>,
    ) -> Result<String, String> {
        let read_top = p.read_top.unwrap_or(3).clamp(1, 5);
        let query = SearchQuery {
            query: p.query,
            category: SearchCategory::Web,
            limit: read_top.max(5),
            page: 1,
            language: p.language,
            time_range: p.time_range,
            safesearch: SafeSearch::Moderate,
            engines: None,
        };

        let resp = self
            .service
            .search_and_read(query, read_top, p.max_chars_per_page.unwrap_or(6_000))
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_string_pretty(&resp).map_err(|e| e.to_string())
    }
}

#[tool_handler]
impl ServerHandler for McpSearchServer {}
