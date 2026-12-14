use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};

use crate::{
    error::AppError,
    models::{
        fetch::{DEFAULT_FETCH_MAX_CHARS, FetchRequest, FetchResponse, SearchAndReadResponse},
        search::{SafeSearch, SearchCategory, SearchQuery, SearchResponse, TimeRange},
    },
    service::search_service::SearchService,
};

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub upstream_searxng: &'static str,
    pub version: &'static str,
}

pub async fn healthz(State(service): State<SearchService>) -> Json<HealthResponse> {
    let upstream = match service.health_check().await {
        Ok(()) => "ok",
        Err(_) => "degraded",
    };

    Json(HealthResponse {
        status: "ok",
        upstream_searxng: upstream,
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[derive(Debug, Deserialize)]
pub struct ApiSearchRequest {
    /// Search query (also accepts Serper-compatible `q` alias).
    #[serde(alias = "q")]
    pub query: String,
    #[serde(default = "default_limit", alias = "num", alias = "count")]
    pub limit: usize,
    #[serde(default = "default_page")]
    pub page: u32,
    #[serde(alias = "hl", alias = "search_lang")]
    pub language: Option<String>,
    pub time_range: Option<TimeRange>,
    #[serde(default)]
    pub safesearch: SafeSearch,
    pub engines: Option<Vec<String>>,
    pub category: Option<SearchCategory>,
}

fn default_limit() -> usize {
    10
}

fn default_page() -> u32 {
    1
}

impl ApiSearchRequest {
    fn into_query(self, forced_category: Option<SearchCategory>) -> SearchQuery {
        SearchQuery {
            query: self.query,
            category: forced_category
                .or(self.category)
                .unwrap_or(SearchCategory::Web),
            limit: self.limit,
            page: self.page,
            language: self.language,
            time_range: self.time_range,
            safesearch: self.safesearch,
            engines: self.engines,
        }
    }
}

pub async fn api_web_search(
    State(service): State<SearchService>,
    Json(payload): Json<ApiSearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    let resp = service.search(payload.into_query(None)).await?;
    Ok(Json(resp))
}

pub async fn api_news_search(
    State(service): State<SearchService>,
    Json(payload): Json<ApiSearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    let resp = service
        .search(payload.into_query(Some(SearchCategory::News)))
        .await?;
    Ok(Json(resp))
}

pub async fn api_image_search(
    State(service): State<SearchService>,
    Json(payload): Json<ApiSearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    let resp = service
        .search(payload.into_query(Some(SearchCategory::Images)))
        .await?;
    Ok(Json(resp))
}

pub async fn api_video_search(
    State(service): State<SearchService>,
    Json(payload): Json<ApiSearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    let resp = service
        .search(payload.into_query(Some(SearchCategory::Videos)))
        .await?;
    Ok(Json(resp))
}

#[derive(Debug, Deserialize)]
pub struct ApiFetchRequest {
    pub url: String,
    pub max_chars: Option<usize>,
}

pub async fn api_fetch_page(
    State(service): State<SearchService>,
    Json(payload): Json<ApiFetchRequest>,
) -> Result<Json<FetchResponse>, AppError> {
    let req = FetchRequest {
        url: payload.url,
        max_chars: payload.max_chars.unwrap_or(DEFAULT_FETCH_MAX_CHARS),
    };
    let resp = service.fetch_page(req).await?;
    Ok(Json(resp))
}

#[derive(Debug, Deserialize)]
pub struct ApiSearchAndReadRequest {
    #[serde(alias = "q")]
    pub query: String,
    #[serde(default = "default_read_top")]
    pub read_top: usize,
    #[serde(default = "default_chars_per_page")]
    pub max_chars_per_page: usize,
    pub language: Option<String>,
    pub time_range: Option<TimeRange>,
}

fn default_read_top() -> usize {
    3
}

fn default_chars_per_page() -> usize {
    6_000
}

pub async fn api_search_and_read(
    State(service): State<SearchService>,
    Json(payload): Json<ApiSearchAndReadRequest>,
) -> Result<Json<SearchAndReadResponse>, AppError> {
    let query = SearchQuery {
        query: payload.query,
        category: SearchCategory::Web,
        limit: payload.read_top.clamp(1, 5).max(5),
        page: 1,
        language: payload.language,
        time_range: payload.time_range,
        safesearch: SafeSearch::Moderate,
        engines: None,
    };

    let resp = service
        .search_and_read(query, payload.read_top, payload.max_chars_per_page)
        .await?;
    Ok(Json(resp))
}
