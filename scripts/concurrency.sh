#!/usr/bin/env bash
# Runs the tests the suite leaves out because they need a database without the transaction a test runs in, against a
# PostgreSQL 18, a MySQL 8.4 and a MariaDB 11.8 of its own and SQLite: changes of one meeting at the same time. Run it
# after a change to how a change locks its meeting; CI runs them, too, with every change. The test against a live
# LiveKit server stays out. The databases are removed at the end;
# the SQLite file goes into a folder of its own under $TMPDIR, removed as well. The tests empty the database they are
# given, so they run only when MEETINGS_CONCURRENCY names the same database as DATABASE_URL, as here. It reaches the
# databases at their containers' addresses, which Docker on Linux offers to the host and Docker Desktop on macOS and
# Windows doesn't.
set -euo pipefail

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
run="laravel-rust-meetings-concurrency-$$"
sqlite=$(mktemp -d)

cleanup() {
    docker rm -fv "$run-postgres" "$run-mysql" "$run-mariadb" >/dev/null 2>&1 || true
    rm -rf -- "${sqlite:?}"
}
trap cleanup EXIT
docker run -d --name "$run-postgres" -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=laravel postgres:18-alpine >/dev/null
docker run -d --name "$run-mysql" -e MYSQL_ROOT_PASSWORD=root -e MYSQL_DATABASE=laravel mysql:8.4 >/dev/null
docker run -d --name "$run-mariadb" -e MARIADB_ROOT_PASSWORD=root -e MARIADB_DATABASE=laravel mariadb:11.8 >/dev/null
until docker exec "$run-postgres" pg_isready -U postgres -h 127.0.0.1 >/dev/null 2>&1; do sleep 1; done
until docker exec "$run-mysql" mysqladmin ping -h 127.0.0.1 -proot >/dev/null 2>&1; do sleep 2; done
until docker exec "$run-mariadb" mariadb-admin ping -h 127.0.0.1 -proot >/dev/null 2>&1; do sleep 2; done
# A ping answers before the server takes connections from outside.
sleep 5

address() { docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$1"; }
cd "$root"
failed=0
for database in "postgres://postgres:postgres@$(address "$run-postgres")/laravel PostgreSQL" \
    "mysql://root:root@$(address "$run-mysql")/laravel MySQL" \
    "mariadb://root:root@$(address "$run-mariadb")/laravel MariaDB" \
    "sqlite://$sqlite/concurrency.sqlite?mode=rwc SQLite"; do
    echo "== ${database#* }"
    MEETINGS_CONCURRENCY="${database%% *}" DATABASE_URL="${database%% *}" \
        cargo test --all-features --locked --test meetings -- --ignored --skip live_ --test-threads=1 || failed=1
done
exit "$failed"
