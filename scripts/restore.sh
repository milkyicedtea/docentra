#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

compose_file=${COMPOSE_FILE:-docker-compose.yml}
dir=${1:-}
if [[ -z "$dir" || ! -f "$dir/db.dump" || ! -f "$dir/weed.tgz" ]]; then
  echo "usage: scripts/restore.sh <backup-dir>" >&2
  exit 2
fi

read -r -p "Restore $dir over the current database and object storage? type 'yes': " answer
[[ "$answer" == "yes" ]] || exit 1

docker compose -f "$compose_file" stop api caddy >/dev/null 2>&1 || true

echo "restoring database…"
docker compose -f "$compose_file" exec -T db \
  pg_restore -U docentra -d docentra --clean --if-exists --no-owner <"$dir/db.dump"

echo "restoring object storage…"
volume=$(docker compose -f "$compose_file" config --format json |
  jq -r '.volumes.weed.name // "docentra_weed"')
docker run --rm -v "$volume:/data" -v "$PWD/$dir:/backup:ro" alpine \
  sh -c 'rm -rf /data/* && tar xzf /backup/weed.tgz -C /data'

docker compose -f "$compose_file" start api caddy >/dev/null 2>&1 || true
echo "restore complete"
