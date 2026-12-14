pub mod searxng;

use async_trait::async_trait;

use crate::{
    error::AppError,
    models::search::{SearchQuery, SearchResponse},
};

#[async_trait]
pub trait SearchProvider: Send + Sync {
    async fn search(&self, query: &SearchQuery) -> Result<SearchResponse, AppError>;
    async fn health_check(&self) -> Result<(), AppError>;
}
