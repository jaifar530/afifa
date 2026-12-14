#!/usr/bin/env bash
# AF-007: would `docker compose up -d` with this compose file recreate
# afifa-livekit? Recreating it drops everyone in a live session, so deploy.sh
# runs this before it installs a new compose file.
#
#   scripts/check-livekit-restart.sh <compose-file>
#
# Compares the service config hash that compose would use (`docker compose
# config --hash`, with the project directory and .env of APP_DIR) with the
# label of the running container. When .env sets COMPOSE_FILE (recording on:
# docker-compose.yml:docker-compose.recording.yml), the same file names are
# taken from the folder of <compose-file>, so the staged copies are compared.
# Exit status:
#   0  unchanged, not running, or AFIFA_ALLOW_LIVEKIT_RESTART=yes
#   2  the hash could not be computed
#   3  it would be recreated and that is not allowed
set -euo pipefail
compose_file="${1:?usage: check-livekit-restart.sh <compose-file>}"
APP_DIR="${APP_DIR:-/opt/afifa}"

state="$(docker inspect -f '{{.State.Running}} {{index .Config.Labels "com.docker.compose.config-hash"}}' afifa-livekit 2>/dev/null || true)"
running="${state%% *}"
current="${state#* }"
if [ "$running" != "true" ]; then
  echo "afifa-livekit: not running, nothing to protect"
  exit 0
fi

files=(-f "$compose_file")
compose_files="$({ grep -E '^COMPOSE_FILE=' "$APP_DIR/.env" 2>/dev/null || true; } | tail -1 | cut -d= -f2- | tr -d '\r"')"
if [ -n "$compose_files" ]; then
  staged_dir="$(dirname "$compose_file")"
  files=()
  IFS=: read -ra names <<<"$compose_files"
  for name in "${names[@]}"; do files+=(-f "$staged_dir/$(basename "$name")"); done
fi
wanted="$(docker compose "${files[@]}" --project-directory "$APP_DIR" config --hash afifa-livekit \
  | awk '$1 == "afifa-livekit" { print $2 }')"
if [ -z "$wanted" ]; then
  echo "could not compute the afifa-livekit config hash from $compose_file" >&2
  exit 2
fi

if [ "$wanted" = "$current" ]; then
  echo "afifa-livekit: unchanged, no restart"
  exit 0
fi
if [ "${AFIFA_ALLOW_LIVEKIT_RESTART:-}" = "yes" ]; then
  echo "afifa-livekit: changed, it WILL be recreated (AFIFA_ALLOW_LIVEKIT_RESTART=yes)"
  exit 0
fi
echo "REFUSING: this change recreates afifa-livekit, which drops everyone in a live session." >&2
echo "Nothing was changed on the server. Run it again outside teaching hours with" >&2
echo "AFIFA_ALLOW_LIVEKIT_RESTART=yes in front of deploy.sh." >&2
exit 3
