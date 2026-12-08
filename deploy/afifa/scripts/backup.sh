#!/usr/bin/env bash
# Dumps the database to /opt/afifa/backups and deletes dumps older than KEEP_DAYS.
# Installed as a daily cron job by install-cron.sh.
set -euo pipefail
APP_DIR="${APP_DIR:-/opt/afifa}"
KEEP_DAYS="${KEEP_DAYS:-14}"
out="$APP_DIR/backups/db-$(date -u +%F_%H%M).sql.gz"
umask 077
docker exec afifa-db pg_dump -U maqraa -d maqraa --clean --if-exists | gzip > "$out.tmp"
gzip -t "$out.tmp"
mv "$out.tmp" "$out"
find "$APP_DIR/backups" -name 'db-*.sql.gz' -mtime +"$KEEP_DAYS" -delete
echo "backup ok: $out ($(du -h "$out" | cut -f1))"
