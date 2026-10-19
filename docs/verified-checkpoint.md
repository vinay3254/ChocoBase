# ChocoBase verified repair checkpoint — 2026-10-19

This checkpoint improves the native Rust engine and Studio. It does not establish full Supabase parity or production readiness. AGY writes product code; Codex independently verifies and publishes the checkpoint.

## Independent verification of the published tree

- `cargo test -j 2 --all-targets --no-fail-fast`: 267 passed, 0 failed, 1 ignored; process exits 0. The ignored test is the existing scale stress test.
- Frontend `npm run lint`, `npm run build`, and `npx --no-install tsx src/tests/regression.test.ts`: all exit 0. Vite retains its bundle-size warning.
- `git diff --check` in both repositories: clean.
- Eight Playwright browser checks pass against a disposable database: invalid credentials retain signed-out state and visible error; real signup creates a valid backend session; logout revokes the old access token; fresh login succeeds after logout; duplicate bucket creation remains a handled error; uploaded non-UTF8 binary bytes download unchanged; another user's render request returns 403; browser reload fetches the persisted object. No unhandled page errors occur in these checks.
- Browser evidence lives on the review machine at `/tmp/chocobase-push-verified.png`; temporary runner `/tmp/chocobase-push-browser-check.mjs` and full Rust output `/tmp/chocobase-push-final-tests.log` are outside the repository.
- Browser/API checks use disposable test accounts and database under `/tmp/chocobase-push-browser-*`, never the user's database.

## Repairs included

- Separate persistent access-token/session logout revocation from permanent deleted-user revocation, allowing fresh login while rejecting old tokens.
- Enforce administrator authority on auth administration and shared private-object authorization across download/render routes.
- Preserve raw binary uploads, wire Studio file uploads to actual bytes, and handle bucket/upload failures explicitly.
- Separate auth and general API rate-limit counters so Studio catalog traffic does not exhaust login's budget; keep both thresholds enforced.
- Add actual Studio backend helpers, persisted function definitions, explicit live errors, and a WebSocket client.
- Reject fabricated transform execution and unavailable runtimes. Unsandboxed host runtimes require explicit `CHOCOBASE_TRUSTED_LOCAL_FUNCTIONS=true`; this is trusted local execution, not a tenant security boundary. Deno execution requires its installed runtime and uses explicit restricted permissions.

## Remaining scope and limitations

- The database remains a custom Rust engine, not PostgreSQL. Wire support and passing tests do not establish complete PostgreSQL, ORM, SDK, or Supabase compatibility.
- MFA enrollment is absent. OAuth credentials and real email/SMTP integration require configuration and further workflow validation. Remote Supabase mode remains disabled.
- Dynamic image resizing/transcoding remains explicitly unsupported (HTTP 501).
- Some landing/demo illustrations still contain unverified region and telemetry claims. The live workflow checks above do not validate those claims.
- These checks do not establish hosted infrastructure provisioning, cloud operations, multi-tenant runtime isolation, all Studio screens, authenticated realtime CDC end to end, or complete restore/SDK/client compatibility. Backend test coverage is narrower evidence than full product parity.
- Compatible frontend lockfile updates resolve the known advisories: fresh `npm audit` reports 0 vulnerabilities. The bundle-size warning remains; this is not a complete security certification.

## Repository layout

Frontend is a separate Git repository recorded as a submodule. Clone with `git clone --recurse-submodules` using credentials authorized for both repositories. Frontend must be pushed before publishing the parent repository's updated submodule reference.
