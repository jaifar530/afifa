#!/usr/bin/env bash
# Builds on this machine and ships to a server over SSH. Works with any host
# that was prepared with bootstrap-server.sh (Time4VPS, AWS, DigitalOcean, ...).
#
#   deploy/afifa/deploy.sh <ssh-host> config     # compose file, Caddyfile, livekit.yaml, garage.toml, scripts, landing pages
#                                                # (refuses to recreate afifa-livekit unless AFIFA_ALLOW_LIVEKIT_RESTART=yes)
#   deploy/afifa/deploy.sh <ssh-host> frontend   # build the frontend and publish it
#   deploy/afifa/deploy.sh <ssh-host> backend    # build the backend image and switch to it
#   deploy/afifa/deploy.sh <ssh-host> all
#   deploy/afifa/deploy.sh <ssh-host> videos <dir> # AF-042: the help videos, from a folder made by
#                                                # help-videos/prepare.sh, to $APP_DIR/help-videos
#                                                # (nothing is restarted; never part of "all")
#
# Needs Docker on this machine. Run from Git Bash on Windows.
set -euo pipefail
host="${1:?usage: deploy.sh <ssh-host> config|frontend|backend|all|videos <dir>}"
what="${2:?usage: deploy.sh <ssh-host> config|frontend|backend|all|videos <dir>}"
APP_DIR="${APP_DIR:-/opt/afifa}"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
sha="$(git -C "$root" rev-parse --short HEAD)"
SSH="ssh -o BatchMode=yes $host"

deploy_config() {
  # --overwrite keeps the same files on disk, which the containers have mounted,
  # so Caddy picks the change up with a reload and nobody is disconnected.
  # A change to livekit.yaml needs: docker compose restart afifa-livekit
  # (that drops people who are in a live session, so do it outside teaching hours).
  echo "==> config -> $host:$APP_DIR"
  # Staged first: nothing on the server changes until the LiveKit check passes.
  tar -C "$here" -czf - docker-compose.yml docker-compose.recording.yml Caddyfile livekit.yaml garage.toml scripts monitoring \
    | $SSH "rm -rf $APP_DIR/.deploy-new && mkdir -p $APP_DIR/.deploy-new && tar -C $APP_DIR/.deploy-new --no-same-owner -xzf -"
  # AF-007: refuse when the new compose file (with the server's .env) would
  # recreate afifa-livekit, unless AFIFA_ALLOW_LIVEKIT_RESTART=yes. Then install
  # the staged files in place. $APP_DIR and the switch are filled in here.
  $SSH 'bash -s' <<REMOTE
set -euo pipefail
cd $APP_DIR
if ! APP_DIR=$APP_DIR AFIFA_ALLOW_LIVEKIT_RESTART=${AFIFA_ALLOW_LIVEKIT_RESTART:-} bash .deploy-new/scripts/check-livekit-restart.sh .deploy-new/docker-compose.yml; then
  rm -rf .deploy-new
  exit 1
fi
tar -C .deploy-new -cf - . | tar -C $APP_DIR --overwrite --no-same-owner -xf -
rm -rf .deploy-new
chmod +x scripts/*.sh monitoring/*.sh
scripts/install-cron.sh >/dev/null   # AF-037: schedules live in install-cron.sh
if [ -d /etc/alloy ]; then
  install -m 644 monitoring/config.alloy /etc/alloy/config.alloy
  if systemctl is-active -q alloy; then systemctl reload alloy; fi
fi
docker compose config -q
docker compose up -d
docker exec afifa-web caddy reload --config /etc/caddy/Caddyfile >/dev/null 2>&1 || echo "note: caddy reload did not run (afifa-web just started?)"
docker compose ps --format 'table {{.Name}}\t{{.Status}}'
REMOTE
  # Landing, privacy and terms pages (AF-014). Emptied and refilled in place:
  # the directory is bind-mounted into afifa-web, so it must not be replaced.
  tar -C "$here/landing/site" -czf - . \
    | $SSH "mkdir -p $APP_DIR/landing && find $APP_DIR/landing -mindepth 1 -delete && tar -C $APP_DIR/landing --no-same-owner -xzf - && chmod -R a+rX $APP_DIR/landing"
}

deploy_frontend() {
  # AF-012: this website signs teachers and students in with Google only and
  # relies on the backend that reports password_login in /api/config. Publishing
  # it in front of an older backend would change sign-in under the old rules, so
  # the backend has to be deployed first.
  if ! $SSH "curl -fsS -m 10 http://127.0.0.1:3400/api/config" | grep -q '"password_login"'; then
    echo "REFUSING: the backend on $host predates AF-012 (no password_login in /api/config). Deploy the backend first." >&2
    exit 1
  fi
  # Public build settings (the Turnstile site key). The matching secret,
  # TURNSTILE_SECRET_KEY, lives only in the server's .env.
  turnstile_site_key=""
  if [ -f "$here/frontend.env" ]; then
    turnstile_site_key="$(grep -E '^VITE_TURNSTILE_SITE_KEY=' "$here/frontend.env" | tail -1 | cut -d= -f2- | tr -d '\r"' | xargs)"
  fi
  turnstile_site_key="${VITE_TURNSTILE_SITE_KEY:-$turnstile_site_key}"
  echo "==> building frontend ($sha), Turnstile site key: ${turnstile_site_key:-none}"
  out="$(mktemp -d)"; trap 'rm -rf "$out"' RETURN
  docker build -q -f "$root/deploy/docker/Dockerfile.frontend" --build-arg "VITE_TURNSTILE_SITE_KEY=$turnstile_site_key" --target dist --output "$out" "$root"
  test -f "$out/index.html"
  # With the secret set on the server, a bundle whose register form carries the
  # Turnstile widget but not the site key cannot register anyone. A bundle with no
  # widget at all (AF-012: the register page is Google-only) needs no key.
  if [ -n "$turnstile_site_key" ] && ! grep -rqF "$turnstile_site_key" "$out/assets"; then
    if grep -rqF "challenges.cloudflare.com/turnstile" "$out/assets"; then
      echo "REFUSING: the build has the Turnstile widget but not the Turnstile site key." >&2
      exit 1
    fi
    echo "==> no Turnstile widget in this build (Google-only register page); the site key is not needed"
  fi
  echo "==> publishing to $host"
  tar -C "$out" -czf - . | $SSH "set -e; cd $APP_DIR; rm -rf frontend-dist.new; mkdir frontend-dist.new; tar -C frontend-dist.new -xzf -; rm -rf frontend-dist.prev; mv frontend-dist frontend-dist.prev; mv frontend-dist.new frontend-dist; docker compose up -d --force-recreate afifa-web >/dev/null; echo published; ls frontend-dist | head -5"
  echo "Roll back with: ssh $host 'cd $APP_DIR && rm -rf frontend-dist && mv frontend-dist.prev frontend-dist && docker compose up -d --force-recreate afifa-web'"
}

deploy_backend() {
  # Guard: sqlx refuses to start if the database has a migration the code does not know.
  repo_max="$(ls "$root/backend/migrations" | grep -oE '^[0-9]+' | sort -n | tail -1 | sed 's/^0*//')"
  db_max="$($SSH "docker exec afifa-db psql -U maqraa -d maqraa -Atc 'select coalesce(max(version),0) from _sqlx_migrations'")"
  echo "==> migrations: source has up to $repo_max, database is at $db_max"
  if [ "$repo_max" -lt "$db_max" ]; then
    echo "REFUSING: this source is older than the database on $host. Deploying it would stop the backend from starting." >&2
    exit 1
  fi
  echo "==> building backend ($sha)"
  docker build -q -f "$root/deploy/docker/Dockerfile.backend" -t "afifa-backend:$sha" "$root"
  # Rollback note: the new image applies its migrations on start. /health is polled
  # every 3 s for up to 60 s. If it never answers, the new container is stopped
  # first (a slow one could otherwise still write a migration record after the
  # clean-up), then the migration records above $db_max are deleted, and only then
  # does the previous image start (sqlx refuses to start when the database knows a
  # migration the code does not). The new tables and columns stay; new migrations
  # are written idempotent (IF NOT EXISTS) so a later deploy can apply them again.
  echo "==> backup, ship, switch"
  $SSH "$APP_DIR/scripts/backup.sh"
  docker save "afifa-backend:$sha" | gzip -1 | $SSH "gunzip | docker load"
  # $APP_DIR, $sha and $db_max are filled in here; \$... runs on the server.
  $SSH 'bash -s' <<EOF
set -e
cd $APP_DIR
prev=\$(grep -E '^AFIFA_BACKEND_IMAGE=' .env | cut -d= -f2-)
sed -i 's|^AFIFA_BACKEND_IMAGE=.*|AFIFA_BACKEND_IMAGE=afifa-backend:$sha|' .env
docker compose up -d afifa-backend
healthy=no
for _ in \$(seq 1 20); do
  sleep 3
  if curl -fsS -m 5 http://127.0.0.1:3400/health >/dev/null 2>&1; then healthy=yes; break; fi
done
if [ "\$healthy" = yes ]; then
  echo 'backend healthy'
else
  echo 'backend NOT healthy after 60 s, rolling back'
  docker compose stop afifa-backend || docker kill afifa-backend || true
  docker exec afifa-db psql -U maqraa -d maqraa -qc 'DELETE FROM _sqlx_migrations WHERE version > $db_max'
  sed -i "s|^AFIFA_BACKEND_IMAGE=.*|AFIFA_BACKEND_IMAGE=\$prev|" .env
  docker compose up -d afifa-backend
  exit 1
fi
EOF
}

# frontend/backend replace what users run, so they need an explicit opt-in.
# AF-042: the help videos. They are not in git (the fork is public; about
# 150 MB once prepared). Only <SERIES>/<name>.mp4 and .vtt files with a valid
# file key are sent. They land in $APP_DIR/help-videos, which afifa-backend
# mounts read-only at /app/help-videos (HELP_VIDEOS_DIR): new files are seen
# at once, nothing restarts. Each file is unpacked beside the folder and then
# renamed into place, so a video someone is watching is never rewritten
# under her. Files are added or replaced, never deleted. The database backup
# skips them (backup.sh dumps the database only, and make-bundle.sh packs
# data/, not help-videos/): after a move to another host, run this again.
deploy_videos() {
  local dir="${1:?usage: deploy.sh <ssh-host> videos <dir made by help-videos/prepare.sh>}"
  dir="${dir%/}"
  [ -d "$dir" ] || { echo "no such directory: $dir" >&2; exit 1; }
  local files
  files="$(cd "$dir" && find . -mindepth 2 -maxdepth 2 -type f \( -name '*.mp4' -o -name '*.vtt' \) | sed 's|^\./||' \
    | grep -E '^[A-Z]{1,3}/[A-Za-z0-9][A-Za-z0-9_-]{0,119}\.(mp4|vtt)$' | sort || true)"
  if [ -z "$files" ]; then
    echo "REFUSING: no <SERIES>/<name>.mp4 in $dir (make it with deploy/afifa/help-videos/prepare.sh)" >&2
    exit 1
  fi
  echo "==> videos -> $host:$APP_DIR/help-videos ($(grep -c '\.mp4$' <<<"$files") videos, $(grep -c '\.vtt$' <<<"$files") subtitle files)"
  # shellcheck disable=SC2086
  (cd "$dir" && tar -cf - $files) | $SSH "set -e
d=$APP_DIR/help-videos
in=$APP_DIR/.help-videos-incoming
rm -rf \"\$in\" && mkdir -p \"\$in\" \"\$d\"
tar -C \"\$in\" --no-same-owner -xf -
cd \"\$in\"
find . -type f | while IFS= read -r f; do
  mkdir -p \"\$d/\$(dirname \"\$f\")\"
  chmod a+r \"\$f\"
  mv -f \"\$f\" \"\$d/\$f\"
done
cd / && rm -rf \"\$in\"
chmod -R a+rX \"\$d\"
echo \"on the server: \$(find \"\$d\" -name '*.mp4' | wc -l) videos, \$(find \"\$d\" -name '*.vtt' | wc -l) subtitle files, \$(du -sh \"\$d\" | cut -f1)\""
}

# Production currently runs a newer build than this source tree (see the
# handover notes): publishing from here would remove features until that is settled.
require_opt_in() {
  if [ "${AFIFA_ALLOW_APP_DEPLOY:-}" != "yes" ]; then
    echo "REFUSING to deploy '$what' to $host." >&2
    echo "This replaces the running application with a build of this source tree." >&2
    echo "If that is what you want, run it again with AFIFA_ALLOW_APP_DEPLOY=yes in front." >&2
    exit 1
  fi
}
case "$what" in frontend|backend|all) require_opt_in ;; esac

case "$what" in
  config)   deploy_config ;;
  frontend) deploy_frontend ;;
  backend)  deploy_backend ;;
  all)      deploy_config; deploy_backend; deploy_frontend ;;
  videos)   deploy_videos "${3:-}" ;;
  *) echo "unknown target: $what" >&2; exit 1 ;;
esac
$SSH "$APP_DIR/scripts/status.sh"
