# Docentra developer tasks (Rust API + SvelteKit web).
#
# `just` lists the recipes. Everything here is a thin alias over cargo commands
# and the package.json scripts in web/ — no CI, deployment, or orchestration.
# `test` needs the dev database up: docker compose up -d db.

set shell := ["bash", "-euo", "pipefail", "-c"]

test_database := env("TEST_DATABASE_URL", "postgres://docentra:docentra@localhost:5432/docentra_test")

# List the recipes.
[private]
default:
    @just --list

# Format the Rust API and the web sources in place.
fmt: fmt-api fmt-web

fmt-api:
    cargo fmt --manifest-path api/Cargo.toml

fmt-web:
    cd web && bun run fmt

# Lint Rust (warnings are errors) and the web sources.
lint: lint-api lint-web

lint-api:
    cargo clippy --manifest-path api/Cargo.toml --all-targets -- -D warnings

lint-web:
    cd web && bun run lint
# Type-check the Rust API and the SvelteKit app.
check: check-api check-web

check-api:
    cargo check --manifest-path api/Cargo.toml --all-targets

check-web:
    cd web && bun run check

# Run the API test suite against a disposable database.
test: test-api

test-api:
    TEST_DATABASE_URL={{test_database}} cargo test --manifest-path api/Cargo.toml --all-targets

# Build both API binaries and the static web bundle.
build: build-api build-web

build-api:
    cargo build --manifest-path api/Cargo.toml --bin docentra-api --bin docentra-admin

build-web:
    cd web && bun run build

# Run the API against api/.env.
run:
    cargo run --manifest-path api/Cargo.toml --bin docentra-api

# Run the SvelteKit dev server.
run-web:
    cd web && bun run dev

# Serve the built web bundle.
preview-web:
    cd web && bun run preview

# Run a docentra-admin subcommand, e.g. `just admin create-owner --email a@b --name A`.
admin *args:
    cargo run --manifest-path api/Cargo.toml --bin docentra-admin -- {{args}}

# Format, lint, type-check, test and build: the gate before committing.
everything: fmt lint check test build