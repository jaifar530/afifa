#!/usr/bin/env bash
# AF-007/008: prepares the server for recording live sessions.
#
#   scripts/recording-init.sh                 add the missing keys to /opt/afifa/.env
#   scripts/recording-init.sh --enable-stack  set COMPOSE_PROFILES=recording,
#                                             COMPOSE_FILE=docker-compose.yml:docker-compose.recording.yml
#                                             and LIVEKIT_REDIS_HOST=127.0.0.1:6379 in .env
#   scripts/recording-init.sh --after-start   once afifa-garage runs: bucket quota and checks
#
# The script needs nothing but .env, so before the first `deploy.sh config` has copied it to
# the server it can run from a clone: ssh <host> 'bash -s' < deploy/afifa/scripts/recording-init.sh
#
# Without an option it adds only what is missing (it is safe to run again):
#   GARAGE_RPC_SECRET, GARAGE_ADMIN_TOKEN, REDIS_PASSWORD,
#   GARAGE_DEFAULT_ACCESS_KEY = S3_ACCESS_KEY_ID, GARAGE_DEFAULT_SECRET_KEY = S3_SECRET_ACCESS_KEY,
#   GARAGE_DEFAULT_BUCKET = S3_BUCKET, and the non-secret S3 addresses for this host.
# Secret values are random and never printed. .env is backed up first and kept mode 600.
# Garage keeps the key it was first started with: never change those values afterwards.
#
# Without an option it switches nothing on. --enable-stack sets the three stack switches (the next
# `docker compose up -d` then starts redis, garage and egress and recreates afifa-livekit once);
# RECORDING_ENABLED=true stays a separate, manual decision (README, "Recording").
set -euo pipefail
APP_DIR="${APP_DIR:-/opt/afifa}"
env_file="$APP_DIR/.env"
# Hard stop in Garage, above the backend's RECORDING_MAX_TOTAL_GB (40) by room for two
# maximum-length recordings, so a recording started just under the soft cap is not lost on upload.
QUOTA="${RECORDING_BUCKET_QUOTA:-45GiB}"

hex() { od -An -tx1 -N"$1" /dev/urandom | tr -d ' \n'; }
value_of() { { grep -E "^$1=" "$env_file" || true; } | tail -1 | cut -d= -f2- | tr -d '\r"'; }

add_keys() {
  [ -f "$env_file" ] || { echo "$env_file not found" >&2; exit 1; }
  umask 077
  mkdir -p "$APP_DIR/backups"
  local backup="$APP_DIR/backups/env-before-recording-init-$(date -u +%Y%m%d-%H%M%S)"
  cp -p "$env_file" "$backup"
  chmod 600 "$backup"
  added=()
  put() {
    if [ -z "$(value_of "$1")" ]; then
      sed -i "/^$1=/d" "$env_file"
      if [ "${#added[@]}" -eq 0 ] && ! grep -q '^# --- Recording' "$env_file"; then
        printf '\n# --- Recording (AF-007/008), added by scripts/recording-init.sh ---\n' >> "$env_file"
      fi
      printf '%s=%s\n' "$1" "$2" >> "$env_file"
      added+=("$1")
    fi
  }

  # One access key under its Garage name and its S3 name.
  local access secret
  access="$(value_of GARAGE_DEFAULT_ACCESS_KEY)"; access="${access:-$(value_of S3_ACCESS_KEY_ID)}"; access="${access:-GK$(hex 12)}"
  secret="$(value_of GARAGE_DEFAULT_SECRET_KEY)"; secret="${secret:-$(value_of S3_SECRET_ACCESS_KEY)}"; secret="${secret:-$(hex 32)}"

  put GARAGE_RPC_SECRET "$(hex 32)"
  put GARAGE_ADMIN_TOKEN "$(hex 32)"
  put GARAGE_DEFAULT_ACCESS_KEY "$access"
  put S3_ACCESS_KEY_ID "$access"
  put GARAGE_DEFAULT_SECRET_KEY "$secret"
  put S3_SECRET_ACCESS_KEY "$secret"
  put GARAGE_DEFAULT_BUCKET afifa-recordings
  put S3_BUCKET afifa-recordings
  put REDIS_PASSWORD "$(hex 24)"
  # Where things are on this host (not secret).
  put S3_ENDPOINT http://afifa-garage:3900
  put RECORDING_EGRESS_S3_ENDPOINT http://127.0.0.1:3900
  put S3_REGION garage
  local domain; domain="$(value_of APP_DOMAIN)"
  if [ -n "$domain" ]; then put S3_PUBLIC_ENDPOINT "https://$domain"; fi
  chmod 600 "$env_file"

  if [ "$(value_of GARAGE_DEFAULT_ACCESS_KEY)" != "$(value_of S3_ACCESS_KEY_ID)" ] \
    || [ "$(value_of GARAGE_DEFAULT_SECRET_KEY)" != "$(value_of S3_SECRET_ACCESS_KEY)" ]; then
    echo "WARNING: the S3_* key in .env differs from the GARAGE_DEFAULT_* key; the backend would be refused." >&2
  fi
  if [ "${#added[@]}" -eq 0 ]; then
    rm -f "$backup"
    echo "all recording keys present; .env unchanged"
  else
    echo "added to .env (values not shown): ${added[*]}"
    echo "backup of the previous .env: $backup"
  fi
  echo "non-secret values now in .env:"
  for k in S3_ENDPOINT RECORDING_EGRESS_S3_ENDPOINT S3_PUBLIC_ENDPOINT S3_REGION S3_BUCKET \
           COMPOSE_PROFILES LIVEKIT_REDIS_HOST RECORDING_ENABLED RECORDING_MODE; do
    printf '  %-29s %s\n' "$k" "$(value_of "$k")"
  done
}

after_start() {
  cd "$APP_DIR"
  local status=0 bucket key info perms
  bucket="$(value_of S3_BUCKET)"; bucket="${bucket:-afifa-recordings}"
  key="$(value_of S3_ACCESS_KEY_ID)"
  if [ "$(docker inspect -f '{{.State.Running}}' afifa-garage 2>/dev/null)" != true ]; then
    echo "afifa-garage is not running: set COMPOSE_PROFILES=recording in .env, then docker compose up -d" >&2
    exit 1
  fi
  g() { docker exec afifa-garage /garage "$@" 2>/dev/null; }
  # Garage creates the bucket a moment after it starts.
  for _ in $(seq 1 15); do g bucket info "$bucket" >/dev/null && break; sleep 2; done
  if ! info="$(g bucket info "$bucket")"; then
    echo "FAIL bucket $bucket not found"
    exit 1
  fi
  echo "ok   bucket $bucket exists"
  if g bucket set-quotas --max-size "$QUOTA" "$bucket" >/dev/null; then
    echo "ok   bucket quota set to $QUOTA"
  else
    echo "FAIL could not set the bucket quota"; status=1
  fi
  perms="$(awk -v k="$key" '$2 == k { print $1 }' <<<"$info")"
  case "$perms" in
    *R*W*) echo "ok   the S3 key in .env has read and write access" ;;
    *) echo "FAIL the S3 key in .env has no read+write access to $bucket"; status=1 ;;
  esac
  g bucket info "$bucket" | awk '/^Size:|^Objects:|maximum size:/ { sub(/^ +/, ""); print "     " $0 }'
  if [ "$(docker inspect -f '{{.State.Running}}' afifa-redis 2>/dev/null)" = true ] \
    && docker exec afifa-redis sh -c 'REDISCLI_AUTH="$REDIS_PASSWORD" redis-cli ping' 2>/dev/null | grep -q PONG; then
    echo "ok   redis answers (with its password)"
  else
    echo "FAIL redis is not running or refuses its password"; status=1
  fi
  if docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' afifa-livekit 2>/dev/null | grep -q '^REDIS_HOST=..*'; then
    echo "ok   afifa-livekit uses redis"
  else
    echo "FAIL afifa-livekit has no REDIS_HOST: set LIVEKIT_REDIS_HOST=127.0.0.1:6379 (recreates afifa-livekit)"; status=1
  fi
  if [ "$(docker inspect -f '{{.State.Running}}' afifa-egress 2>/dev/null)" = true ]; then
    echo "ok   afifa-egress is running"
  else
    echo "FAIL afifa-egress is not running"; status=1
  fi
  return "$status"
}

enable_stack() {
  [ -f "$env_file" ] || { echo "$env_file not found" >&2; exit 1; }
  local profiles; profiles="$(value_of COMPOSE_PROFILES)"
  if [ -n "$profiles" ] && ! printf '%s' "$profiles" | tr ',' '\n' | grep -qx recording; then
    echo "COMPOSE_PROFILES is already set to '$profiles'; add 'recording' to it by hand" >&2; exit 1
  fi
  local backup="$APP_DIR/backups/env-before-recording-enable-$(date -u +%Y%m%d-%H%M%S)"
  mkdir -p "$APP_DIR/backups"; cp -p "$env_file" "$backup"; chmod 600 "$backup"
  if [ -z "$profiles" ]; then sed -i '/^COMPOSE_PROFILES=/d' "$env_file"; printf 'COMPOSE_PROFILES=recording\n' >> "$env_file"; fi
  if [ -z "$(value_of LIVEKIT_REDIS_HOST)" ]; then
    sed -i '/^LIVEKIT_REDIS_HOST=/d' "$env_file"; printf 'LIVEKIT_REDIS_HOST=127.0.0.1:6379\n' >> "$env_file"
  fi
  # AF-027: LiveKit's Redis link lives in docker-compose.recording.yml.
  local files; files="$(value_of COMPOSE_FILE)"
  if [ -z "$files" ]; then
    sed -i '/^COMPOSE_FILE=/d' "$env_file"; printf 'COMPOSE_FILE=docker-compose.yml:docker-compose.recording.yml\n' >> "$env_file"
  elif ! printf '%s' "$files" | tr ':' '\n' | grep -qx docker-compose.recording.yml; then
    echo "COMPOSE_FILE is already set to '$files'; add docker-compose.recording.yml to it by hand" >&2
  fi
  chmod 600 "$env_file"
  echo "COMPOSE_PROFILES=$(value_of COMPOSE_PROFILES)  COMPOSE_FILE=$(value_of COMPOSE_FILE)  LIVEKIT_REDIS_HOST=$(value_of LIVEKIT_REDIS_HOST)"
  echo "backup of the previous .env: $backup"
  echo "next: AFIFA_ALLOW_LIVEKIT_RESTART=yes deploy/afifa/deploy.sh <host> config (recreates afifa-livekit once)"
}

case "${1:-}" in
  "") add_keys ;;
  --enable-stack) enable_stack ;;
  --after-start) after_start ;;
  *) echo "usage: recording-init.sh [--enable-stack|--after-start]" >&2; exit 1 ;;
esac
