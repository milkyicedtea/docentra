# Docentra developer tasks (Rust API + SvelteKit web).
#
# `just` lists the recipes. Everything here is a thin alias over cargo commands
# and the package.json scripts in web/ — no CI, deployment, or orchestration.
# `test` starts a disposable Postgres container unless TEST_DATABASE_URL is set.

set shell := ["bash", "-euo", "pipefail", "-c"]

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
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -n "${TEST_DATABASE_URL:-}" ]]; then
        cargo test --manifest-path api/Cargo.toml --all-targets
        exit 0
    fi
    container="docentra-test-db-$$"
    cleanup() {
        docker rm -f "$container" >/dev/null 2>&1 || true
    }
    trap cleanup EXIT
    docker run --rm -d --name "$container" \
        -e POSTGRES_USER=docentra \
        -e POSTGRES_PASSWORD=docentra \
        -e POSTGRES_DB=docentra_test \
        -p 127.0.0.1::5432 \
        postgres:18 >/dev/null
    for _ in $(seq 1 60); do
        if docker exec "$container" pg_isready -h 127.0.0.1 -p 5432 -U docentra -d docentra_test >/dev/null 2>&1; then
            break
        fi
        sleep 0.5
    done
    docker exec "$container" pg_isready -h 127.0.0.1 -p 5432 -U docentra -d docentra_test >/dev/null
    published="$(docker port "$container" 5432/tcp | head -n 1)"
    port="${published##*:}"
    export TEST_DATABASE_URL="postgres://docentra:docentra@127.0.0.1:${port}/docentra_test"
    cargo test --manifest-path api/Cargo.toml --all-targets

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