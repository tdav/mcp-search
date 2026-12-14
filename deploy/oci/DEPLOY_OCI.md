# Деплой `mcp-search` на Oracle Cloud (OCI)

Руководство рассчитано на **Oracle Cloud Always Free** (Ubuntu 22.04/24.04 или Oracle Linux, архитектура **ARM64 Ampere A1** или **AMD x86_64**).

---

## 1. Открытие портов 80 и 443 в Oracle Cloud (2 уровня!)

На Oracle Cloud порты блокируются сразу в двух местах:

### Уровень A: VCN Security List (OCI Console)
1. Откройте **Networking → Virtual Cloud Networks → ваша VCN → Subnets → Default Security List**.
2. Добавьте Ingress Rules:
   - Source CIDR: `0.0.0.0/0`, IP Protocol: `TCP`, Destination Port Range: `80`
   - Source CIDR: `0.0.0.0/0`, IP Protocol: `TCP`, Destination Port Range: `443`
   - **Не открывайте порты `8080` и `8888`!** Они работают строго на `127.0.0.1`.

### Уровень B: Встроенный `iptables` внутри VM (частая проблема на OCI!)
В образах OCI Ubuntu по умолчанию стоит правило `REJECT`, блокирующее входящий трафик даже при открытом Security List. Откройте 80 и 443:

```bash
sudo iptables -I INPUT 6 -m state --state NEW -p tcp --dport 80 -j ACCEPT
sudo iptables -I INPUT 6 -m state --state NEW -p tcp --dport 443 -j ACCEPT
sudo netfilter-persistent save
```

---

## 2. Запуск локального SearXNG (только на `127.0.0.1:8888`)

Самый надёжный способ держать SearXNG обновлённым на OCI — один лёгкий контейнер, привязанный строго к `127.0.0.1`:

```bash
sudo mkdir -p /etc/searxng
sudo cp deploy/searxng/settings.yml /etc/searxng/settings.yml

# Сгенерируйте уникальный secret_key:
SECRET=$(openssl rand -hex 32)
sudo sed -i "s/REPLACE_WITH_OPENSSL_RAND_HEX_32/$SECRET/" /etc/searxng/settings.yml

docker run -d \
  --name searxng \
  --restart unless-stopped \
  -p 127.0.0.1:8888:8080 \
  -v /etc/searxng:/etc/searxng:rw \
  searxng/searxng:latest
```

Проверка, что JSON API включён и отвечает локально:
```bash
curl -s "http://127.0.0.1:8888/search?q=rust+lang&format=json" | head -c 300
```

---

## 3. Сборка статического Rust-бинарника

### Вариант A: Нативная сборка прямо на Oracle Cloud VM
```bash
cargo build --release
sudo install -m 0755 target/release/mcp-search /usr/local/bin/mcp-search
```

### Вариант B: Статическая musl-сборка (переносимый бинарник без OpenSSL)
- Для **OCI Ampere A1 (ARM64)**:
  ```bash
  rustup target add aarch64-unknown-linux-musl
  cargo build --release --target aarch64-unknown-linux-musl
  ```
- Для **OCI AMD (x86_64)**:
  ```bash
  rustup target add x86_64-unknown-linux-musl
  cargo build --release --target x86_64-unknown-linux-musl
  ```

---

## 4. Настройка `systemd` сервиса

```bash
sudo useradd --system --no-create-home --shell /usr/sbin/nologin mcp-search
sudo mkdir -p /etc/mcp-search
sudo cp .env.example /etc/mcp-search/mcp-search.env

# Сгенерируйте надёжный API-ключ и укажите ваш домен в MCP_ALLOWED_HOSTS:
API_KEY=$(openssl rand -hex 32)
echo "Ваш MCP_API_KEY: $API_KEY"
sudo sed -i "s/change-me-to-a-strong-random-key/$API_KEY/" /etc/mcp-search/mcp-search.env
sudo sed -i "s/MCP_ALLOWED_HOSTS=.*/MCP_ALLOWED_HOSTS=search.example.com,127.0.0.1,localhost/" /etc/mcp-search/mcp-search.env

sudo chown root:mcp-search /etc/mcp-search/mcp-search.env
sudo chmod 640 /etc/mcp-search/mcp-search.env

sudo cp deploy/systemd/mcp-search.service /etc/systemd/system/mcp-search.service
sudo systemctl daemon-reload
sudo systemctl enable --now mcp-search
sudo systemctl status mcp-search
```

---

## 5. HTTPS Reverse Proxy (Caddy — рекомендуется)

```bash
sudo cp deploy/caddy/Caddyfile /etc/caddy/Caddyfile
# Замените search.example.com на ваш домен
sudo nano /etc/caddy/Caddyfile
sudo systemctl reload caddy
```

*(Если используете Nginx — скопируйте `deploy/nginx/mcp-search.conf`, убедитесь, что `proxy_buffering off;` сохранён для работы MCP Streamable HTTP / SSE, и выпустите сертификат через `certbot --nginx`.)*

---

## 6. Что делать, если облачный IP Oracle Cloud троттлится поисковиками

1. В `mcp-search` уже включён **in-memory TTL кэш** (`CACHE_TTL_SECS=300`) и **rate limiter** (`RATE_LIMIT_PER_MIN=60`).
2. Проверяйте поле `unresponsive_engines` в ответе `/api/v1/search` — если какой-то движок стабильно таймаутит с OCI IP, отключите его в `/etc/searxng/settings.yml`.
3. Можно указать несколько резервных инстансов через запятую:
   `SEARXNG_URLS=http://127.0.0.1:8888,http://backup-node:8888`
4. При жёстких ограничениях дата-центра задайте исходящий прокси:
   - в `/etc/mcp-search/mcp-search.env`: `OUTBOUND_PROXY=socks5h://127.0.0.1:1080`
   - и в `/etc/searxng/settings.yml` в секции `outgoing.proxies`.
