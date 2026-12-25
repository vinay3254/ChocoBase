# Stage 1: Build ChocoBase Studio frontend (uses submodule if present, else prebuilt frontend-dist)
FROM node:22-slim AS frontend-builder

WORKDIR /usr/src/chocobase
COPY frontend ./frontend
COPY frontend-dist ./frontend-dist

RUN if [ -f frontend/package.json ]; then \
      cd frontend && npm ci && npm run build; \
    else \
      mkdir -p frontend/dist && cp -r frontend-dist/. frontend/dist/; \
    fi

# Stage 2: Build ChocoBase Server Daemon (dbengine / chocod)
FROM rust:1.85-slim-bookworm AS builder

WORKDIR /usr/src/chocobase
COPY . .
COPY --from=frontend-builder /usr/src/chocobase/frontend/dist ./frontend/dist

RUN cargo build --release --bin dbengine

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*

RUN groupadd -g 10001 chocobase && \
    useradd -u 10001 -g chocobase -m -d /app -s /bin/false chocobase

WORKDIR /app
COPY --from=builder /usr/src/chocobase/target/release/dbengine /app/dbengine
RUN ln -s /app/dbengine /app/chocod

ENV CHOCOBASE_DATA_DIR=/data
RUN mkdir -p /data && chown -R chocobase:chocobase /data /app

USER chocobase:chocobase

EXPOSE 5433 8080

HEALTHCHECK --interval=10s --timeout=3s --retries=3 \
  CMD sh -c 'curl -f "http://localhost:${PORT:-8080}/v1/health"' || exit 1

ENTRYPOINT ["sh", "-c", "exec /app/dbengine server \"0.0.0.0:${PORT:-8080}\" /data/chocobase.db"]
