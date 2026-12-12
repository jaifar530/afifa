#!/usr/bin/env bash
# Checks the backend switch and rollback in deploy.sh without a server.
#
# Renders the script that deploy_backend sends over SSH, runs it with stub
# docker, curl and sleep commands, and checks:
#   - /health is polled every 3 s, 20 times (60 s) before giving up;
#   - on failure the new container is stopped before the migration records are
#     deleted, and the previous image starts only after that;
#   - on success nothing is rolled back.
#
#   deploy/afifa/tests/deploy-rollback.sh      (Git Bash on Windows is fine)
# Exit status: 0 when every check passes.

set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
deploy="$here/../deploy.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/app"

cat > "$work/bin/docker" <<'STUB'
#!/usr/bin/env bash
echo "docker $*" >> "$CALLS"
STUB
cat > "$work/bin/curl" <<'STUB'
#!/usr/bin/env bash
echo "curl $*" >> "$CALLS"
[ "$HEALTHY_AFTER" != never ] && [ "$(grep -c '^curl' "$CALLS")" -ge "$HEALTHY_AFTER" ]
STUB
cat > "$work/bin/sleep" <<'STUB'
#!/usr/bin/env bash
echo "sleep $*" >> "$CALLS"
STUB
chmod +x "$work/bin/docker" "$work/bin/curl" "$work/bin/sleep"

# The heredoc deploy_backend sends, with this run's values filled in.
render() {
  local APP_DIR="$work/app" sha=new db_max=36 SSH="sh -c cat --"
  eval "$(sed -n '/\$SSH .bash -s. <<EOF/,/^EOF$/p' "$deploy")"
}
render > "$work/remote.sh"
bash -n "$work/remote.sh"

fail=0
check() { # check DESCRIPTION COMMAND...
  local what=$1
  shift
  if "$@"; then echo "ok   $what"; else echo "FAIL $what"; fail=1; fi
}
line_of() { grep -n -- "$1" "$CALLS" | head -1 | cut -d: -f1; }
last_line_of() { grep -n -- "$1" "$CALLS" | tail -1 | cut -d: -f1; }
before() { [ -n "$1" ] && [ -n "$2" ] && [ "$1" -lt "$2" ]; }

# run HEALTHY_AFTER: sets CALLS (the stub log) and STATUS (exit status).
run() {
  echo "AFIFA_BACKEND_IMAGE=afifa-backend:old" > "$work/app/.env"
  export CALLS="$work/calls-$1.log" HEALTHY_AFTER=$1
  : > "$CALLS"
  STATUS=0
  PATH="$work/bin:$PATH" bash "$work/remote.sh" > "$work/out-$1.log" 2>&1 || STATUS=$?
}

echo "== backend never healthy"
run never
check "exits 1" [ "$STATUS" = 1 ]
check "polls /health 20 times" [ "$(grep -c '^curl' "$CALLS")" = 20 ]
check "waits 3 s before each poll" [ "$(grep -c '^sleep 3$' "$CALLS")" = 20 ]
stop=$(line_of 'docker compose stop afifa-backend')
delete=$(line_of 'DELETE FROM _sqlx_migrations WHERE version > 36')
restart=$(last_line_of 'docker compose up -d afifa-backend')
check "stops the new container" [ -n "$stop" ]
check "stops it before deleting migration records" before "$stop" "$delete"
check "starts the previous image after the clean-up" before "$delete" "$restart"
check "switches .env back" grep -qx 'AFIFA_BACKEND_IMAGE=afifa-backend:old' "$work/app/.env"

echo "== backend healthy on the third poll"
run 3
check "exits 0" [ "$STATUS" = 0 ]
check "stops polling once healthy" [ "$(grep -c '^curl' "$CALLS")" = 3 ]
check "no rollback" [ -z "$(line_of 'DELETE FROM _sqlx_migrations')" ]
check "keeps the new image" grep -qx 'AFIFA_BACKEND_IMAGE=afifa-backend:new' "$work/app/.env"

exit "$fail"
