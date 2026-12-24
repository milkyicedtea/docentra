# Docentra

Docentra is a **document requirements tracker**. Organizations use it to define the documents
they need from people, ask for them, chase the ones still missing, and review what comes back.

Most teams collect documents through email, shared folders and spreadsheets, so nobody can
answer simple questions: *who still owes us a signed contract? which certificates expire this
month? was that scan actually approved?* Docentra keeps the requirement, the person responsible
and the file they delivered in one place, with an auditable trail.

## Concepts

Three things are kept apart on purpose:

- **Requirement** — what has to be collected: a title, a description, and an optional validity
  period. Once a submission is approved, the requirement stays satisfied for that many days
  and then expires.
- **Assignment** — a distribution of a requirement, with a due date. Every person it applies to
  gets their own target row, so handing a requirement to a group still leaves an unambiguous
  responsibility per member. Target statuses: `pending`, `submitted`, `in_review`, `approved`,
  `rejected`, `expired`, `waived` (always with a reason), `cancelled`.
- **Submission** — the files and notes sent in reply to an assignment. A submission moves
  through `draft`, `pending_review`, `approved` or `rejected`; a replaced one becomes
  `superseded` but stays in the history.

Uploading a file is not the same as satisfying a requirement: review is a separate decision,
and a waiver is never counted as a completion.

## What it does

- **My requests** — the documents a person still has to provide, with what is missing and what
  was sent back for correction.
- **Upload and submission** — files are uploaded straight to S3-compatible storage through
  short-lived presigned URLs; the API only issues the ticket after checking permissions.
  Accepted types are PDF, Word, Excel, PNG, JPEG, WebP, plain text and CSV, up to 25 MB each.
- **Review queue** — reviewers see pending submissions, approve them or reject them with a
  reason.
- **Waivers** — an administrator can excuse a requirement for one person, with a recorded
  reason.
- **Expiry** — requirements can expire and need renewal; expired work stays visible instead of
  silently disappearing.
- **Audit trail** — submissions, review decisions, waivers and assignments are recorded and
  shown as a timeline per requirement.
- **Live updates** — the UI listens to a server-sent event stream, so lists refresh when
  something changes elsewhere.
- **Roles and permissions** — Administrator, Reviewer and Contractor roles (lower rank means
  higher authority) with per-role permissions; the server checks every request, the UI only
  hides what a user cannot do.
- **Admin screens** — users, roles, requirements and assignments.

## Stack

| Area | Choice |
| --- | --- |
| Backend | Rust + Rocket 0.5, REST under `/api/v1` |
| Database | PostgreSQL 17, migrations embedded with refinery |
| Connection pool | `deadpool-postgres` |
| File storage | any S3-compatible service (`aws-sdk-s3`, presigned URLs) |
| Real-time | Server-Sent Events (`/api/v1/events`) |
| Frontend | SvelteKit 5 (Svelte 5 runes), TypeScript, Tailwind CSS 4 |
| Frontend build | static SPA via `@sveltejs/adapter-static`, `ssr` disabled |
| Lint / format | Biome (web), `rustfmt` + `clippy` (API) |
| Toolchain | Bun 1.4, `just` |
| Deployment | one Docker image, Caddy in front, SeaweedFS as local S3 |

In release builds the Rust API also serves the built web bundle, so production is a single
process behind Caddy. It returns the SPA shell for any non-API path that isn't a static
asset. Debug builds (`just run`) do not serve `web/build`; the Vite dev server owns the SPA.

## Layout

```
api/                 Rust API
  src/<domain>.rs    business logic per domain
  src/routes/        Rocket handlers, one module per domain
  src/bin/           docentra-admin (create-owner)
  migrations/        V<n>__<name>.sql, applied on startup
  tests/             end-to-end flow test
web/                 SvelteKit SPA
  src/lib/           API client, session state, SSE, helpers, components
  src/routes/        pages: dashboard, assignment, review, admin, login
infra/               Caddyfile, SeaweedFS S3 credentials
scripts/             backup and restore helpers
justfile             task aliases for cargo and bun
```

## Running locally

Prerequisites: Rust (1.100+), Bun 1.4+, Docker, and [`just`](https://github.com/casey/just).

```sh
cp template.docker-compose.yml docker-compose.yml
cp template.env .env          # dev credentials
docker compose up -d postgres seaweedfs   # infra only; API runs via just run
just run                      # API on http://127.0.0.1:8000, migrations run on startup
just run-web                  # Vite dev server on http://127.0.0.1:5173, /api proxied
```

`template.env` targets the compose network (`POSTGRES_HOST=docentra-db`,
`S3_ENDPOINT=http://docentra-seaweed:8333`). To run the API on the host with `just run`,
set `POSTGRES_HOST=localhost` and `S3_ENDPOINT=http://localhost:8333`, and uncomment the
`5432`/`8333` port mappings in `docker-compose.yml`.

The first account has to be created from the command line, because there is no public
sign-up:

```sh
just admin create-owner --email admin@example.com --name "Admin"
```

`S3_ENDPOINT` ends up inside presigned URLs that the browser follows, so point it at a storage
host the browser can reach (in production, the public storage hostname, not the container
name).

## Development

| Command | What it does |
| --- | --- |
| `just fmt` | `cargo fmt` + Biome formatting (writes) |
| `just lint` | `clippy -D warnings` + `biome check` |
| `just check` | `cargo check --all-targets` + `svelte-check` |
| `just test` | Rust tests against a disposable database |
| `just build` | API binaries + static `web/build` |
| `just everything` | all of the above, in order |

`just test` expects a database at `TEST_DATABASE_URL`, defaulting to
`postgres://docentra:docentra@localhost:5432/docentra_test`; create it once with
`createdb docentra_test` (or `docker compose exec postgres createdb -U docentra docentra_test`).

CI runs the same gates on push and pull request: rustfmt, clippy and tests on the backend
(with a PostgreSQL service), and install, lint, type-check and build on the frontend.

## Deployment

The `Dockerfile` builds the web bundle and both Rust binaries, and ships them in one Debian
image that runs `docentra-api` on port 8000. The compose stack adds PostgreSQL and
SeaweedFS; TLS and public hostnames are handled by an external Caddy on the `caddy_net`
network (uncomment the network in `docker-compose.yml` and use `infra/Caddyfile`):

```sh
cp template.docker-compose.yml docker-compose.yml
cp template.env .env                # fill in passwords, public hostnames, bucket credentials
docker compose build
docker compose up -d
```

`scripts/backup.sh` and `scripts/restore.sh` dump and restore the database and the bucket
volume.

## API notes

- Everything lives under `/api/v1`; the frontend never talks to PostgreSQL or S3 credentials.
- Authentication is an httpOnly session cookie (`docentra_session`) issued by `/auth/login`.
- Errors are RFC 9457 `application/problem+json` bodies.
- Lists are cursor-paginated (`limit` defaults to 50, capped at 100).
- Live updates are SSE: subscribe once, receive typed events with the data needed to refresh
  the affected view.
