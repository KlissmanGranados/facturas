FROM rust:1.100-slim-bookworm AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY locales ./locales
COPY src ./src
RUN cargo build --release --locked --bin facturas-backend

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN groupadd --system --gid 10001 facturas \
    && useradd --system --uid 10001 --gid facturas --no-create-home --shell /usr/sbin/nologin facturas \
    && mkdir -p /data/attachments /data/exports \
    && chown -R facturas:facturas /data
COPY --from=builder /build/target/release/facturas-backend /usr/local/bin/facturas-backend
ENV BIND_ADDRESS=0.0.0.0:8080 \
    ATTACHMENTS_DIR=/data/attachments \
    EXPORTS_DIR=/data/exports
VOLUME ["/data/attachments", "/data/exports"]
EXPOSE 8080
USER facturas:facturas
ENTRYPOINT ["/usr/local/bin/facturas-backend"]
