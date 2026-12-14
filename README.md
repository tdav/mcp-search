# `mcp-search` — Автономный MCP и REST сервер веб-поиска на Rust

Высокопроизводительный, полностью автономный (без платных API-ключей) **MCP-сервер и REST JSON API для поиска в интернете**, написанный на языке **Rust**. Объединяет возможности **Serper.dev** (web, news, images, videos, answers, infoboxes) и **Brave Search API** (чистые сниппеты, фильтрация свежести, **LLM Context / извлечение веб-страниц в Markdown**), используя под капотом локальный **self-hosted SearXNG**.

Оптимизирован для развёртывания на **Oracle Cloud (OCI)** (ARM64 Ampere A1 и AMD x86_64) в виде одного статического бинарника (~8 МБ, `rustls`, без OpenSSL) под управлением `systemd` за `Caddy` или `Nginx`.

---

## Сравнение возможностей

| Возможность | Serper.dev | Brave Search API | `mcp-search` (Rust + SearXNG) |
| :--- | :--- | :--- | :--- |
| **Web Search** | `POST /search` (organic, Knowledge Graph, Answer Box) | `GET /web/search` (snippets, freshness, safesearch) | MCP `web_search` + `POST /api/v1/search` (`results`, `answers`, `infoboxes`, `corrections`, `suggestions`, `engines`) |
| **News Search** | `POST /news` | `GET /news/search` | MCP `news_search` + `POST /api/v1/news` (`time_range`: `day`/`month`/`year`) |
| **Image Search** | `POST /images` | `GET /images/search` | MCP `image_search` + `POST /api/v1/images` (URL, thumbnail, resolution) |
| **Video Search** | `POST /videos` | `GET /videos/search` | MCP `video_search` + `POST /api/v1/videos` (URL, duration, thumbnail, author) |
| **LLM Context / Чтение страниц** | Нет | `/res/v1/llm/context` | MCP `fetch_page` и `search_and_read` + `POST /api/v1/fetch`, `/api/v1/search-and-read` (HTML → Markdown + **SSRF-защита**) |
| **Транспорты** | REST API | REST API | **MCP Streamable HTTP** (`/mcp`), **REST JSON API** (`/api/v1/*`), локальный **MCP `stdio`** |
| **Стоимость** | Платно | Платно / лимит | **$0 (полностью автономно)** |

---

## Архитектура

```mermaid
flowchart LR
    subgraph Clients["Клиенты"]
        MCP["AI-агенты (Antigravity, Cursor, Claude)\nMCP Streamable HTTP /mcp"]
        REST["Приложения и скрипты\nREST API /api/v1/*"]
        STDIO["Локальный CLI MCP\n(--transport stdio)"]
    end

    subgraph OCI["Oracle Cloud VM (ARM64 Ampere A1 / x86_64)"]
        Proxy["Caddy (auto-HTTPS) или Nginx\n:443 -> 127.0.0.1:8080\n(buffering off для SSE)"]

        subgraph App["mcp-search (статический Rust-бинарник, systemd)"]
            Sec["Auth (X-API-Key / Bearer)\n+ Per-IP Rate Limiter"]
            Cache["Moka In-Memory TTL Cache"]
            Router["Axum Router + rmcp 3.x\n/mcp | /api/v1/* | /healthz"]
            Prov["SearchProvider Trait\n(SearXNG + multi-URL failover)"]
            Fetch["PageFetcher (HTML -> Markdown)\n+ SafeDnsResolver SSRF Guard"]
        end

        SearXNG["SearXNG\n127.0.0.1:8888 (localhost only)\nformats: [html, json]"]
    end

    Internet["Поисковые движки и сайты\n(опционально через OUTBOUND_PROXY)"]

    MCP -->|HTTPS + API Key| Proxy
    REST -->|HTTPS + API Key| Proxy
    Proxy --> Sec --> Cache --> Router
    STDIO -.->|stdio| Router
    Router --> Prov --> SearXNG --> Internet
    Router --> Fetch --> Internet
```

---

## MCP-инструменты

Все 6 инструментов доступны как через **Streamable HTTP** (`/mcp`), так и через **`stdio`** (`mcp-search --transport stdio`):

| Инструмент | Описание | Основные параметры |
| :--- | :--- | :--- |
| `web_search` | Поиск в интернете (organic, answers, infoboxes, suggestions) | `query`, `limit` (1–50), `page` (1–20), `language`, `time_range`, `safesearch`, `engines`, `category` |
| `news_search` | Поиск свежих новостей | `query`, `limit`, `page`, `language`, `time_range` |
| `image_search` | Поиск изображений (URL, превью, разрешение) | `query`, `limit`, `page`, `safesearch` |
| `video_search` | Поиск видео (URL, длительность, автор, превью) | `query`, `limit`, `page`, `language`, `time_range` |
| `fetch_page` | Загрузка публичной веб-страницы и извлечение основного контента в Markdown (SSRF-защищённый) | `url`, `max_chars` (200–50000, по умолчанию 12000) |
| `search_and_read` | Комбо-инструмент (аналог Brave LLM Context): поиск + параллельное чтение top-N страниц в Markdown | `query`, `read_top` (1–5, по умолчанию 3), `max_chars_per_page`, `language`, `time_range` |

---

## REST JSON API

Все эндпоинты `/api/v1/*` и `/mcp` защищены ключом API через заголовок `X-API-Key: <KEY>` или `Authorization: Bearer <KEY>`.
Параметры совместимы с алиасами Serper.dev и Brave (`q` = `query`, `num`/`count` = `limit`, `hl`/`search_lang` = `language`).

| Метод и путь | Назначение | Аутентификация |
| :--- | :--- | :--- |
| `GET /healthz` | Проверка состояния сервера и доступности SearXNG | Не требуется |
| `POST /api/v1/search` | Веб-поиск | Требуется |
| `POST /api/v1/news` | Поиск новостей | Требуется |
| `POST /api/v1/images` | Поиск изображений | Требуется |
| `POST /api/v1/videos` | Поиск видео | Требуется |
| `POST /api/v1/fetch` | Извлечение контента URL в Markdown | Требуется |
| `POST /api/v1/search-and-read` | Поиск + чтение top-N страниц в Markdown | Требуется |
| `POST / GET /mcp` | MCP Streamable HTTP endpoint | Требуется |

### Примеры запросов (`curl`)

```bash
# Веб-поиск
curl -X POST https://search.example.com/api/v1/search \
  -H "Content-Type: application/json" \
  -H "X-API-Key: YOUR_API_KEY" \
  -d '{"query": "Rust rmcp streamable http", "limit": 5, "language": "en"}'

# Поиск новостей за последний день
curl -X POST https://search.example.com/api/v1/news \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer YOUR_API_KEY" \
  -d '{"q": "Oracle Cloud Ampere", "time_range": "day", "limit": 5}'

# Поиск + чтение 3 лучших страниц в Markdown (LLM Context)
curl -X POST https://search.example.com/api/v1/search-and-read \
  -H "Content-Type: application/json" \
  -H "X-API-Key: YOUR_API_KEY" \
  -d '{"query": "Axum middleware example", "read_top": 3, "max_chars_per_page": 6000}'

# Извлечение текста конкретной страницы
curl -X POST https://search.example.com/api/v1/fetch \
  -H "Content-Type: application/json" \
  -H "X-API-Key: YOUR_API_KEY" \
  -d '{"url": "https://www.rust-lang.org/", "max_chars": 8000}'
```

---

## Подключение MCP-клиентов

### Удалённое подключение (Streamable HTTP — Oracle Cloud)

```json
{
  "mcpServers": {
    "mcp-search": {
      "serverUrl": "https://search.example.com/mcp",
      "headers": {
        "Authorization": "Bearer YOUR_API_KEY"
      }
    }
  }
}
```

### Локальное подключение (`stdio`)

```json
{
  "mcpServers": {
    "mcp-search": {
      "command": "/usr/local/bin/mcp-search",
      "args": ["--transport", "stdio"],
      "env": {
        "SEARXNG_URLS": "http://127.0.0.1:8888"
      }
    }
  }
}
```

---

## Переменные окружения и CLI-флаги

Полный шаблон см. в [`.env.example`](.env.example).

| Переменная ENV | Флаг CLI | По умолчанию | Описание |
| :--- | :--- | :--- | :--- |
| `MCP_TRANSPORT` | `--transport` | `http` | Режим работы: `http` или `stdio` |
| `MCP_BIND_ADDR` | `--bind-addr` | `127.0.0.1:8080` | Адрес прослушивания HTTP-сервера |
| `MCP_API_KEYS` | `--api-keys` | `""` | Список API-ключей через запятую (`X-API-Key` / `Bearer`) |
| `MCP_ALLOWED_HOSTS` | `--allowed-hosts` | `""` | Разрешённые `Host`-заголовки для `/mcp` (обязательно укажите ваш домен на OCI!) |
| `SEARXNG_URLS` | `--searxng-urls` | `http://127.0.0.1:8888` | Список URL SearXNG через запятую (failover по порядку) |
| `OUTBOUND_PROXY` | `--outbound-proxy` | — | Опциональный исходящий прокси (`socks5h://...` или `http://...`) |
| `CACHE_TTL_SECS` | `--cache-ttl-secs` | `300` | Время жизни записей кэша поиска (сек) |
| `CACHE_MAX_ENTRIES` | `--cache-max-entries` | `2000` | Максимум записей в кэше `moka` |
| `RATE_LIMIT_PER_MIN` | `--rate-limit-per-min` | `60` | Лимит запросов в минуту на IP (`0` = отключено) |
| `SEARCH_TIMEOUT_SECS` | `--search-timeout-secs` | `15` | Таймаут запроса к SearXNG (сек) |
| `FETCH_TIMEOUT_SECS` | `--fetch-timeout-secs` | `12` | Таймаут загрузки веб-страницы (сек) |
| `FETCH_MAX_BYTES` | `--fetch-max-bytes` | `2097152` | Макс. размер скачиваемого HTML (2 МиБ) |
| `RUST_LOG` | — | `mcp_search=info` | Уровень логирования (`tracing` EnvFilter) |

---

## Безопасность и устойчивость на Oracle Cloud (OCI)

- **SSRF-защита (`SafeDnsResolver`)**: `fetch_page` и `search_and_read` разрешают только `http`/`https`, резолвят DNS перед подключением, проверяют каждый HTTP-редирект (до 5 переходов) и жёстко блокируют `127.0.0.0/8`, RFC1918 (`10/8`, `172.16/12`, `192.168/16`), CGNAT (`100.64/10`), IPv6 ULA/link-local и **OCI Instance Metadata Service (`169.254.169.254`)**.
- **DNS Rebinding Protection**: `rmcp 3.x` валидирует заголовок `Host` через `MCP_ALLOWED_HOSTS`.
- **Constant-Time Auth**: сравнение API-ключей выполняется через `subtle::ConstantTimeEq`.
- **Защита репутации OCI IP**: встроенный TTL-кэш (`moka`), per-IP rate limiter, failover между несколькими инстансами SearXNG, диагностика `unresponsive_engines` и опциональный `OUTBOUND_PROXY`.

---

## Быстрый старт и разработка

### Локальный запуск

```bash
# 1. Скопируйте конфиг
cp .env.example .env

# 2. Запустите локальный SearXNG (только localhost:8888)
docker run -d --name searxng -p 127.0.0.1:8888:8080 \
  -v "$(pwd)/deploy/searxng:/etc/searxng:rw" \
  searxng/searxng:latest

# 3. Запустите mcp-search
cargo run -- --transport http
```

### Тестирование и проверки качества

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

### Деплой на Oracle Cloud (OCI)

Готовые конфиги находятся в каталоге [`deploy/`](deploy/):
- [`deploy/oci/DEPLOY_OCI.md`](deploy/oci/DEPLOY_OCI.md) — пошаговое руководство (VCN Security List + `iptables`, `systemd`, ARM64/x86_64 musl, решение проблем с троттлингом IP).
- [`deploy/searxng/settings.yml`](deploy/searxng/settings.yml) — конфиг SearXNG с JSON API.
- [`deploy/systemd/mcp-search.service`](deploy/systemd/mcp-search.service) — hardened systemd unit.
- [`deploy/caddy/Caddyfile`](deploy/caddy/Caddyfile) и [`deploy/nginx/mcp-search.conf`](deploy/nginx/mcp-search.conf) — reverse proxy с `flush_interval -1` / `proxy_buffering off`.

---

## Структура проекта

```text
Mcp.Search/
├── .agents/skills/rust-mcp-dev/SKILL.md  # Локальный агентский скилл для проекта
├── Cargo.toml
├── .env.example
├── src/
│   ├── main.rs                           # CLI (http / stdio), tracing -> stderr, graceful shutdown
│   ├── config.rs                         # Конфигурация из ENV/CLI
│   ├── error.rs                          # AppError (thiserror) -> HTTP / MCP ошибки
│   ├── models/                           # SearchQuery, SearchResponse, FetchRequest/Response
│   ├── provider/                         # SearchProvider trait + SearxngProvider (failover)
│   ├── fetcher/                          # PageFetcher (HTML->Markdown) + SafeDnsResolver SSRF guard
│   ├── service/                          # SearchService (moka TTL cache + search_and_read)
│   ├── mcp/                              # rmcp 3.x сервер (6 MCP-инструментов)
│   └── http/                             # Axum Router (/mcp, /api/v1/*, /healthz) + Auth + RateLimit
├── tests/integration_tests.rs            # Интеграционные тесты с wiremock
└── deploy/                               # Конфиги для Oracle Cloud (SearXNG, systemd, Caddy, Nginx)
```

## Лицензия

MIT
