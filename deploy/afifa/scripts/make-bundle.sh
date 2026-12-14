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
[ -f garage.toml ] && extra="$extra garage.toml"
[ -f email-quota.env ] && extra="$extra email-quota.env"   # AF-037 settings (owner address)
# AF-008: recordings live in data/garage (Garage's files and its metadata
# database). Garage is paused while data/ is packed so the copy is consistent;
# a running recording would lose its upload, so refuse then.
paused=no
if [ "$(docker inspect -f '{{.State.Running}}' afifa-garage 2>/dev/null)" = true ]; then
  running="$(docker exec afifa-db psql -U maqraa -d maqraa -Atc \
    "SELECT count(*) FROM session_recordings WHERE status IN ('starting','active','ending')" 2>/dev/null || echo 0)"
  if [ "${running:-0}" != 0 ]; then
    echo "REFUSING: $running recording(s) running. Pack again when they have finished." >&2
    exit 1
  fi
  echo "==> pausing afifa-garage while data/ is packed (recordings cannot be played meanwhile)"
  docker pause afifa-garage >/dev/null
  paused=yes
  trap 'rm -rf "$work"; [ "$paused" = yes ] && docker unpause afifa-garage >/dev/null' EXIT
fi
echo "==> packing"
out="$APP_DIR/backups/afifa-bundle-$stamp.tar.gz"
# Run as root, tar keeps owners and modes, and restore-bundle.sh (also root)
# puts them back as they were; Garage runs as root in its container anyway.
tar -czf "$out" \
  -C "$work" db.sql.gz backend-image.tar.gz backend-image.name $( [ -f "$work/alloy.env" ] && echo alloy.env ) \
  -C "$APP_DIR" .env docker-compose.yml Caddyfile livekit.yaml scripts frontend-dist data $extra
if [ "$paused" = yes ]; then docker unpause afifa-garage >/dev/null; paused=no; fi
echo "bundle ok: $out ($(du -h "$out" | cut -f1))"
echo "It contains secrets (.env). Copy it with scp and keep it private."
