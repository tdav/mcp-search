use std::time::Duration;

use async_trait::async_trait;
use reqwest::{Client, Proxy};
use serde::Deserialize;
use tracing::{debug, warn};
use url::Url;

use crate::{
    error::AppError,
    models::search::{Infobox, SearchQuery, SearchResponse, SearchResult},
    provider::SearchProvider,
};

#[derive(Debug, Clone)]
pub struct SearxngProvider {
    client: Client,
    base_urls: Vec<Url>,
}

impl SearxngProvider {
    pub fn new(
        base_urls: Vec<Url>,
        timeout: Duration,
        outbound_proxy: Option<&str>,
    ) -> Result<Self, AppError> {
        if base_urls.is_empty() {
            return Err(AppError::Internal(
                "SearxngProvider requires at least one base URL".into(),
            ));
        }

        let mut builder = Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(5))
            .user_agent(concat!("mcp-search/", env!("CARGO_PKG_VERSION")));

        if let Some(proxy_url) = outbound_proxy {
            let proxy = Proxy::all(proxy_url)
                .map_err(|e| AppError::Internal(format!("invalid OUTBOUND_PROXY: {e}")))?;
            builder = builder.proxy(proxy);
        }

        let client = builder
            .build()
            .map_err(|e| AppError::Internal(format!("failed to build HTTP client: {e}")))?;

        Ok(Self { client, base_urls })
    }

    async fn query_instance(
        &self,
        base_url: &Url,
        query: &SearchQuery,
    ) -> Result<SearchResponse, AppError> {
        let mut endpoint = base_url
            .join("search")
            .map_err(|e| AppError::Internal(format!("invalid SearXNG base URL: {e}")))?;

        {
            let mut pairs = endpoint.query_pairs_mut();
            pairs.append_pair("q", &query.query);
            pairs.append_pair("format", "json");
            pairs.append_pair("categories", query.category.as_searxng_category());
            pairs.append_pair("pageno", &query.page.to_string());
            pairs.append_pair("safesearch", query.safesearch.as_searxng_level());

            if let Some(ref lang) = query.language {
                pairs.append_pair("language", lang);
            }
            if let Some(range) = query.time_range {
                pairs.append_pair("time_range", range.as_searxng_str());
            }
            if let Some(ref engines) = query.engines
                && !engines.is_empty()
            {
                pairs.append_pair("engines", &engines.join(","));
            }
        }

        debug!(url = %endpoint, "querying SearXNG");

        let response = self
            .client
            .get(endpoint)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| AppError::UpstreamSearch(format!("request to {base_url} failed: {e}")))?;

        let status = response.status();
        if status == reqwest::StatusCode::FORBIDDEN {
            return Err(AppError::UpstreamSearch(format!(
                "SearXNG at {base_url} returned 403 Forbidden (ensure `json` is enabled under `search.formats` in settings.yml)"
            )));
        }
        if !status.is_success() {
            return Err(AppError::UpstreamSearch(format!(
                "SearXNG at {base_url} returned HTTP {status}"
            )));
        }

        let raw: RawSearxngResponse = response.json().await.map_err(|e| {
            AppError::UpstreamSearch(format!("failed to parse SearXNG JSON from {base_url}: {e}"))
        })?;

        let results: Vec<SearchResult> = raw
            .results
            .into_iter()
            .filter(|r| !r.url.is_empty())
            .take(query.limit)
            .map(|r| SearchResult {
                title: r.title.unwrap_or_else(|| r.url.clone()),
                url: r.url,
                snippet: r.content.filter(|s| !s.trim().is_empty()),
                engine: r.engine,
                engines: r.engines,
                score: r.score,
                published_date: r.published_date.filter(|s| !s.trim().is_empty()),
                thumbnail: r
                    .thumbnail_src
                    .or(r.thumbnail)
                    .filter(|s| !s.trim().is_empty()),
                img_src: r.img_src.filter(|s| !s.trim().is_empty()),
                resolution: r.resolution.filter(|s| !s.trim().is_empty()),
                duration: r.length.or(r.duration).filter(|s| !s.trim().is_empty()),
                author: r.author.filter(|s| !s.trim().is_empty()),
            })
            .collect();

        let answers = raw
            .answers
            .into_iter()
            .filter_map(|v| match v {
                serde_json::Value::String(s) if !s.trim().is_empty() => Some(s),
                serde_json::Value::Object(map) => map
                    .get("answer")
                    .and_then(|a| a.as_str())
                    .map(ToString::to_string),
                _ => None,
            })
            .collect();

        let infoboxes = raw
            .infoboxes
            .into_iter()
            .filter_map(|ib| {
                let title = ib.infobox?;
                let first_url = ib.urls.into_iter().find_map(|u| u.url);
                Some(Infobox {
                    title,
                    content: ib.content.filter(|c| !c.trim().is_empty()),
                    url: first_url,
                    engine: ib.engine,
                })
            })
            .collect();

        let unresponsive_engines = raw
            .unresponsive_engines
            .into_iter()
            .filter_map(|entry| match entry {
                serde_json::Value::Array(arr) => arr
                    .first()
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string),
                serde_json::Value::String(s) => Some(s),
                _ => None,
            })
            .collect();

        let total_returned = results.len();

        Ok(SearchResponse {
            query: raw.query.unwrap_or_else(|| query.query.clone()),
            category: query.category,
            page: query.page,
            total_returned,
            results,
            answers,
            infoboxes,
            corrections: raw.corrections,
            suggestions: raw.suggestions,
            unresponsive_engines,
            cached: false,
        })
    }
}

#[async_trait]
impl SearchProvider for SearxngProvider {
    async fn search(&self, query: &SearchQuery) -> Result<SearchResponse, AppError> {
        let mut last_error = None;

        for base_url in &self.base_urls {
            match self.query_instance(base_url, query).await {
                Ok(resp) => return Ok(resp),
                Err(err) => {
                    warn!(base_url = %base_url, error = %err, "SearXNG instance failed, trying next if available");
                    last_error = Some(err);
                }
            }
        }

        Err(last_error
            .unwrap_or_else(|| AppError::UpstreamSearch("no SearXNG instances configured".into())))
    }

    async fn health_check(&self) -> Result<(), AppError> {
        let mut last_error = None;
        for base_url in &self.base_urls {
            let url = base_url
                .join("healthz")
                .or_else(|_| Ok::<Url, url::ParseError>(base_url.clone()))
                .map_err(|e| AppError::Internal(e.to_string()))?;

            match self
                .client
                .get(url)
                .timeout(Duration::from_secs(3))
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() || resp.status().as_u16() == 404 => {
                    // Older SearXNG versions may not have /healthz, so fallback to checking root
                    if resp.status().is_success() {
                        return Ok(());
                    }
                    if let Ok(root_resp) = self
                        .client
                        .get(base_url.clone())
                        .timeout(Duration::from_secs(3))
                        .send()
                        .await
                        && root_resp.status().is_success()
                    {
                        return Ok(());
                    }
                }
                Ok(resp) => {
                    last_error = Some(AppError::UpstreamSearch(format!(
                        "{base_url} returned HTTP {}",
                        resp.status()
                    )));
                }
                Err(err) => {
                    last_error = Some(AppError::UpstreamSearch(format!(
                        "{base_url} unreachable: {err}"
                    )));
                }
            }
        }

        Err(last_error.unwrap_or_else(|| AppError::UpstreamSearch("SearXNG unavailable".into())))
    }
}

#[derive(Debug, Deserialize)]
struct RawSearxngResponse {
    query: Option<String>,
    #[serde(default)]
    results: Vec<RawSearxngResult>,
    #[serde(default)]
    answers: Vec<serde_json::Value>,
    #[serde(default)]
    infoboxes: Vec<RawInfobox>,
    #[serde(default)]
    corrections: Vec<String>,
    #[serde(default)]
    suggestions: Vec<String>,
    #[serde(default)]
    unresponsive_engines: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct RawSearxngResult {
    #[serde(default)]
    url: String,
    title: Option<String>,
    content: Option<String>,
    engine: Option<String>,
    #[serde(default)]
    engines: Vec<String>,
    score: Option<f64>,
    #[serde(rename = "publishedDate")]
    published_date: Option<String>,
    thumbnail: Option<String>,
    thumbnail_src: Option<String>,
    img_src: Option<String>,
    resolution: Option<String>,
    length: Option<String>,
    duration: Option<String>,
    author: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawInfobox {
    infobox: Option<String>,
    content: Option<String>,
    engine: Option<String>,
    #[serde(default)]
    urls: Vec<RawInfoboxUrl>,
}

#[derive(Debug, Deserialize)]
struct RawInfoboxUrl {
    url: Option<String>,
}
