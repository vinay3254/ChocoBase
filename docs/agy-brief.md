# ChocoBase implementation brief for AGY

## Ownership and intended result

User asks AGY to write product code, with Codex guiding and reviewing.
Preserve existing Rust engine and Studio styling unless user explicitly chooses a PostgreSQL replacement.
Use https://github.com/supabase/supabase as reference, not a promise of immediate feature parity.
Retain applicable licenses and attribution for any reused source.

## First milestone: persistent Studio database workflow

SQL editor and Table Editor must operate on the same backend database.
Create a table with explicit columns, insert rows, select/filter/sort them, edit/delete rows,
reload browser, and restart daemon: schema and committed data must remain correct.
Backend failures must appear as errors rather than silently succeeding through local simulation.
Do not combine live data with mock rows, simulated policies, or invented metrics.

## Confirmed starting points

- Read docs/codex-review-notes.md for independently verified baseline failures and review constraints.
- frontend/src/components/SqlEditor/SqlEditorView.tsx calls /v1/sql then silently falls back to executeSqlQuery.
- frontend/src/utils/sqlEngine.ts replaces CREATE TABLE columns with id/created_at and allows repeated table names.
- SQL editor passes undefined for local insert callback.
- frontend/src/context/SupabaseContext.tsx keeps table CRUD in React/localStorage, separately from backend.
- frontend/vite.config.ts has no backend API proxy.
- src/http/mod.rs exposes /v1/sql, /v1/tables, /v1/tables/{name}, and REST routes.
- Never embed administrative backend credentials into browser bundles.
- Repository initially has untracked screenshots/; preserve user files.
- Frontend lint currently cannot start: tsc unavailable because dependencies are not installed.
- Initial cargo test --all-targets --no-fail-fast was interrupted during heavy compilation; no test success claimed.

## Requested next deliverable

First inspect code and produce a concrete design and implementation plan for review.
Do not write product code yet. Identify auth model and backend response shapes before choosing client interfaces.
Specify treatment of legacy browser demo data without deleting it automatically.
Distinguish explicit sandbox behavior from live mode; no silent fallbacks.
Define bounded tasks, relevant files, and regression checks. Note unresolved risks and questions.
Do not introduce a replacement database, deployment, billing, or broad UI redesign into this milestone.

## Implementation acceptance checks after design approval

1. CREATE TABLE uses declared schema and duplicate names report backend errors.
2. INSERT from SQL appears in Table Editor; UI inserts appear in SQL SELECT.
3. Supported filters/sorts, updates, and deletes round-trip to backend.
4. Reload and daemon restart preserve committed data.
5. API errors and network failures never report simulated success.
6. Permission failures remain failures and respect existing RLS behavior.
7. Frontend typecheck/build and targeted Rust regressions pass; include actual command output.
8. Run broader backend tests with bounded build concurrency, e.g. cargo test -j 2 --all-targets --no-fail-fast.

## Later milestones

After database integration is verified: live auth/session management and RLS UI;
storage uploads/downloads; actual realtime subscriptions; honest function execution;
backup/recovery operations; deployment and operational validation.
Each needs separate evidence and acceptance criteria. Do not label full Supabase parity complete.
