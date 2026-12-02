FROM rust:1.100-slim-bookworm AS builder
# webauthn-rs links OpenSSL.
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY locales ./locales
COPY certs ./certs
COPY src ./src
RUN cargo build --release --locked --bin facturas-backend

FROM debian:bookworm-slim AS runtime
# pg_dump for the backups: bookworm ships PostgreSQL 15 and pg_dump refuses a
# newer server, so the client comes from the PGDG repository. poppler-utils
# provides pdftotext, which reads PDF bank statements.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl gnupg libssl3 \
    && install -d /usr/share/keyrings \
    && curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc | gpg --dearmor -o /usr/share/keyrings/pgdg.gpg \
    && echo "deb [signed-by=/usr/share/keyrings/pgdg.gpg] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" > /etc/apt/sources.list.d/pgdg.list \
    && apt-get update \
    && apt-get install -y --no-install-recommends postgresql-client-17 poppler-utils \
    && apt-get purge -y --auto-remove curl gnupg \
    && rm -rf /var/lib/apt/lists/*
RUN groupadd --system --gid 10001 facturas \
    && useradd --system --uid 10001 --gid facturas --no-create-home --shell /usr/sbin/nologin facturas \
    && mkdir -p /data/attachments /data/exports /data/backups \
    && chown -R facturas:facturas /data
COPY --from=builder /build/target/release/facturas-backend /usr/local/bin/facturas-backend
ENV BIND_ADDRESS=0.0.0.0:8080 \
    ATTACHMENTS_DIR=/data/attachments \
    EXPORTS_DIR=/data/exports \
    BACKUPS_DIR=/data/backups \
    PG_DUMP_PATH=/usr/lib/postgresql/17/bin/pg_dump
VOLUME ["/data/attachments", "/data/exports", "/data/backups"]
EXPOSE 8080
USER facturas:facturas
ENTRYPOINT ["/usr/local/bin/facturas-backend"]
