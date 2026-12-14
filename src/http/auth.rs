use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use axum::{
    extract::{Request, State},
    http::HeaderMap,
    middleware::Next,
    response::Response,
};
use moka::future::Cache;
use subtle::ConstantTimeEq;

use crate::error::AppError;

#[derive(Clone)]
pub struct SecurityState {
    api_keys: Arc<Vec<String>>,
    rate_limit_per_min: u32,
    rate_buckets: Cache<String, Arc<AtomicU32>>,
}

impl SecurityState {
    pub fn new(api_keys: Vec<String>, rate_limit_per_min: u32) -> Self {
        let rate_buckets = Cache::builder()
            .max_capacity(10_000)
            .time_to_live(Duration::from_secs(60))
            .build();

        Self {
            api_keys: Arc::new(api_keys),
            rate_limit_per_min,
            rate_buckets,
        }
    }

    fn is_authorized(&self, headers: &HeaderMap) -> bool {
        if self.api_keys.is_empty() {
            return true;
        }

        let candidate = extract_api_key(headers);
        let Some(provided) = candidate else {
            return false;
        };

        let mut matched = false;
        for expected in self.api_keys.iter() {
            if provided.len() == expected.len()
                && bool::from(provided.as_bytes().ct_eq(expected.as_bytes()))
            {
                matched = true;
            }
        }
        matched
    }

    async fn check_rate_limit(&self, client_key: &str) -> bool {
        if self.rate_limit_per_min == 0 {
            return true;
        }

        let counter = self
            .rate_buckets
            .get_with(client_key.to_string(), async {
                Arc::new(AtomicU32::new(0))
            })
            .await;

        let count = counter.fetch_add(1, Ordering::Relaxed) + 1;
        count <= self.rate_limit_per_min
    }
}

fn extract_api_key(headers: &HeaderMap) -> Option<&str> {
    if let Some(val) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }

    if let Some(auth) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let auth = auth.trim();
        if let Some(token) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }

    None
}

fn extract_client_ip(headers: &HeaderMap) -> String {
    if let Some(xff) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return xff.to_string();
    }

    if let Some(real_ip) = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return real_ip.to_string();
    }

    "unknown".to_string()
}

pub async fn auth_and_rate_limit_middleware(
    State(security): State<SecurityState>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    if !security.is_authorized(request.headers()) {
        return Err(AppError::Unauthorized);
    }

    let client_ip = extract_client_ip(request.headers());
    if !security.check_rate_limit(&client_ip).await {
        return Err(AppError::RateLimited);
    }

    Ok(next.run(request).await)
}
