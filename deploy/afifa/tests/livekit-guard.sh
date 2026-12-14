#!/usr/bin/env bash
# Checks scripts/check-livekit-restart.sh (AF-007) and the deploy_config
# script that runs it, without a server: docker is a stub.
#   - a running afifa-livekit with the same config hash: allowed, no restart;
#   - a different hash: refused (exit 3) unless AFIFA_ALLOW_LIVEKIT_RESTART=yes;
#   - no container or a stopped one: allowed;
#   - deploy_config: on refusal the staged files are removed and nothing is
#     installed or started; when allowed they are installed and compose runs.
#
#   deploy/afifa/tests/livekit-guard.sh      (Git Bash on Windows is fine)
# Exit status: 0 when every check passes.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
guard="$here/../scripts/check-livekit-restart.sh"
deploy="$here/../deploy.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/app"

# docker stub: `inspect` answers from LK_STATE ("" = no container),
# `compose ... config --hash` from WANTED; every call is logged.
cat > "$work/bin/docker" <<'STUB'
#!/usr/bin/env bash
echo "docker $*" >> "$CALLS"
case "$1" in
  inspect) [ -n "${LK_STATE:-}" ] || exit 1; echo "$LK_STATE" ;;
  compose)
    case "$*" in
      *"--hash afifa-livekit"*) echo "afifa-livekit $WANTED" ;;
    esac ;;
esac
exit 0
STUB
for c in systemctl install; do printf '#!/usr/bin/env bash\necho "%s $*" >> "$CALLS"\n' "$c" > "$work/bin/$c"; done
chmod +x "$work/bin/"*

fail=0
check() { # check DESCRIPTION COMMAND...
  local what=$1
  shift
  if "$@"; then echo "ok   $what"; else echo "FAIL $what"; fail=1; fi
}

# guard LK_STATE WANTED [ALLOW]: sets STATUS and OUT.
guard() {
  export CALLS="$work/calls.log" LK_STATE=$1 WANTED=$2
  : > "$CALLS"
  STATUS=0
  OUT=$(AFIFA_ALLOW_LIVEKIT_RESTART=${3:-} APP_DIR="$work/app" PATH="$work/bin:$PATH" \
    bash "$guard" "$work/app/docker-compose.yml" 2>&1) || STATUS=$?
}

echo "== check-livekit-restart.sh"
guard "true abc" abc
check "same hash: allowed" [ "$STATUS" = 0 ]
check "same hash: says no restart" grep -q "unchanged" <<<"$OUT"
check "hash computed against APP_DIR" grep -q -- "--project-directory $work/app config --hash afifa-livekit" "$CALLS"
guard "true abc" def
check "different hash: refused with 3" [ "$STATUS" = 3 ]
check "different hash: says why" grep -q "REFUSING" <<<"$OUT"
guard "true abc" def yes
check "different hash + allowed: 0" [ "$STATUS" = 0 ]
check "different hash + allowed: warns" grep -q "WILL be recreated" <<<"$OUT"
guard "" def
check "no container: allowed" [ "$STATUS" = 0 ]
guard "false abc" def
check "stopped container: allowed" [ "$STATUS" = 0 ]
guard "true abc" ""
check "no hash: exit 2" [ "$STATUS" = 2 ]
# AF-027: with recording on, .env's COMPOSE_FILE names the files; the guard
# compares the staged copies of those files (Redis keys in the override).
printf 'COMPOSE_FILE=docker-compose.yml:docker-compose.recording.yml\n' > "$work/app/.env"
guard "true abc" abc
check "COMPOSE_FILE: both staged files compared" grep -q -- "-f $work/app/docker-compose.yml -f $work/app/docker-compose.recording.yml --project-directory" "$CALLS"
rm -f "$work/app/.env"
guard "true abc" abc
check "no COMPOSE_FILE: base file only" grep -q -- "compose -f $work/app/docker-compose.yml --project-directory" "$CALLS"

# The script deploy_config sends, with this run's values filled in.
render() {
  local APP_DIR="$work/app" SSH="sh -c cat --" AFIFA_ALLOW_LIVEKIT_RESTART=$1
  eval "$(sed -n '/\$SSH .bash -s. <<REMOTE/,/^REMOTE$/p' "$deploy")"
}

# deploy ALLOW: stages a copy of this tree's files like deploy_config does,
# then runs the rendered remote script. Sets STATUS.
deploy() {
  rm -rf "$work/app/.deploy-new" "$work/app/scripts" "$work/app/docker-compose.yml"
  mkdir -p "$work/app/.deploy-new/scripts" "$work/app/.deploy-new/monitoring"
  cp "$guard" "$work/app/.deploy-new/scripts/"
  echo "#!/bin/sh" > "$work/app/.deploy-new/monitoring/install-alloy.sh"
  echo "services: {}" > "$work/app/.deploy-new/docker-compose.yml"
  render "$1" > "$work/remote.sh"
  bash -n "$work/remote.sh"
  export CALLS="$work/calls.log" LK_STATE="true abc" WANTED=def
  : > "$CALLS"
  STATUS=0
  (cd "$work/app" && PATH="$work/bin:$PATH" bash "$work/remote.sh" > "$work/out.log" 2>&1) || STATUS=$?
}

echo "== deploy_config remote script"
deploy ""
check "refusal exits 1" [ "$STATUS" = 1 ]
check "refusal removes the staged files" [ ! -e "$work/app/.deploy-new" ]
check "refusal installs nothing" [ ! -e "$work/app/docker-compose.yml" ]
check "refusal runs no compose up" bash -c "! grep -q 'compose up' '$work/calls.log'"
deploy yes
check "allowed exits 0" [ "$STATUS" = 0 ]
check "allowed installs the compose file" [ -f "$work/app/docker-compose.yml" ]
check "allowed removes the staging dir" [ ! -e "$work/app/.deploy-new" ]
check "allowed runs compose up -d" grep -q "docker compose up -d" "$work/calls.log"

exit "$fail"
