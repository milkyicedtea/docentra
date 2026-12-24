# Project Rules

Document-requirement platform: Rust/Rocket API + SvelteKit 5 SPA, PostgreSQL, S3-compatible
object storage. Bun is the JS toolchain; `just` is the only task entry point.

## Version control

For version control practices, see the `COMMIT.md` file.

## Repository

- `api/` — Rust backend (bins `docentra-api`, `docentra-admin`). Owns business rules,
  authorization, SQL and object-storage credentials. Mounts `/api/v1` and, in release builds
  only (`cfg(not(debug_assertions))`), serves `web/build` through Rocket's `FileServer` with a
  404 catcher returning the SPA shell for non-API/non-asset paths (`api/src/spa.rs`). Debug
  builds return JSON 404s so Vite owns the frontend. One Docker image holds both.
- `web/` — SvelteKit 5, `@sveltejs/adapter-static` with `fallback: 'index.html'`, `ssr = false`
  and `prerender = false` in `src/routes/+layout.ts`. It is a client-side SPA, not a
  SvelteKit server app.
- `justfile` — thin aliases over `cargo` and the `web/package.json` scripts. No CI, deploy or
  environment lanes.
- `template.env` and `template.docker-compose.yml` are committed templates; `.env` and
  `docker-compose.yml` are gitignored copies for local or deployment use. `STATIC_DIR` is not
  configurable: the bundle is always read from `web/build` relative to cwd (`/app/web/build`
  in the image).
- `biome.json` — formatter/linter for `web/src`, `web/*.config.ts` and the Svelte components.

## Domain semantics

These are invariants, not suggestions — they shape schema, API and UI names:

- **Requirement ≠ assignment ≠ submission.** A requirement is what is needed, an assignment
  is that requirement given to one person, a submission is the reply. Keep the three in
  separate tables, endpoints and types; never collapse an assignment into its requirement.
- **Uploaded ≠ approved.** Creating or finalizing a submission moves the assignment to
  `in_review`, never to `approved`. Only a review decision approves.
- **Group assignment keeps individual responsibility.** Distribution to a team creates one
  assignment per member; there is no aggregate status that hides who is missing.
- **Waived ≠ completed.** A waiver needs a reason, is stored as `waived`, and never counts as
  a satisfied requirement in progress reporting.
- **History is append-only.** Rejected and superseded submissions stay readable; corrections
  create new submissions. Do not hard-delete submissions, decisions or audit rows.
- **Expiry is part of validity.** `expired` means it was once satisfied and is no longer;
  missing work stays `pending`. Do not merge the two.
- The application is **single-tenant**: one instance owns one database, and there is no
  organization/tenant column. Do not invent tenancy scoping; authorization is per user, role
  and permission.
- Prefer the smallest workflow that answers "what is required, from whom, what was submitted,
  what needs review, what is missing or expiring". Do not add configurable workflow engines.

## TypeScript / Svelte

- **No `any`**. Use `unknown` + a type guard, or a proper interface/type.
- **No inline object types** in function signatures, props or callbacks. Extract them to a
  named `interface` or `type`.
- Use `interface` for object shapes (preferred), `type` for unions/utility types.
- Svelte 5 runes only (`$state`, `$derived`, `$effect`). No `svelte/store`, no legacy
  `export let` reactivity.
- Keep `$effect` minimal: sync external state (document title, route params) only. Load data
  in `onMount` or in an explicit `load()` function called from an event handler; after a
  mutation, call `load()` again rather than patching local state.
- Shared reactive state lives in `src/lib/session.svelte.ts` (`session`, `refresh`, `can`,
  `canAny`). Components read it through `$derived`/function calls and send mutations through
  `#lib/api`; they never own a second copy of session state.
- No SvelteKit server surface: no `+page.server.ts`, `+layout.server.ts`, `+server.ts`,
  form actions or `load` exports. Adding one breaks the static-adapter model.
- API payload types live in `src/lib/api.ts` next to the client. Mirror the Rust response
  shapes exactly: snake_case fields (`created_at`, `display_name`), UUIDs and timestamps as
  `string`, nullable fields as `T | null`. Do not introduce camelCase or client-side enums
  for server status strings.
- Cast only at true boundaries (DOM: `event.currentTarget as HTMLInputElement`, a parsed
  response after a runtime shape check). Never `as` to silence a type error.
- No non-null assertions. Guard instead: `if (!assignment) return`, then use the narrowed
  value. Optional chaining is only correct when the caller tolerates `undefined`.
- Arrays use `Array<T>` (Biome `useConsistentArrayType` with `syntax: "generic"`).

## Imports

- Use `#lib/...` for everything under `src/lib`; never `./...`/`../...` (the only relative
  import is `../app.css` in `src/routes/+layout.svelte`).
- `.svelte` imports carry the extension (`#lib/components/Pagination.svelte`). `.ts` modules
  may be imported extensionless (`#lib/api`, `#lib/session.svelte`) — `web/tsconfig.json`
  `paths` covers the type check and `web/package.json#imports` covers Vite/rolldown. Both
  mappings must be updated together if `src/lib` ever moves.
- Import ordering is owned by Biome's `assist/source/organizeImports`; don't hand-sort.

## Style

- Biome is the formatter and linter: single quotes, no semicolons, 2-space indent, 100
  columns, ES5 trailing commas. Svelte components are formatted through the experimental
  HTML formatter (`html.formatter.enabled` + `indentScriptAndStyle`), so `<script>` bodies
  keep their indentation.
- Never fight the formatter by hand. Run `just fmt` (writes) and `just lint` (read-only,
  exits 0 with warnings) instead.
- Every `<button>` carries an explicit `type`: `type="submit"` inside a form's submit
  control, `type="button"` for every other button (`lint/a11y/useButtonType`).
- Styling is Tailwind utilities in markup. `src/app.css` holds the design tokens and shared
  classes; do not add global CSS files. A component-scoped `<style>` block is allowed only
  for what utilities cannot express (e.g. the chevron transition in `assignments/[id]`).

## Data and security

- Every read/write goes through the Rust API under `/api/v1`. The frontend never touches
  PostgreSQL and never sees S3 credentials.
- `api<T>(path, init)` from `src/lib/api.ts` is the only HTTP wrapper: it prefixes
  `/api/v1`, sends `credentials: 'same-origin'`, sets JSON `Content-Type` when there is a
  body, throws `ApiError` on non-2xx and returns `undefined` for 204. Show failures with
  `errorMessage(caught)`.
- Raw `fetch` is allowed only where the browser must talk to object storage directly: the
  presigned `PUT ticket.upload_url` in `routes/assignments/[id]/+page.svelte`.
- Authentication is an httpOnly session cookie set by the backend. The client only holds
  `Me` (`session.user`); permissions are checked with `can`/`canAny`.
- Permission checks in components are cosmetic. The server enforces every permission with
  the `AuthUser` guard; never rely on hidden UI as authorization.
- Live updates come from `onServerEvent(kinds, handler)` in `src/lib/events.ts` (one
  `EventSource` per subscriber, 150 ms coalescing, auto-reconnect). Kinds are listed in
  `KINDS`; a new kind must be added there and emitted by the backend `Bus`
  (`emit_all`/`emit_user` in `api/src/events.rs`) with the same name.

## Backend (Rust)

- Rocket, one domain per pair: logic in `api/src/<domain>.rs`, handlers in
  `api/src/routes/<domain>.rs`, registered in `routes::all()` (mounted at `/api/v1`).
- Errors go through `ApiError` (`api/src/error.rs`), which renders RFC 9457
  `application/problem+json`: `bad_request`, `unauthorized`, `forbidden`, `not_found`,
  `conflict`, `unprocessable`, `internal`, plus `with_errors` for field-level detail. Do not
  return bare strings or `Status` with no body for user-facing failures.
- Map unique-violation constraint failures through `is_unique_violation` to a 409 conflict;
  everything else is an internal error. Never leak SQL or internal messages to the client.
- List endpoints use `PageQuery` (`api/src/pagination.rs`): opaque cursor, `limit` default 50
  clamped to 100. Keep lists paginated; no offset pagination, no raising the cap.
- SQL goes through `deadpool-postgres`. Columns are snake_case; serde emits the struct
  fields as-is, so API payloads stay snake_case and must match `web/src/lib/api.ts`.
- Errors and logging use `tracing` macros (`error!`, `warn!`, `info!`, `debug!`). Never
  `println!`/`eprintln!`, and never log session tokens, cookies, presigned URLs or secrets.
- Migrations are append-only `api/migrations/V<n>__<name>.sql` (refinery). Never edit or
  renumber an applied migration; add a new one.
- `cargo fmt` clean and `cargo clippy --all-targets -- -D warnings` clean before committing.

## Process

- When tasks do not depend on each other, parallel agents are welcome.
- Before considering work done, run the gate:
  - `just check` — `cargo check --all-targets` + `svelte-kit sync && svelte-check`
  - `just lint` — `cargo clippy -D warnings` + `biome check`
  - `just fmt` — `cargo fmt` + `biome format --write`
  - `just build` — API binaries + static `web/build`
  - `just test` — Rust tests; needs the dev database up (`docker compose up -d postgres`) and
    reads `TEST_DATABASE_URL` (defaults to the local `docentra_test` database)
  - `just everything` runs fmt, lint, check, test and build in order.
- Never start the API, the Vite dev server or a browser during verification unless
  explicitly asked; the developer runs application services.
- Generated output is never edited by hand: `web/.svelte-kit/`, `web/build/`,
  `web/node_modules/`, `api/target/`.
