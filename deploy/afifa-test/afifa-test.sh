#!/usr/bin/env bash
# AF-040: the practice site «موقع التدريب» (test.afifa.om). Lives in its own folder (/opt/afifa-test on the server)
# and acts ONLY on the compose project afifa-test defined by the docker-compose.yml beside this script. It never
# starts, stops, writes or removes anything of production; it reads production in three places only: the name of
# the backend image production runs (docker inspect), production's website files (copied), and the start times of
# production's containers (to prove they were not touched).
#
#   ./afifa-test.sh init               .env with new secrets (once; never printed), accounts, start page, cron
#   ./afifa-test.sh release            take production's backend image and website files, mark them, start, rebuild
#   ./afifa-test.sh rebuild            the data from nothing (seed, about 3-10 minutes), maintenance page meanwhile
#   ./afifa-test.sh restore            put back the last good snapshot (what rebuild does when the seed fails)
#   ./afifa-test.sh slots              keep a حلقة of each practice group startable (cron, every 5 minutes)
#   ./afifa-test.sh cron               what cron runs: rebuild once per UTC day between 00:00 and 03:00, else slots
#   ./afifa-test.sh stop [--live-only] stop the practice site (or only its LiveKit); the jobs stay quiet
#   ./afifa-test.sh start              back on, data as it was
#   ./afifa-test.sh status | check     health, image, last rebuild | the isolation probes
#   ./afifa-test.sh gate-link          print the access link (it carries the gate code: for the owner only)
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
cd "$HERE"
if [ ! -f docker-compose.yml ] || ! grep -qx 'name: afifa-test' docker-compose.yml; then
  echo "refused: $HERE is not the afifa-test stack" >&2; exit 3
fi
PY=python3
if ! python3 -c 1 >/dev/null 2>&1; then PY=python; fi
STATE="$HERE/state"
LOGS="$STATE/logs"
mkdir -p "$STATE/public" "$STATE/snapshots" "$LOGS" web

log() { echo "$(date -u +%FT%TZ) $*"; }
dc() { docker compose -p afifa-test -f "$HERE/docker-compose.yml" --project-directory "$HERE" "$@"; }
envget() { [ -f .env ] && grep -E "^$1=" .env | tail -1 | cut -d= -f2- || true; }
# setv KEY VALUE [force]: writes KEY=VALUE into .env; without "force" only when KEY is missing
setv() {
  if [ "${3:-}" != force ] && grep -qE "^$1=" .env 2>/dev/null; then return 0; fi
  local tmp; tmp="$(mktemp "$HERE/.env.XXXXXX")"
  { grep -vE "^$1=" .env 2>/dev/null || true; echo "$1=$2"; } > "$tmp"
  chmod 600 "$tmp"; mv "$tmp" .env
}
rnd() { openssl rand -hex "$1" 2>/dev/null || "$PY" -c "import secrets; print(secrets.token_hex($1))"; }
seed_env() {
  export PRACTICE_BASE="http://127.0.0.1:$(envget TEST_WEB_PORT)"
  export PRACTICE_SEED_KEY; PRACTICE_SEED_KEY="$(envget TEST_SEED_KEY)"
  export PRACTICE_IMAGE; PRACTICE_IMAGE="$(envget TEST_BACKEND_IMAGE)"
}
py() { seed_env; (cd "$HERE/seed" && "$PY" -u -X utf8 "$@"); }
maintenance() { if [ "$1" = on ]; then : > "$STATE/public/maintenance"; else rm -f "$STATE/public/maintenance"; fi; }
health() {
  local key; key="$(envget TEST_SEED_KEY)"
  for _ in $(seq 1 120); do
    if curl -fsS -m 3 -H "X-Practice-Seed: $key" "http://127.0.0.1:$(envget TEST_WEB_PORT)/health" >/dev/null 2>&1; then return 0; fi
    sleep 1
  done
  echo "the practice site did not answer /health" >&2; return 1
}
# Production's containers, read only: name, start time, restarts. Used before/after to prove they were not touched.
prod_fp() {
  for c in afifa-db afifa-backend afifa-livekit afifa-web; do
    docker inspect -f '{{.Name}} {{.State.StartedAt}} {{.RestartCount}}' "$c" 2>/dev/null || echo "/$c absent"
  done
}
lock() {
  if command -v flock >/dev/null; then exec 9>"$STATE/lock"; flock -w 1800 9; fi
}

cmd_init() {
  umask 077
  touch .env; chmod 600 .env
  setv TEST_DB_PASSWORD "$(rnd 24)"
  setv TEST_JWT_SECRET "$(rnd 48)"
  setv TEST_LIVEKIT_KEY "APIpractice$(rnd 4)"
  setv TEST_LIVEKIT_SECRET "$(rnd 32)"
  setv TEST_GATE_CODE "$(rnd 12)"
  setv TEST_SEED_KEY "$(rnd 24)"
  local base="${PRACTICE_BASE_URL:-https://test.afifa.om}"
  setv TEST_BASE_URL "$base"
  setv TEST_LIVEKIT_PUBLIC_URL "$(echo "$base" | sed -e 's#^https://#wss://#' -e 's#^http://#ws://#')"
  local ip="${PRACTICE_NODE_IP:-}"
  if [ -z "$ip" ]; then ip="$(ip -4 route get 1.1.1.1 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i=="src") print $(i+1)}')"; fi
  [ -n "$ip" ] || { echo "cannot find this host's public address: set PRACTICE_NODE_IP" >&2; exit 1; }
  setv TEST_NODE_IP "$ip"
  setv TEST_RTC_BIND "${PRACTICE_RTC_BIND:-0.0.0.0}"
  setv TEST_WEB_PORT "${PRACTICE_WEB_PORT:-3500}"
  setv TEST_CPUSET "${PRACTICE_CPUSET:-$(( $(nproc 2>/dev/null || echo 1) - 1 ))}"
  setv TEST_PROD_DIR "${PRACTICE_PROD_DIR:-/opt/afifa}"
  setv TEST_HELP_VIDEOS_DIR "${PRACTICE_HELP_VIDEOS_DIR:-$(envget TEST_PROD_DIR)/help-videos}"
  if [ -n "${PRACTICE_INNER_SUBNET:-}" ]; then setv TEST_INNER_SUBNET "$PRACTICE_INNER_SUBNET"; fi
  if [ -n "${PRACTICE_EDGE_SUBNET:-}" ]; then setv TEST_EDGE_SUBNET "$PRACTICE_EDGE_SUBNET"; fi
  py practice.py accounts
  py practice.py pages
  # the two media ports of the practice LiveKit (owner's yes, 2026-12-22); Docker publishes them anyway, the rules
  # keep the firewall listing truthful. Nothing else in the firewall is touched.
  if command -v ufw >/dev/null && [ "$(id -u)" = 0 ] && ufw status | grep -q "Status: active"; then
    ufw status | grep -q "^7891/tcp " || ufw allow 7891/tcp comment "afifa-test practice livekit rtc tcp (AF-040)" >/dev/null
    ufw status | grep -q "^7892/udp " || ufw allow 7892/udp comment "afifa-test practice livekit rtc udp (AF-040)" >/dev/null
  fi
  if [ -d /etc/cron.d ] && [ "$(id -u)" = 0 ] && [ "${PRACTICE_NO_CRON:-}" != 1 ]; then
    cat > /etc/cron.d/afifa-test <<CRON
# AF-040 practice site: practice حلقات every 5 minutes; the nightly rebuild (00:00-03:00 UTC, once a day) inside the same job.
*/5 * * * * root $HERE/afifa-test.sh cron >> $LOGS/cron.log 2>&1
CRON
    chmod 644 /etc/cron.d/afifa-test
    echo "installed /etc/cron.d/afifa-test"
  fi
  log "init done (.env mode $(stat -c %a .env 2>/dev/null || echo '?'), accounts.tsv mode $(stat -c %a accounts.tsv 2>/dev/null || echo '?'))"
}

cmd_release() {
  [ -f .env ] || { echo "run init first" >&2; exit 1; }
  local image="${PRACTICE_IMAGE_OVERRIDE:-}"
  if [ -z "$image" ]; then image="$(docker inspect -f '{{.Config.Image}}' afifa-backend)"; fi
  docker image inspect "$image" >/dev/null
  local src="${PRACTICE_WEB_SRC:-$(envget TEST_PROD_DIR)/frontend-dist}"
  [ -f "$src/index.html" ] || { echo "no website files at $src" >&2; exit 1; }
  log "release: backend image $image, website files from $src"
  lock
  maintenance on
  setv TEST_BACKEND_IMAGE "$image" force
  rm -rf web.new && cp -a "$src" web.new
  "$PY" -X utf8 seed/banner.py web.new
  # web/ is bind-mounted into the practice site's Caddy: refill it in place
  find web -mindepth 1 -delete
  cp -a web.new/. web/ && rm -rf web.new
  chmod -R a+rX web site
  dc up -d --remove-orphans
  health
  REBUILD_LOCKED=1 cmd_rebuild
}

cmd_rebuild() {
  [ "${REBUILD_LOCKED:-}" = 1 ] || lock
  local before after how=seeded t0 day
  t0=$(date +%s); day="$(date -u +%F)"
  before="$(prod_fp)"
  maintenance on
  echo "$day" > "$STATE/rebuild-day"
  log "rebuild: seed from nothing (log $LOGS/seed-$day.log)"
  if ! py seed.py --until running > "$LOGS/seed-$day.log" 2>&1; then
    log "rebuild: the seed FAILED (tail below); restoring the last good snapshot"
    tail -5 "$LOGS/seed-$day.log" || true
    how=restored
    if ! py restore.py >> "$LOGS/seed-$day.log" 2>&1; then
      log "rebuild: restore FAILED too; the site stays on the maintenance page"; exit 1
    fi
  fi
  rm -f "$STATE"/slot-*.id
  py practice.py slots || true
  printf '{"at":"%s","how":"%s","image":"%s","seconds":%s}\n' "$(date -u +%FT%TZ)" "$how" "$(envget TEST_BACKEND_IMAGE)" \
    "$(( $(date +%s) - t0 ))" > "$STATE/public/rebuild.json"
  maintenance off
  after="$(prod_fp)"
  if [ "$before" != "$after" ]; then
    log "ALERT: production's containers changed during the rebuild:"; diff <(echo "$before") <(echo "$after") || true; exit 1
  fi
  log "rebuild: $how in $(( $(date +%s) - t0 )) s; production's containers unchanged"
}

cmd_restore() { lock; maintenance on; py restore.py; rm -f "$STATE"/slot-*.id; py practice.py slots || true; maintenance off; }

cmd_slots() {
  if command -v flock >/dev/null; then exec 9>"$STATE/lock"; flock -n 9 || { log "slots: a rebuild is running"; return 0; }; fi
  [ -f "$STATE/public/maintenance" ] && { log "slots: maintenance"; return 0; }
  py practice.py slots
}

cmd_cron() {
  [ -f "$STATE/stopped" ] && return 0
  local day hour last
  day="$(date -u +%F)"; hour="$(date -u +%H)"; last="$(cat "$STATE/rebuild-day" 2>/dev/null || true)"
  if [ "$day" != "$last" ] && [ "$((10#$hour))" -lt 3 ]; then cmd_rebuild; else cmd_slots; fi
}

cmd_stop() {
  if [ "${1:-}" = --live-only ]; then dc stop livekit; log "practice LiveKit stopped; the site works without live rooms"; return; fi
  : > "$STATE/stopped"
  dc stop
  log "practice site stopped; the jobs stay quiet until ./afifa-test.sh start"
}

cmd_start() { rm -f "$STATE/stopped"; dc up -d; health; log "practice site started"; }

cmd_status() {
  dc ps --format 'table {{.Name}}\t{{.Status}}'
  echo "image: $(envget TEST_BACKEND_IMAGE)"
  echo "last rebuild: $(cat "$STATE/public/rebuild.json" 2>/dev/null || echo none)"
  [ -f "$STATE/stopped" ] && echo "STOPPED (./afifa-test.sh start)"
  [ -f "$STATE/public/maintenance" ] && echo "MAINTENANCE page is on"
  echo "health: $(curl -fsS -m 5 -H "X-Practice-Seed: $(envget TEST_SEED_KEY)" "http://127.0.0.1:$(envget TEST_WEB_PORT)/health" 2>&1 || echo failed)"
  docker stats --no-stream --format '{{.Name}} cpu {{.CPUPerc}} mem {{.MemUsage}}' $(dc ps -q) 2>/dev/null || true
}

# The isolation probes (plan 8.3): from a container on the inner network (mailmock), nothing outside answers.
cmd_check() {
  local ip prod_db
  ip="$(envget TEST_NODE_IP)"
  prod_db="$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}} {{end}}' afifa-db 2>/dev/null | awk '{print $1}' || true)"
  dc exec -T mailmock python - "$ip" "${prod_db:-}" <<'PY'
import socket, sys
ip, prod_db = sys.argv[1], sys.argv[2]
targets = [("1.1.1.1", 443), ("8.8.8.8", 53), (ip, 22), (ip, 443), (ip, 3400), (ip, 7880), ("172.17.0.1", 22)]
if prod_db: targets.append((prod_db, 5432))
bad = 0
try:
    socket.getaddrinfo("example.com", 443); print("FAIL dns: example.com resolves"); bad += 1
except OSError:
    print("PASS dns: no name resolves")
for h, p in targets:
    s = socket.socket(); s.settimeout(3)
    try:
        s.connect((h, p)); print(f"FAIL {h}:{p} answers"); bad += 1
    except OSError as e:
        print(f"PASS {h}:{p} unreachable ({type(e).__name__})")
    finally:
        s.close()
sys.exit(1 if bad else 0)
PY
}

cmd_gate_link() { echo "$(envget TEST_BASE_URL)/enter/$(envget TEST_GATE_CODE)"; }

case "${1:-status}" in
  init) cmd_init ;;
  release) cmd_release ;;
  rebuild) cmd_rebuild ;;
  restore) cmd_restore ;;
  slots) cmd_slots ;;
  cron) cmd_cron ;;
  stop) cmd_stop "${2:-}" ;;
  start) cmd_start ;;
  status) cmd_status ;;
  check) cmd_check ;;
  gate-link) cmd_gate_link ;;
  *) echo "unknown command $1" >&2; exit 2 ;;
esac
