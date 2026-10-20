# Codex verification and review notes

## Baseline before AGY implementation

- Installed frontend dependencies using `npm ci` without changing product source.
- `npm run lint` and `npm run build` pass. Vite reports a bundle-size warning.
- `npm audit` reports five advisories: proxy-addr critical; source-map-js high; body-parser, express, qs moderate. All report fixes available; inspect dependency paths and compatibility before updates.
- Backend full suite invoked with `cargo test -j 2 --all-targets --no-fail-fast`.
- Existing failing control_plane_and_schema_graph test expects 1024 MB but Free tier returns 500 MB. Establish intended contract rather than blindly changing production quota.
- Existing http_gateway failure expects `rest_insert["inserted"] == 1`; response is missing that field. Check PostgREST representation contract and dedicated representation tests before changing API.
- Existing storage_image_transformation failure also recorded; inspect full log `/tmp/chocobase-backend-baseline.txt`.
- Baseline log and audit JSON live in /tmp, so copy final findings into permanent report after resolution.

## Review expectations

- Preserve backend errors; never hide authentication/authorization failures behind demo behavior.
- Avoid service/admin secrets in browser. Authenticated users must not gain schema administration by accident.
- Include mixed scalar type rendering: backend serde representation may need normalization.
- Do not rely on React state snapshots for read-after-write; await mutation then refresh backend data.
- Distinguish zero rows from successful mutation status; do not fabricate a result row for SELECT with no rows.
- Quote SQL identifiers and literals correctly if SQL is generated from UI input.
- Clarify row identity for tables without a primary key rather than updating every matching row.
- Retain browser sandbox data without silently migrating it into a live database.
- No completion claims based only on mocks or successful builds.
