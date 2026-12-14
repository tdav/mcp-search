use std::{sync::Arc, time::Duration};

use futures::future::join_all;
use moka::future::Cache;

use crate::{
    error::AppError,
    fetcher::PageFetcher,
    models::{
        fetch::{FetchRequest, FetchResponse, SearchAndReadItem, SearchAndReadResponse},
        search::{SearchQuery, SearchResponse},
    },
    provider::SearchProvider,
};

#[derive(Clone)]
pub struct SearchService {
    provider: Arc<dyn SearchProvider>,
    fetcher: PageFetcher,
    cache: Cache<SearchQuery, SearchResponse>,
}

impl SearchService {
    pub fn new(
        provider: Arc<dyn SearchProvider>,
        fetcher: PageFetcher,
        cache_ttl: Duration,
        cache_max_entries: u64,
    ) -> Self {
        let cache = Cache::builder()
            .max_capacity(cache_max_entries)
            .time_to_live(cache_ttl)
            .build();

        Self {
            provider,
            fetcher,
            cache,
        }
    }

    pub async fn search(&self, query: SearchQuery) -> Result<SearchResponse, AppError> {
        query.validate()?;
        let key = query.normalized();

        if let Some(mut cached) = self.cache.get(&key).await {
            cached.cached = true;
            return Ok(cached);
        }

        let response = self.provider.search(&key).await?;
        self.cache.insert(key, response.clone()).await;
        Ok(response)
    }

    pub async fn fetch_page(&self, req: FetchRequest) -> Result<FetchResponse, AppError> {
        self.fetcher.fetch_markdown(&req).await
    }

    /// Executes a web search and concurrently fetches clean Markdown for the top `read_top` results.
    pub async fn search_and_read(
        &self,
        query: SearchQuery,
        read_top: usize,
        max_chars_per_page: usize,
    ) -> Result<SearchAndReadResponse, AppError> {
        let read_top = read_top.clamp(1, 5);
        let search_resp = self.search(query).await?;

        let fetch_tasks = search_resp.results.into_iter().take(read_top).map(|res| {
            let fetcher = self.fetcher.clone();
            async move {
                let req = FetchRequest {
                    url: res.url.clone(),
                    max_chars: max_chars_per_page,
                };
                match fetcher.fetch_markdown(&req).await {
                    Ok(page) => SearchAndReadItem {
                        title: page.title.unwrap_or(res.title),
                        url: page.final_url,
                        snippet: res.snippet,
                        markdown: Some(page.content_markdown),
                        fetch_error: None,
                    },
                    Err(err) => SearchAndReadItem {
                        title: res.title,
                        url: res.url,
                        snippet: res.snippet,
                        markdown: None,
                        fetch_error: Some(err.to_string()),
                    },
                }
            }
        });

        let items = join_all(fetch_tasks).await;

        Ok(SearchAndReadResponse {
            query: search_resp.query,
            items,
            answers: search_resp.answers,
        })
    }

    pub async fn health_check(&self) -> Result<(), AppError> {
        self.provider.health_check().await
    }
}
