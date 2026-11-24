# Infrastructure

Notes for `docker-compose.yml`, which carries no comments by rule.

## Services

Three services: `db` (PostgreSQL), `backend` and `web`. The request first asked for exactly two services (database external through `DATABASE_URL`); the user later asked to move the PostgreSQL container into the compose file.

- `db` uses `postgres:17-alpine`, stores data in the named volume `pgdata` and publishes `127.0.0.1:${DB_PORT:-55432}:5432`, loopback only, so local `cargo run` and the backend integration tests (`TEST_DATABASE_URL=postgres://facturas:facturas@localhost:55432/facturas_backend_test`, database created once by hand) reach it.
- A `pg_isready` healthcheck gates `backend` through `depends_on: condition: service_healthy`, so migrations never run against a database that is still starting. `$$` escapes the variables so the container shell, not compose, expands them.
- The backend `DATABASE_URL` is built in `environment` from `POSTGRES_USER`, `POSTGRES_PASSWORD` and `POSTGRES_DB` (defaults `facturas`). `environment` wins over `env_file`, so a `DATABASE_URL` left in `.env` only matters outside Docker.

## Static server

`web` uses the official `busybox:1.37` image (about 6.7 MB uncompressed) running `httpd -f -p 8081 -h /www`, with `./web` mounted read-only. No image is built for it.

Verified MIME types served by busybox httpd: `.js` → `application/javascript` (accepted for ES modules), `.css` → `text/css`, `.html` → `text/html`. `.json` is served without a specific type, which is fine because the web client reads locale files with `fetch().json()`, which ignores the response type.

The web client derives the API URL from the page host and port `8080`, so the static server needs no proxy.

## Backend container

Built from `backend/Dockerfile`. Uploaded attachments live in the named volume `attachments`, mounted at `/data/attachments` (`ATTACHMENTS_DIR`); finished export archives live in the named volume `exports`, mounted at `/data/exports` (`EXPORTS_DIR`). `BIND_ADDRESS` is forced to `0.0.0.0:8080` inside the container; the host ports come from `BACKEND_PORT` and `WEB_PORT` (defaults `8080` and `8081`).

## `.env`

Not versioned (`.gitignore`). The backend variables and their defaults are listed in `api-contract.md` (Backend configuration); the compose-only variables (`POSTGRES_USER`, `POSTGRES_PASSWORD`, `POSTGRES_DB`, `DB_PORT`, `BACKEND_PORT`, `WEB_PORT`) in the root `README.md`. `CORS_ALLOWED_ORIGINS` must include the origin the web client is served from.
