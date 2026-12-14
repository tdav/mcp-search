use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchCategory {
    #[default]
    Web,
    News,
    Images,
    Videos,
    It,
    Science,
}

impl SearchCategory {
    pub fn as_searxng_category(self) -> &'static str {
        match self {
            Self::Web => "general",
            Self::News => "news",
            Self::Images => "images",
            Self::Videos => "videos",
            Self::It => "it",
            Self::Science => "science",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TimeRange {
    Day,
    Month,
    Year,
}

impl TimeRange {
    pub fn as_searxng_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum SafeSearch {
    Off,
    #[default]
    Moderate,
    Strict,
}

impl SafeSearch {
    pub fn as_searxng_level(self) -> &'static str {
        match self {
            Self::Off => "0",
            Self::Moderate => "1",
            Self::Strict => "2",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SearchQuery {
    pub query: String,
    pub category: SearchCategory,
    pub limit: usize,
    pub page: u32,
    pub language: Option<String>,
    pub time_range: Option<TimeRange>,
    pub safesearch: SafeSearch,
    pub engines: Option<Vec<String>>,
}

impl SearchQuery {
    pub fn validate(&self) -> Result<(), AppError> {
        let trimmed = self.query.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput("query cannot be empty".into()));
        }
        if trimmed.len() > 512 {
            return Err(AppError::InvalidInput(
                "query exceeds maximum length of 512 characters".into(),
            ));
        }
        if self.page == 0 || self.page > 20 {
            return Err(AppError::InvalidInput(
                "page must be between 1 and 20".into(),
            ));
        }
        if self.limit == 0 || self.limit > 50 {
            return Err(AppError::InvalidInput(
                "limit must be between 1 and 50".into(),
            ));
        }
        Ok(())
    }

    pub fn normalized(&self) -> Self {
        let mut copy = self.clone();
        copy.query = self.query.trim().to_string();
        copy.language = self
            .language
            .as_ref()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty());
        copy.engines = self.engines.as_ref().map(|list| {
            let mut normalized: Vec<String> = list
                .iter()
                .map(|e| e.trim().to_lowercase())
                .filter(|e| !e.is_empty())
                .collect();
            normalized.sort();
            normalized.dedup();
            normalized
        });
        if copy.engines.as_ref().is_some_and(Vec::is_empty) {
            copy.engines = None;
        }
        copy
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub engines: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub img_src: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Infobox {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub category: SearchCategory,
    pub page: u32,
    pub total_returned: usize,
    pub results: Vec<SearchResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub infoboxes: Vec<Infobox>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corrections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresponsive_engines: Vec<String>,
    pub cached: bool,
}
