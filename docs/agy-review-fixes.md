# Required review fixes before next publish

User now authorizes verifying and pushing checkpoints and has made both repositories private.
Codex owns checkpoint commits/pushes. AGY owns product code. Do not run git add, commit, push, reset, checkout, or branch changes: Codex currently has a deliberately partial backend change staged.
Both working repositories are on `checkpoint/studio-live-20261019`; frontend checkpoint commit is already pushed. Preserve existing staged content and user changes.

## Blockers found in actual code review

1. New `handle_auth_admin_list_users` / `handle_auth_admin_delete_user` check `!ctx.is_admin && !ctx.is_authenticated()`, allowing every authenticated user to perform administrator operations. Require administrator authority, reject ordinary JWT users and anonymous sessions, and add meaningful access-control regression tests. Do not invent user timestamps or hide database errors as successful empty results. Verify deletion semantics and existing session invalidation expectations rather than claiming tokens revoke automatically.
2. `ConnectModal.handleTestAndSaveRemote` ignores failed fetches and does not inspect status, then reports connection success. Other remote-mode paths enter sandbox behavior. Implement actual remote routing for supported operations, or explicitly reject/disable unsupported remote mode without simulating success. Never send privileged service keys from browser.
3. Sandbox SQL editor calls `executeSqlQuery` with an undefined insert callback. Wire the explicit sandbox mutation path; add a test showing INSERT then SELECT changes sandbox state only.
4. `addNewTable` swallows RLS activation failure. Return a clear partial-operation failure, refresh actual schema, and never imply RLS is enabled when it is not. Prefer transactional create+enable where supported. Backend authorization must remain authoritative.
5. `refreshLiveTables` and `refreshTableRows` swallow failures, may retain stale live data, and lack stale-response guards when switching tables/modes. Ensure mutations and connection tests do not report success when required refresh fails; prevent late live responses replacing sandbox/remote state.
6. Inline update/delete event handlers launch throwing promises without awaiting/catching them. Show errors and preserve edit state on failed saves. Add browser/API regression tests for failure paths, custom primary keys, zero affected rows, and mode changes.
7. Live mutation helpers still fabricate realtime messages labeled postgres-wal-cdc. Restrict local simulation to explicit sandbox, label it accurately, and use actual backend subscriptions for live mode.
8. Storage image implementation returns original bytes under transformed MIME types. Do not mark this a real conversion. Implement actual supported transformations or return an honest unsupported response. Update behavior/tests only with an explicit documented contract.
9. Landing page and sidebar still claim full PostgreSQL, global regions, uptime SLA, compliance certifications, and invented counts. Remove unsupported product claims; custom wire-compatible Rust engine is not PostgreSQL 16.4. Keep existing visual style.
10. Added code contains trailing whitespace. Clean changed lines while fixing behavior and rerun typecheck/build plus meaningful regressions.

## Independent evidence already collected

- Frontend lint/build pass.
- Seven browser smoke checks pass for local live SQL create/insert/select, correct scalar display, Table Editor rows, UI insert with a non-id primary key, browser reload persistence, and SQL readback. No browser page errors on that happy path.
- Three REST regression tests pass against the completed first-milestone backend.
- Full review uses an isolated snapshot at `/tmp/chocobase-verified-checkpoint`, because live working tree is changing. Its results do not validate unfinished auth/storage edits.
- Initial broader test attempt failed compilation while new admin handler calls existed before their definitions. Always verify a stable completed source state.

Fix these findings first, then continue independent full-product work from docs/agy-full-product-brief.md.
Do not stop at a plan. Record exact tests/results and truthful remaining gaps in docs/agy-result.md.
