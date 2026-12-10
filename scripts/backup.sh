#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

compose_file=${COMPOSE_FILE:-docker-compose.yml}
stamp=${1:-$(date -u +%Y%m%dT%H%M%SZ)}
dir="backups/$stamp"
mkdir -p "$dir"

echo "dumping database…"
docker compose -f "$compose_file" exec -T db \
  pg_dump -U docentra -d docentra -Fc >"$dir/db.dump"

echo "archiving object storage…"
docker compose -f "$compose_file" exec -T seaweedfs \
  tar czf - -C /data . >"$dir/weed.tgz"

echo "backup written to $dir"
