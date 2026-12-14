use serde::{Deserialize, Serialize};

use crate::error::AppError;

pub const DEFAULT_FETCH_MAX_CHARS: usize = 12_000;
pub const HARD_MAX_FETCH_CHARS: usize = 50_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchRequest {
    pub url: String,
    #[serde(default = "default_max_chars")]
    pub max_chars: usize,
}

fn default_max_chars() -> usize {
    DEFAULT_FETCH_MAX_CHARS
}

impl FetchRequest {
    pub fn validate(&self) -> Result<(), AppError> {
        let trimmed = self.url.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput("url cannot be empty".into()));
        }
        if self.max_chars < 200 || self.max_chars > HARD_MAX_FETCH_CHARS {
            return Err(AppError::InvalidInput(format!(
                "max_chars must be between 200 and {HARD_MAX_FETCH_CHARS}"
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchResponse {
    pub url: String,
    pub final_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub content_markdown: String,
    pub truncated: bool,
    pub char_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchAndReadItem {
    pub title: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetch_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchAndReadResponse {
    pub query: String,
    pub items: Vec<SearchAndReadItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<String>,
}
