pub mod ssrf;

use std::{sync::Arc, time::Duration};

use reqwest::{Client, Proxy, redirect::Policy};
use scraper::{Html, Selector};
use url::Url;

use crate::{
    error::AppError,
    fetcher::ssrf::{SafeDnsResolver, validate_url_ssrf},
    models::fetch::{FetchRequest, FetchResponse},
};

const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone)]
pub struct PageFetcher {
    client: Client,
    max_bytes: usize,
    enforce_ssrf: bool,
}

impl PageFetcher {
    pub fn new(
        timeout: Duration,
        max_bytes: usize,
        outbound_proxy: Option<&str>,
    ) -> Result<Self, AppError> {
        Self::build(timeout, max_bytes, outbound_proxy, true)
    }

    /// Creates a fetcher without SSRF blocking (for local wiremock tests only).
    #[cfg(test)]
    pub fn new_unrestricted_for_test(
        timeout: Duration,
        max_bytes: usize,
    ) -> Result<Self, AppError> {
        Self::build(timeout, max_bytes, None, false)
    }

    fn build(
        timeout: Duration,
        max_bytes: usize,
        outbound_proxy: Option<&str>,
        enforce_ssrf: bool,
    ) -> Result<Self, AppError> {
        let mut builder = Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(5))
            .redirect(Policy::none())
            .user_agent(
                "Mozilla/5.0 (compatible; mcp-search/0.1; +https://modelcontextprotocol.io)",
            );

        if enforce_ssrf {
            builder = builder.dns_resolver(Arc::new(SafeDnsResolver));
        }

        if let Some(proxy_url) = outbound_proxy {
            let proxy = Proxy::all(proxy_url)
                .map_err(|e| AppError::Internal(format!("invalid OUTBOUND_PROXY: {e}")))?;
            builder = builder.proxy(proxy);
        }

        let client = builder
            .build()
            .map_err(|e| AppError::Internal(format!("failed to build page fetcher client: {e}")))?;

        Ok(Self {
            client,
            max_bytes,
            enforce_ssrf,
        })
    }

    pub async fn fetch_markdown(&self, req: &FetchRequest) -> Result<FetchResponse, AppError> {
        req.validate()?;

        let mut current_url = if self.enforce_ssrf {
            validate_url_ssrf(&req.url).await?
        } else {
            Url::parse(req.url.trim())
                .map_err(|e| AppError::InvalidInput(format!("invalid URL: {e}")))?
        };

        let mut redirects = 0;
        let response = loop {
            let resp = self
                .client
                .get(current_url.clone())
                .header(
                    "Accept",
                    "text/html,application/xhtml+xml,text/plain,text/markdown;q=0.9,*/*;q=0.1",
                )
                .send()
                .await
                .map_err(|e| AppError::PageFetch(format!("failed to fetch {current_url}: {e}")))?;

            if resp.status().is_redirection() {
                redirects += 1;
                if redirects > MAX_REDIRECTS {
                    return Err(AppError::PageFetch("too many redirects".into()));
                }
                let location = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| {
                        AppError::PageFetch("redirect response missing Location header".into())
                    })?;

                let next_url = current_url
                    .join(location)
                    .map_err(|e| AppError::PageFetch(format!("invalid redirect URL: {e}")))?;

                current_url = if self.enforce_ssrf {
                    validate_url_ssrf(next_url.as_str()).await?
                } else {
                    next_url
                };
                continue;
            }

            if !resp.status().is_success() {
                return Err(AppError::PageFetch(format!(
                    "target returned HTTP {}",
                    resp.status()
                )));
            }

            break resp;
        };

        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("text/html")
            .to_lowercase();

        if !(content_type.contains("text/")
            || content_type.contains("application/xhtml")
            || content_type.contains("application/json")
            || content_type.contains("application/xml"))
        {
            return Err(AppError::PageFetch(format!(
                "unsupported content-type '{content_type}'"
            )));
        }

        let mut bytes = Vec::new();
        let mut response = response;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| AppError::PageFetch(format!("error reading body: {e}")))?
        {
            if bytes.len() + chunk.len() > self.max_bytes {
                let remaining = self.max_bytes.saturating_sub(bytes.len());
                bytes.extend_from_slice(&chunk[..remaining]);
                break;
            }
            bytes.extend_from_slice(&chunk);
        }

        let raw_text = String::from_utf8_lossy(&bytes).into_owned();
        let (title, markdown) = if content_type.contains("html") {
            extract_html_to_markdown(&raw_text)
        } else {
            (None, raw_text)
        };

        let cleaned = normalize_whitespace(&markdown);
        let (final_markdown, truncated) = truncate_chars(&cleaned, req.max_chars);
        let char_count = final_markdown.chars().count();

        Ok(FetchResponse {
            url: req.url.clone(),
            final_url: current_url.to_string(),
            title,
            content_markdown: final_markdown,
            truncated,
            char_count,
        })
    }
}

fn extract_html_to_markdown(html: &str) -> (Option<String>, String) {
    let document = Html::parse_document(html);

    let title = Selector::parse("title")
        .ok()
        .and_then(|sel| document.select(&sel).next())
        .map(|el| el.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty());

    // Prefer semantic main content containers when present
    let target_html = ["main", "article", "[role=\"main\"]", "body"]
        .iter()
        .find_map(|sel_str| {
            Selector::parse(sel_str)
                .ok()
                .and_then(|sel| document.select(&sel).next())
                .map(|el| el.html())
        })
        .unwrap_or_else(|| html.to_string());

    let converter = htmd::HtmlToMarkdown::builder()
        .skip_tags(vec![
            "script", "style", "noscript", "nav", "footer", "aside", "svg", "iframe", "form",
        ])
        .build();

    let markdown = converter.convert(&target_html).unwrap_or(target_html);

    (title, markdown)
}

fn normalize_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut consecutive_blank_lines = 0usize;

    for line in input.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            consecutive_blank_lines += 1;
            if consecutive_blank_lines <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            consecutive_blank_lines = 0;
            out.push_str(trimmed);
            out.push('\n');
        }
    }

    out.trim().to_string()
}

fn truncate_chars(input: &str, max_chars: usize) -> (String, bool) {
    let mut iter = input.char_indices();
    if let Some((byte_idx, _)) = iter.nth(max_chars) {
        (input[..byte_idx].to_string(), true)
    } else {
        (input.to_string(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_main_content_and_skips_scripts() {
        let html = r#"
            <html>
              <head><title>Rust MCP Guide</title><style>body{color:red}</style></head>
              <body>
                <nav>Menu Home About</nav>
                <main>
                  <h1>Hello Rust</h1>
                  <p>Fast and safe MCP server.</p>
                  <script>alert('xss')</script>
                </main>
                <footer>Copyright 2026</footer>
              </body>
            </html>
        "#;

        let (title, md) = extract_html_to_markdown(html);
        assert_eq!(title.as_deref(), Some("Rust MCP Guide"));
        assert!(md.contains("Hello Rust"));
        assert!(md.contains("Fast and safe MCP server."));
        assert!(!md.contains("alert('xss')"));
        assert!(!md.contains("Copyright 2026"));
    }
}
