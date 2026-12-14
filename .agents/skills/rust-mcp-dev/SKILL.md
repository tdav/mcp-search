---
name: rust-mcp-dev
description: >-
  Project conventions for mcp-search: rmcp 3.x Streamable HTTP and stdio MCP
  transports, Axum REST API parity, SearXNG JSON integration, SSRF-safe page
  fetching, and Oracle Cloud static binary deployment.
---

# `mcp-search` Rust & MCP Development Guide

## Architecture Conventions
- **MCP SDK**: `rmcp 3.x` with `#[tool_router]` and `#[tool_handler]`, supporting:
  - Remote **Streamable HTTP** (`StreamableHttpService`) mounted at `/mcp` on Axum.
  - Local **stdio** (`rmcp::transport::stdio()`) selected via `--transport stdio`.
- **Dual Interface**: Every core search/fetch capability is implemented once in `src/service/search_service.rs` and exposed via both MCP tools (`src/mcp/server.rs`) and REST JSON endpoints (`src/http/routes.rs`).
- **Provider Abstraction**: `SearchProvider` trait (`src/provider/mod.rs`) isolates upstream search engines. `SearxngProvider` supports multiple upstream URLs with automatic failover.
- **Caching**: Use `moka::future::Cache` keyed by normalized query parameters to reduce load on SearXNG and protect Oracle Cloud IP reputation.
- **SSRF Guard**: All outbound page fetches in `src/fetcher/` must pass `ssrf::validate_and_resolve_url` (blocking `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16` OCI IMDS, `::1`, `fc00::/7`, `fe80::/10`).

## Build & Deployment Targets (Oracle Cloud)
- Static builds use `rustls` (no OpenSSL dependency).
- OCI ARM64 Ampere A1: `aarch64-unknown-linux-musl`
- OCI AMD x86_64: `x86_64-unknown-linux-musl`
- Reverse proxies (Caddy / Nginx) **must** disable response buffering (`flush_interval -1` in Caddy, `proxy_buffering off` in Nginx) so MCP Streamable HTTP / SSE streams work without stalling.

## Verification Checklist
```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```
