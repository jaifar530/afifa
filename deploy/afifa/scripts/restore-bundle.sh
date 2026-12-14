#!/usr/bin/env bash
# Restores a bundle made by make-bundle.sh onto a host prepared with bootstrap-server.sh.
#   scripts/restore-bundle.sh /path/to/afifa-bundle-<date>.tar.gz
# Afterwards: edit /opt/afifa/.env if the domain changes, point DNS at this host,
# then `docker compose up -d`. Caddy gets certificates by itself.
set -euo pipefail
bundle="${1:?usage: restore-bundle.sh <bundle.tar.gz>}"
APP_DIR="${APP_DIR:-/opt/afifa}"
mkdir -p "$APP_DIR"/{backups,images}
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT

echo "==> unpacking"
# As root, tar and cp -a keep owners and modes, so data/garage (AF-008
# recordings) comes back exactly as Garage left it.
tar -xzf "$bundle" -C "$work"
mv "$work/db.sql.gz" "$work/backend-image.tar.gz" "$work/backend-image.name" "$APP_DIR/images/"
[ -f "$work/alloy.env" ] && mkdir -p "$work/monitoring" && mv "$work/alloy.env" "$work/monitoring/alloy.env"
cp -a "$work/." "$APP_DIR/"
[ -f "$APP_DIR/monitoring/alloy.env" ] && chmod 600 "$APP_DIR/monitoring/alloy.env"
chmod 600 "$APP_DIR/.env"; chmod +x "$APP_DIR"/scripts/*.sh
[ -f "$APP_DIR/email-quota.env" ] && chmod 600 "$APP_DIR/email-quota.env"
cd "$APP_DIR"

echo "==> backend image"
gunzip -c images/backend-image.tar.gz | docker load

echo "==> database"
docker compose up -d afifa-db
until docker exec afifa-db pg_isready -U maqraa -d maqraa >/dev/null 2>&1; do sleep 2; done
gunzip -c images/db.sql.gz | docker exec -i afifa-db psql -q -U maqraa -d maqraa -v ON_ERROR_STOP=1 >/dev/null

echo "==> start"
docker compose up -d
docker compose ps
"$APP_DIR/scripts/install-cron.sh"
echo "Restored. Check: $APP_DIR/scripts/status.sh"
if grep -qE '^COMPOSE_PROFILES=.*recording' .env; then echo "Recording: $APP_DIR/scripts/recording-init.sh --after-start"; fi
[ -x "$APP_DIR/monitoring/install-alloy.sh" ] && echo "Monitoring: run $APP_DIR/monitoring/install-alloy.sh"
