# ChocoBase full-product execution brief

## User direction

User wants one comprehensive instruction to AGY to complete ChocoBase toward Supabase functionality.
AGY writes all product code. Codex inspects completed results. User explicitly authorizes AGY bypass-permissions mode.
Proceed autonomously through routine design, implementation, and verification decisions.
Do not interpret this as permission to deploy publicly, push changes, delete user data, expose secrets, or weaken access controls.

## Foundation and references

Continue the current Rust database and ChocoBase Studio architecture. Preserve existing styling and user screenshots/data.
Use https://github.com/supabase/supabase and official component documentation as references.
Supabase composes PostgreSQL with separate services; importing its dashboard alone cannot supply those services.
Inspect licenses and retain notices for any source reused. Do not claim full PostgreSQL compatibility based on wire compatibility.
Read docs/agy-brief.md and docs/codex-review-notes.md, and inspect actual current changes before continuing.

## Execute complete workflows in dependency order

1. Database and Studio: one authoritative backend schema/data source; SQL execution and rendering; table create/alter/drop and CRUD; supported filters, sorting and pagination; primary-key identity; indexes, constraints and transactions; persistence and restart recovery; schema inspection and supported relationships. Remove silent fallback success and duplicate mock schemas. Explicit sandbox data must remain separate and labeled.
2. Auth and authorization: real signup/login/logout, session refresh and expiry, user management, credential validation, and authorization on every protected operation. RLS must be enforced by backend across SQL/REST/realtime/storage where applicable. Inspect actual OAuth, recovery, verification and MFA support; implement real supported workflows or mark a concrete external-provider/configuration blocker. Never display simulated successful login or claim provider support without an exchange.
3. Storage: real buckets and binary uploads/downloads, listing/deletion, metadata, public/private access and signed URL expiry; enforce ownership/authorization. Image transformation must return actual transformed bytes or an explicit unsupported response, never metadata disguised as transformed media.
4. Realtime: actual backend subscriptions and database mutation events, broadcast/presence where supported, authenticated channel access, cross-user isolation, reconnect/cleanup; UI subscribes to actual events rather than fabricated local updates.
5. Functions: deployment/list/update/delete/invocation and secrets; execute supported code using a real runtime with enforced resource/time/process boundaries. Do not present echo transformations or shell process execution as an isolated JavaScript/WASM runtime. Clearly expose runtime availability/configuration.
6. APIs and SDK: coherent documented SQL/REST and supported GraphQL/RPC contracts; consistent errors, filters, representation preferences and supported types; JS/TS SDK round trips, auth refresh, storage and realtime integration; verify supported PostgreSQL clients using actual connections.
7. Tooling and operations: migrations, backup/restore and tested recovery, actual metrics/logs, API documentation reflecting implemented behavior, reproducible local startup, configuration examples without secrets, and CI checks. Review existing project/organization/replica/branching modules before exposing functionality; do not substitute in-memory demos for durable hosted infrastructure.
8. Product integration: connect Studio auth/storage/functions/realtime/settings/observability screens to verified endpoints; remove invented production statistics and unsupported UI claims. Keep useful empty/loading/error states. Exercise browser interactions, not only compilation.
9. Security and dependencies: check auth/RLS bypasses and cross-user data access; SQL literal/identifier handling; secret exposure; executable functions; upload path traversal; private storage; relevant dependency advisories. Apply compatible fixes and rerun checks. Never solve failing security tests by removing assertions or broadening permissions.

## Execution discipline

- First write a concise implementation plan with a capability matrix: working, partial, absent, external configuration required.
- Complete and verify the current persistent Studio milestone before widening changes.
- Continue through remaining milestones automatically, fixing failures before advancing.
- Use bounded build concurrency (cargo -j 2), shared helpers rather than repeated ad hoc API calls, and tests that assert real outcomes.
- Do not alter test expectations merely to get green; explain intended contracts and validate them independently.
- Existing baseline: frontend lint/build pass; Rust suite 260 pass, 3 fail, 1 ignored. Failures concern quota contract, legacy REST insert response, and image transformation. Recheck after current changes.
- Keep edits focused on implemented behavior. Avoid cosmetic rewrites and unsupported feature placeholders.
- If an external credential/runtime or fundamental engine limitation blocks a feature, record exact blocker and continue independent work. Do not silently emulate it.
- Full Supabase parity includes behavior and operations, not a feature-name checklist. Do not invent a completion percentage or call the product production-ready from unit tests alone.

## Completion evidence

Write docs/agy-result.md with implemented features, commands and real results, browser evidence, startup steps, unresolved failures and external configuration.
Write docs/capability-matrix.md mapping the above capabilities to concrete implementation and tests, including unsupported behavior.
Run frontend typecheck/build, meaningful frontend/API regressions, and full cargo test -j 2 --all-targets --no-fail-fast after fixes.
Verify a representative app workflow: signup, authenticate, create schema with appropriate privileges, insert/read/update/delete, enforce RLS between two users, upload/download private file, receive realtime change, invoke a supported function, reload UI and restart backend, then verify persistence and backup restoration.
Do not claim completion until evidence supports every claimed capability. If work remains when execution limit is reached, leave explicit resume instructions and a truthful incomplete status.
