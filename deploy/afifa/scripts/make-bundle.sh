#!/usr/bin/env bash
# Packs everything needed to run Afifa on another host into one file:
# database dump, .env, config, frontend files, recordings and the backend image.
#   /opt/afifa/scripts/make-bundle.sh   ->  /opt/afifa/backups/afifa-bundle-<date>.tar.gz
set -euo pipefail
APP_DIR="${APP_DIR:-/opt/afifa}"
cd "$APP_DIR"
umask 077
stamp="$(date -u +%F_%H%M)"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
image="$(grep -E '^AFIFA_BACKEND_IMAGE=' .env | cut -d= -f2- || true)"; image="${image:-afifa-backend:latest}"

echo "==> database dump"
docker exec afifa-db pg_dump -U maqraa -d maqraa --clean --if-exists | gzip > "$work/db.sql.gz"
gzip -t "$work/db.sql.gz"
echo "==> backend image ($image)"
docker save "$image" | gzip > "$work/backend-image.tar.gz"
echo "$image" > "$work/backend-image.name"
extra=""
[ -d demo-seed ] && extra="$extra demo-seed"
[ -d monitoring ] && extra="$extra monitoring"
[ -d landing ] && extra="$extra landing"
if [ -f /etc/default/alloy ] && grep -q '^GCLOUD_RW_API_KEY=' /etc/default/alloy && ! grep -q 'REPLACE_ME' /etc/default/alloy; then
  echo "==> monitoring credentials"
  cp /etc/default/alloy "$work/alloy.env"
fi
echo "==> packing"
out="$APP_DIR/backups/afifa-bundle-$stamp.tar.gz"
tar -czf "$out" \
  -C "$work" db.sql.gz backend-image.tar.gz backend-image.name $( [ -f "$work/alloy.env" ] && echo alloy.env ) \
  -C "$APP_DIR" .env docker-compose.yml Caddyfile livekit.yaml scripts frontend-dist data $extra
echo "bundle ok: $out ($(du -h "$out" | cut -f1))"
echo "It contains secrets (.env). Copy it with scp and keep it private."
