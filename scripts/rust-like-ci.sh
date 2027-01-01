#!/usr/bin/env bash
# Runs the steps of CI's Rust, Core alone, Features and database jobs with the Rust they use, .github/rust-version,
# which rustup installs on the image rust:1, as Docker Hub may get a release's image only days after it; against a
# Postgres 18, a MySQL 8.4 and a MariaDB 11.8 of its own as CI's services, and SQLite. The local toolchain may be
# another one, and a newer clippy finds what an older one doesn't. `scripts/rust-like-ci.sh 1.102.0` tries another
# version, as before raising .github/rust-version.
#
# Downloads and builds are kept in ~/.cache/laravel-rust-meetings-ci/<version>, owned by you; delete the folder to
# free the space. The databases and their network are removed at the end.
set -euo pipefail

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
version=${1:-$(cat "$root/.github/rust-version")}
image="laravel-rust-meetings-ci:$version"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/laravel-rust-meetings-ci/$version"
run="laravel-rust-meetings-ci-$$"
mkdir -p "$cache/cargo" "$cache/target"

printf '%s\n' 'FROM rust:1' \
    "RUN rustup toolchain install $version --profile minimal -c rustfmt,clippy && rustup default $version" |
    docker build -q -t "$image" - >/dev/null

cleanup() {
    docker rm -fv "$run-postgres" "$run-mysql" "$run-mariadb" >/dev/null 2>&1 || true
    docker network rm "$run" >/dev/null 2>&1 || true
}
trap cleanup EXIT
docker network create "$run" >/dev/null
# The databases keep their data in memory: the tests wait on the disk, not on the processor.
docker run -d --name "$run-postgres" --network "$run" --network-alias postgres \
    --tmpfs /var/lib/postgresql:rw,size=2g \
    -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=laravel postgres:18-alpine >/dev/null
docker run -d --name "$run-mysql" --network "$run" --network-alias mysql \
    --tmpfs /var/lib/mysql:rw,size=2g \
    -e MYSQL_ROOT_PASSWORD=root -e MYSQL_DATABASE=laravel mysql:8.4 >/dev/null
docker run -d --name "$run-mariadb" --network "$run" --network-alias mariadb \
    --tmpfs /var/lib/mysql:rw,size=2g \
    -e MARIADB_ROOT_PASSWORD=root -e MARIADB_DATABASE=laravel mariadb:11.8 >/dev/null
until docker exec "$run-postgres" pg_isready -U postgres -h 127.0.0.1 >/dev/null 2>&1; do sleep 1; done
until docker exec "$run-mysql" mysqladmin ping -h 127.0.0.1 -proot >/dev/null 2>&1; do sleep 1; done
until docker exec "$run-mariadb" healthcheck.sh --connect --innodb_initialized >/dev/null 2>&1; do sleep 1; done
# A database of its own on each server for the tests that empty theirs: changes at the same time and the measurements.
docker exec "$run-postgres" psql -q -U postgres -c 'create database concurrency'
docker exec "$run-mysql" mysql -uroot -proot -e 'create database concurrency' 2>/dev/null
docker exec "$run-mariadb" mariadb -uroot -proot -e 'create database concurrency'

# As yourself, so nothing in the repository or the cache belongs to root.
docker run --rm --network "$run" --user "$(id -u):$(id -g)" \
    -v "$root:/work" -w /work \
    -v "$cache/cargo:/cache/cargo" -v "$cache/target:/cache/target" \
    -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target -e CARGO_BUILD_BUILD_DIR=/cache/target \
    -e HOME=/tmp -e CARGO_TERM_COLOR=always -e CARGO_INCREMENTAL=0 \
    -e DATABASE_URL=postgres://postgres:postgres@postgres:5432/laravel \
    "$image" bash -euo pipefail -c '
        step() { echo "== $*"; "$@"; }
        # The tests the suite leaves out, on a database of their own that MEETINGS_CONCURRENCY hands over.
        own() { MEETINGS_CONCURRENCY="$1" DATABASE_URL="$1" step cargo test --all-features --locked --test meetings -- \
            --ignored --skip live_ --test-threads=1; }
        rustc --version
        step cargo fmt --all --check
        step scripts/check-spelling.sh
        step cargo clippy --all-targets --all-features --locked -- -D warnings
        step scripts/check-features.sh
        step cargo test --all-features --locked
        own postgres://postgres:postgres@postgres:5432/concurrency
        step cargo clippy --all-targets --locked -- -D warnings
        step cargo test --locked
        DATABASE_URL=mysql://root:root@mysql:3306/laravel step cargo test --all-features --locked
        own mysql://root:root@mysql:3306/concurrency
        DATABASE_URL=mariadb://root:root@mariadb:3306/laravel step cargo test --all-features --locked
        own mariadb://root:root@mariadb:3306/concurrency
        # laravel-rust swaps the test copies of an SQLite database unreliably in parallel.
        DATABASE_URL="sqlite:///tmp/meetings.sqlite?mode=rwc" step cargo test --all-features --locked -- --test-threads=1
        own "sqlite:///tmp/concurrency.sqlite?mode=rwc"
        RUSTDOCFLAGS="-D warnings" step cargo doc --no-deps --all-features --features laravel-rust/database-postgres --locked
    '
