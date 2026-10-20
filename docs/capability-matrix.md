# ChocoBase Capability Matrix

**Status Date**: October 19, 2026
**Reference Target**: Supabase Architecture (https://github.com/supabase/supabase)
**Scope**: Truthful, independently-verified implementation and testing evaluation of Database, Studio, Auth, Storage, Realtime, Functions, APIs/Wire Protocols, Operations, and Security.

---

## 1. Status Taxonomy

- **Working**: Fully implemented with authoritative backend execution, verified by passing unit/integration tests and active browser studio workflows without mock simulation.
- **Partial**: Implemented backend engine or API exists, but advanced features, edge cases, or client integrations have documented boundaries.
- **Absent**: Not implemented in the embedded engine. No fake or mock behavior is substituted.
- **External Configuration Required**: Implemented in code, but requires external third-party keys/services (e.g. GitHub/Google OAuth secrets, external SMTP/S3) to function in production.

---

## 2. Comprehensive Capability Matrix

### Database & Studio Workflow

| Capability | Status | Implementation Details | Test Reference | Notes / Limitations |
| :--- | :---: | :--- | :--- | :--- |
| **Native SQL Execution (`/v1/sql`)** | **Working** | Native custom B-tree storage engine & query planner in Rust. Executes SELECT, INSERT, UPDATE, DELETE, CREATE, DROP, ALTER, subqueries, and transactions. | `tests/integration.rs`, `tests/sql_returning.rs`, `tests/relational_queries.rs`, `tests/sql_subqueries.rs` | Custom wire-compatible Rust engine (not PostgreSQL 16.4). Serde tagged scalar representations normalized by Studio client. |
| **Table DDL & Schema Inspection** | **Working** | Tables and schemas persisted in catalog. `GET /v1/tables` and `GET /v1/tables/{name}` return schemas and column types. | `tests/schema_alterations.rs`, `src/catalog.rs` | Supported types: INTEGER, FLOAT, TEXT, BOOLEAN, JSON, VECTOR. Single primary key supported. |
| **Table Editor Live CRUD** | **Working** | Studio Table Editor performs live PostgREST CRUD (`GET/POST/PATCH/DELETE /rest/v1/{table}`). Dynamic primary key detection (`pkCol`). Inline edits await mutations and preserve edit state on failure. Zero affected rows detected and reported. | Verified in `frontend/src/tests/regression.test.ts` and `tests/postgrest_representation.rs` | Awaited promises with error handling; no unhandled promise rejections. |
| **Sandbox SQL Execution & Mutation** | **Working** | Sandbox SQL Editor connects `onUpdateTableData` callback to mutate sandbox tables upon `INSERT INTO`, and read back results via `SELECT`. Leaves live engine untouched. | `frontend/src/tests/regression.test.ts` | Fully isolated in-browser prototyping mode. |
| **Stale Response & Mode Guards** | **Working** | `refreshLiveTables` and `refreshTableRows` enforce request-id and active-mode guards (`activeModeRef`), preventing late live responses from overwriting sandbox state. Errors are propagated rather than swallowed. | `frontend/src/context/SupabaseContext.tsx` | Eliminates race conditions when switching tables or connection modes. |
| **Table Creation & RLS Partial Failure** | **Partial** | `addNewTable` creates table schema on backend and attempts `ALTER TABLE ... ENABLE ROW LEVEL SECURITY`. If RLS activation fails, schema is refreshed, clear partial failure error is displayed, and RLS is never falsely implied. | `frontend/src/context/SupabaseContext.tsx` | Authoritative backend status determines displayed RLS flag. |
| **Connection Targets** | **Working** | Explicit target switcher in Studio: Live Engine (default, verified against `http://127.0.0.1:8080`), Sandbox (in-browser demo). Remote Host mode is explicitly disabled in this build to prevent CORS failures and fake connection reporting. | `frontend/src/components/ConnectModal.tsx` | Never sends service keys or fakes successful remote connection. |
| **Indexes & Constraints** | **Working** | Secondary B-tree indexes (`CREATE INDEX`, `DROP INDEX`), primary key uniqueness, NOT NULL enforcement. | `tests/index_equivalence.rs`, `src/btree/` | Primary key required per table; non-null on indexed columns. |
| **Transactions & Durability** | **Working** | Write-ahead logging (`src/storage/journal.rs`), page caching, crash recovery. Survives process restart. | `tests/persistence.rs`, `tests/crash_recovery.rs` | ACID durability verified on restart. |
| **Vector Embeddings (pgvector)** | **Working** | Native `VECTOR(dim)` column type, cosine distance `<=>`, L2 distance `<->`, inner product `<#>`. | `tests/vector_embeddings.rs`, `tests/postgres_extensions.rs` | Integrated with native parser and executor. |
| **Full Text Search** | **Working** | Prefix search, BM25-like ranking, snippet highlighting. | `tests/full_text_search.rs` | Integrated in query executor. |

---

### Authentication & Authorization

| Capability | Status | Implementation Details | Test Reference | Notes / Limitations |
| :--- | :---: | :--- | :--- | :--- |
| **Email/Password Signup & Login** | **Working** | Argon2id password hashing, user records in `_users`, RFC 7519 HMAC-SHA256 JWT tokens with random JTI. Studio LIVE auth fails closed on invalid credentials or network errors; displays genuine backend errors. | `tests/auth_rls.rs`, `tests/auth_v1_routing.rs`, `tests/e2e_supabase_parity.rs` | Endpoints: `/auth/v1/signup`, `/auth/v1/token?grant_type=password`. |
| **Session Refresh & Token Lifecycle** | **Working** | Opaque refresh token family persisted in `_refresh_tokens` table on disk with rotation and revocation. Tokens survive restart and maintain revocation status. | `tests/auth_tokens.rs`, `tests/production_scale_chaos.rs`, `tests/e2e_supabase_parity.rs` | Endpoints: `/auth/v1/token/refresh`, `/auth/v1/logout`. |
| **Admin User Management** | **Working** | `GET/POST /v1/auth/admin/users` and `DELETE /v1/auth/admin/users/:id` require administrator authority (`service_role` or admin JWT). Ordinary authenticated users (role `user`/`authenticated`) are rejected with 403 Forbidden. Anonymous requests return 401 Unauthorized. User deletion immediately revokes active JWT and refresh tokens across all protected endpoints. | `tests/auth_admin_access_control.rs`, `tests/e2e_supabase_parity.rs` | Verified by automated access-control and session invalidation test suite. |
| **Durable Token Revocation (Logout vs Deletion)** | **Working** | Token and session revocation is strictly separated from permanent subject deletion: logout persists revoked token JTIs (`_revoked_jwt_tokens`) and marks refresh tokens revoked (`_refresh_tokens`) across restart without permanently banning the user. Fresh authenticated logins succeed with newly minted JTIs, while old tokens remain revoked across server restarts. User deletion persists deleted user IDs in `_revoked_subjects`, permanently blocking all tokens across restarts. | `tests/auth_tokens.rs` (`test_logout_fresh_login_token_revocation_restart_and_deletion_regression`), `tests/e2e_supabase_parity.rs` | Fully tested across simulated server restart and fresh login cycles. |
| **Row Level Security (RLS)** | **Working** | Backend policy evaluation with `current_user()`, `auth.uid()`, and role checks. Per-tenant data isolation. | `tests/auth_rls.rs`, `tests/realtime_rls_isolation.rs`, `tests/e2e_supabase_parity.rs` | Enforced at engine execution level across SQL and REST. |
| **OAuth Providers (GitHub/Google/Apple)** | **External Config Required** | Backend OAuth state generator and token callback exchange implemented in `src/auth/oauth.rs`. Studio LIVE auth rejects unconfigured OAuth providers fail-closed without simulation. | `tests/auth_oauth.rs`, `tests/auth_oauth_exchange.rs` | Requires third-party OAuth Client ID and Secret configured in environment. |
| **Magic Link / Passwordless Auth** | **Absent (Fail-Closed)** | Not configured in embedded engine (no SMTP delivery service configured). Rejected fail-closed in live mode with visible errors; no fake email send or state spoofing. | `frontend/src/tests/regression.test.ts` | Documented limitation; returns unsupported notification in Studio. |
| **MFA (TOTP / WebAuthn)** | **Absent** | Not implemented in native Rust auth engine. | None | Documented limitation; returns unsupported error if requested. |

---

### Object Storage

| Capability | Status | Implementation Details | Test Reference | Notes / Limitations |
| :--- | :---: | :--- | :--- | :--- |
| **Bucket Management** | **Working** | Create, inspect, list, and delete public and private storage buckets. | `tests/object_storage.rs`, `tests/storage_v1_routing.rs` | Endpoints: `GET/POST/DELETE /storage/v1/bucket`. |
| **Binary Object Upload/Download** | **Working** | Store and stream arbitrary binary files (including non-UTF8 bytes `0x00, 0xFF, 0xFE`) without string conversion. MIME type detection, ETag generation, and cross-user read authorization across all download/render/S3 paths. Resumable chunked uploads. | `tests/object_storage.rs`, `tests/storage_range_resumable.rs`, `tests/storage_security.rs`, `tests/e2e_supabase_parity.rs` | Enforces shared object authorization on both `/object/` and `/render/image/` paths. |
| **Signed Download URLs** | **Working** | HMAC-signed temporary download URLs with configurable expiration timestamp via `POST /storage/v1/object/sign/{bucket}/{key}`. Verified and integrated into Studio UI. | `tests/storage_signed_urls.rs`, `tests/storage_security.rs`, `tests/e2e_supabase_parity.rs` | Enforces signature and expiry verification before streaming. |
| **Private Object Previews** | **Working** | Private images rendered in Studio are fetched via authenticated Blob URLs with Bearer token, or accessed via HMAC signed URLs. | `frontend/src/components/Storage/StorageView.tsx` | Eliminates broken image placeholders for private media. |
| **Dynamic Image Transformation** | **Absent (Honest 501 Contract)** | Embedded Rust engine does not include an image transcoding/resizing pipeline. Requests with transformation parameters (`width`, `height`, `resize`, or `format != origin`) return HTTP 501 Not Implemented (`code: "image_transformation_unsupported"`). Origin image requests (`format=origin` or no transform params) enforce authorization and return original binary bytes with genuine content type and ETag. | `tests/storage_image_transformation.rs`, `tests/control_plane_and_schema_graph.rs`, `tests/e2e_supabase_parity.rs` | No fake transformation or MIME-type spoofing. |
| **S3 Gateway Compatibility** | **Working** | S3-compatible API routes (`/s3/{bucket}/{key}`). | `tests/storage_s3_gateway.rs` | Compatible with AWS S3 SDKs. |

---

### Realtime Channels & Changefeed

| Capability | Status | Implementation Details | Test Reference | Notes / Limitations |
| :--- | :---: | :--- | :--- | :--- |
| **WebSocket Connection & Handshake** | **Working** | Native async WebSocket upgrade and framing at `/realtime/v1/websocket`. | `tests/realtime_websocket.rs`, `tests/e2e_supabase_parity.rs` | Complies with RFC 6455. |
| **Postgres CDC Changefeed** | **Working** | Streams database INSERT, UPDATE, DELETE mutation events from WAL to connected subscribers. | `tests/realtime_changefeed.rs` | Filters by table and respects transaction boundaries. |
| **Broadcast & Presence** | **Working** | Channel-based message broadcasting and peer presence tracking. Relays broadcasts between connected clients. | `tests/realtime_presence.rs`, `tests/realtime_presence_routing.rs`, `tests/e2e_supabase_parity.rs` | Supports heartbeat and disconnect cleanup. |
| **Server-Sent Events (SSE)** | **Working** | HTTP SSE endpoint for mutation streams. | `tests/realtime_sse.rs` | Fallback for non-WebSocket environments. |
| **RLS Isolation on Realtime** | **Working** | Mutation events filtered against subscriber's authenticated user ID before dispatch. | `tests/realtime_rls_isolation.rs` | Prevents cross-tenant data leakage over WebSockets. |
| **Studio Realtime Subscriptions** | **Working** | Studio connects to `/realtime/v1/websocket` via live WebSocket in live mode, joining topic channels and receiving live events. Closure uses mutable table refs to avoid stale table state. Reconnects automatically on auth state changes. Local CDC simulation is strictly restricted to sandbox mode and labeled `sender: 'sandbox-simulation'`. | `frontend/src/context/SupabaseContext.tsx`, `tests/e2e_supabase_parity.rs` | Persistent WebSocket with phx_join, heartbeats, and reconnects. |

---

### Edge Functions

| Capability | Status | Implementation Details | Test Reference | Notes / Limitations |
| :--- | :---: | :--- | :--- | :--- |
| **Function Deployment & Listing** | **Working** | Deploys functions with script body, runtime, environment variables, timeout, and JWT verification flags. Functions are transactionally persisted in `_functions` table and restored across server reboots. Secrets are redacted (`[REDACTED]`) in anonymous and non-admin listings. Unsupported runtimes (`transform`, etc.) are rejected with 400 Bad Request. | `tests/functions_routing.rs`, `tests/functions_runtime.rs`, `tests/e2e_supabase_parity.rs` | Endpoints: `GET/POST /v1/functions/v1/deploy`, `/functions/v1/{slug}`. |
| **Permission-Restricted Deno Execution** | **Working** | Executes functions using host Deno with restricted permissions (`--allow-read=.`, `--allow-write=.`, `--allow-env=<keys>`, bounded memory `--v8-flags=--max-old-space-size=128`, no `--allow-net`). Missing Deno returns explicit 400/500 unavailable error. | `tests/functions_runtime.rs` | Evaluates real Request/Response scripts with genuine outcomes. |
| **Host Runtimes (Node, Python3, Shell)** | **Partial (Trusted-Local Opt-in Only)** | Unsafe host runtimes execute host code and are disabled by default for security. Enabled only with explicit `CHOCOBASE_TRUSTED_LOCAL_FUNCTIONS=true` opt-in. Subprocesses run in temporary directories with cleared daemon environments (`cmd.env_clear()`), 1MB output limits, memory bounding, and process-group kill on timeout. Process groups and temp dirs do NOT provide full container/OS sandbox isolation. | `tests/functions_isolation.rs`, `tests/e2e_supabase_parity.rs` | Disallowed by default; clear security boundary when opted in. |
| **Fabricated "Transform" Runtime** | **Removed** | Fabricated script execution with hardcoded echo/calc*2 responses has been eliminated. The engine never fakes script execution. | `tests/functions_runtime.rs` | Unsupported runtimes fail closed. |
| **Secrets Management** | **Working** | Injects configured environment key-value pairs per function. Updating secrets in Studio re-deploys and persists to backend database. Secret values are protected from unauthorized retrieval. | `tests/functions_runtime.rs`, `tests/functions_isolation.rs`, `tests/e2e_supabase_parity.rs` | Variables injected into execution scope. |

---

### APIs, Wire Protocols, & SDKs

| Capability | Status | Implementation Details | Test Reference | Notes / Limitations |
| :--- | :---: | :--- | :--- | :--- |
| **PostgREST HTTP API** | **Working** | Query filters (`eq`, `gt`, `gte`, `lt`, `lte`, `neq`, `like`, `in`), ordering (`order=col.asc`), limit/offset, CSV export, upsert. | `tests/postgrest_filters.rs`, `tests/postgrest_ordering.rs`, `tests/postgrest_csv_export.rs`, `tests/postgrest_upsert.rs` | Route `/rest/v1/{table}`. |
| **Prefer Headers** | **Working** | Supports `return=representation`, `return=minimal`, and `count=exact`. | `tests/postgrest_prefer_headers.rs` | Conforms to PostgREST specification. |
| **PostgreSQL Wire Protocol (v3)** | **Working** | Native TCP port listening for PostgreSQL wire protocol (Simple & Extended Query, Startup, SSL negotiation, MD5/cleartext auth). | `tests/postgres_wire.rs`, `tests/postgres_wire_copy.rs` | Compatible with `psql`, standard PostgreSQL client drivers. |
| **GraphQL API** | **Working** | Schema query execution and nested field selection. | `tests/graphql_api.rs` | Endpoint: `/graphql/v1`. |
| **OpenAPI Spec Generation** | **Working** | Generates dynamic OpenAPI 3.0 specification from live database catalog. | `tests/openapi_spec.rs`, `tests/openapi_v1_routing.rs` | Generated dynamically from table definitions. |

---

### Tooling, Operations, & Infrastructure

| Capability | Status | Implementation Details | Test Reference | Notes / Limitations |
| :--- | :---: | :--- | :--- | :--- |
| **Schema Migrations** | **Working** | Versioned migration files, apply order, rollback execution, duplicate tracking. | `tests/schema_migrations.rs`, `tests/schema_migrations_rollback.rs` | Handles SQL scripts with string literals and semicolons. |
| **Database Dump & Restore** | **Working** | SQL schema + data dump (`/v1/admin/dump`) and restoration (`/v1/admin/restore`). | `tests/backup_restore.rs` | Requires admin credentials. |
| **Control Plane & Fleet Quotas** | **Working** | Multi-tenant organization and project provisioning. Contract enforces Free tier (500 MB storage) and Pro tier upgrade (8192 MB storage). | `tests/control_plane_and_schema_graph.rs` | Tested against project creation, pause/resume, egress tracking, and tier upgrades. |
| **Truthful Branding & Observability** | **Working** | Removed fabricated claims (PG 16.4, global regions, 99.99% SLA, SOC2/HIPAA badges, fake active DB counts, fake company strip). Accurately labeled: `Rust Database Engine v0.1.0 (PG Wire v3 Compatible)`. | `frontend/src/components/Sidebar.tsx`, `frontend/src/components/Landing/IntroLandingView.tsx` | Visual styling fully preserved. |
