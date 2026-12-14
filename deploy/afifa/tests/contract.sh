#!/usr/bin/env bash
# Contract test (AF-006 Phase B, re-used by AF-009 Phase 1).
#
# Sends the same requests to the production backend image ("oracle") and to a
# backend built from this tree ("fork") and compares, case by case:
#   - the HTTP status,
#   - the JSON shape: every key path (array positions folded to []), and the
#     value of "error" when the body is an object,
#   - for cases marked --headers: Access-Control-Allow-Origin, -Methods, Vary
#     and Cache-Control,
#   - for cases marked --value: the listed JSON values.
#
# Start the stack on fresh databases first (see docker-compose.contract.yml):
#   docker compose -p afifa-w1 -f deploy/afifa/tests/docker-compose.contract.yml down -v
#   docker compose -p afifa-w1 -f deploy/afifa/tests/docker-compose.contract.yml up -d --build --wait
#   deploy/afifa/tests/contract.sh
#
# Settings (environment):
#   ORACLE            oracle gateway (default http://127.0.0.1:8091)
#   FORK              fork gateway   (default http://127.0.0.1:8094)
#   CONTRACT_PROJECT  compose project, used to run create-admin (default afifa-w1)
#   CONTRACT_SKIP_ADMIN=1   skip create-admin (the admin users exist already)
#
# Parity mode. The fork services start with PASSWORD_REGISTRATION_ENABLED=true
# and PASSWORD_LOGIN_ROLES=admin,supervisor,teacher,student unless FORK_PASSWORD_* say
# otherwise, so every case must match the oracle. The only allowed difference
# is the set of extra /api/config keys in ALLOWED_CONFIG_KEYS; the output lists
# them whenever they are seen.
#
# Needs bash 4+, curl, and jq (or python3/python as a fallback).
# Exit status: 0 when every case matches, 1 otherwise.

set -u

ORACLE=${ORACLE:-http://127.0.0.1:8091}
FORK=${FORK:-http://127.0.0.1:8094}
PROJECT=${CONTRACT_PROJECT:-afifa-w1}
HERE=$(cd "$(dirname "$0")" && pwd)
ALLOWED_CONFIG_KEYS="password_login password_registration recording_enabled"

# Throwaway values for a local test stack only.
ADMIN_EMAIL=contract.admin@example.com
ADMIN_PASSWORD=Contract-Admin-Local-1
PASSWORD=Contract-Pass-Local-1

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

RUN="r$(date +%s)$RANDOM"
PASS=0
FAIL=0
FAILED_CASES=()
ALLOWED_SEEN=()

if command -v jq >/dev/null 2>&1; then
  JSON_TOOL=jq
elif command -v python3 >/dev/null 2>&1; then
  JSON_TOOL=python3
elif command -v python >/dev/null 2>&1; then
  JSON_TOOL=python
else
  echo "contract.sh needs jq or python" >&2
  exit 2
fi

# ---------------------------------------------------------------- helpers ---

declare -A O F   # per-side placeholders: tokens and ids, used as {name}

# Counters live in a file: the helpers run in $(...) subshells.
echo 0 > "$TMP/counter"
next_n() { local c; c=$(( $(cat "$TMP/counter") + 1 )); echo "$c" > "$TMP/counter"; echo "$c"; }

# A fresh client address for each case, the same for oracle and fork.
IP_PREFIX="10.$(( $(date +%s) % 200 + 20 ))"
rand_ip() { local c; c=$(next_n); echo "$IP_PREFIX.$(( c / 250 % 250 )).$(( c % 250 + 1 ))"; }

# fill SIDE TEXT: replaces {name} with the side's value.
fill() {
  local side=$1 text=$2 k
  if [ "$side" = O ]; then
    for k in "${!O[@]}"; do text=${text//\{$k\}/${O[$k]}}; done
  else
    for k in "${!F[@]}"; do text=${text//\{$k\}/${F[$k]}}; done
  fi
  printf '%s' "$text"
}

# send SIDE METHOD PATH BODY [HEADER...] -> prints the status; body and
# headers land in $TMP/SIDE.body and $TMP/SIDE.head.
send() {
  local side=$1 method=$2 path=$3 body=$4 base h
  shift 4
  if [ "$side" = O ]; then base=$ORACLE; else base=$FORK; fi
  local args=(-s -o "$TMP/$side.body" -D "$TMP/$side.head" -w '%{http_code}' -X "$method" --max-time 40)
  for h in "$@"; do args+=(-H "$(fill "$side" "$h")"); done
  if [ -n "$body" ]; then
    fill "$side" "$body" | curl "${args[@]}" -H 'Content-Type: application/json' --data-binary @- "$base$(fill "$side" "$path")"
  else
    curl "${args[@]}" "$base$(fill "$side" "$path")"
  fi
}

# shape FILE STRIPKEYS -> one line describing the JSON body.
shape() {
  local file=$1 strip=$2
  if [ ! -s "$file" ]; then echo "body:empty"; return; fi
  if [ "$JSON_TOOL" = jq ]; then
    local del="." k
    for k in $strip; do del="$del | del(.$k)"; done
    jq -S -c "if type == \"object\" then ($del) else . end
      | {error: (if type == \"object\" then .error else null end),
         paths: ([paths | map(if type == \"number\" then \"[]\" else . end) | join(\".\")] | unique)}" \
      "$file" 2>/dev/null || echo "body:text"
  else
    "$JSON_TOOL" -I - "$file" "$strip" <<'PY'
import json, sys
raw = open(sys.argv[1], "rb").read().decode("utf-8", "replace")
try:
    v = json.loads(raw)
except ValueError:
    print("body:text"); sys.exit()
if isinstance(v, dict):
    for k in sys.argv[2].split():
        v.pop(k, None)
paths = set()
def walk(x, p):
    if p:
        paths.add(".".join(p))
    if isinstance(x, dict):
        for k, y in x.items():
            walk(y, p + [k])
    elif isinstance(x, list):
        for y in x:
            walk(y, p + ["[]"])
walk(v, [])
err = v.get("error") if isinstance(v, dict) else None
print(json.dumps({"error": err, "paths": sorted(paths)}, sort_keys=True, separators=(",", ":")))
PY
  fi
}

# jv SIDE PATH -> a value from the side's last body; PATH like .user.id or .items.0.id
jv() {
  local file="$TMP/$1.body" path=$2
  if [ "$JSON_TOOL" = jq ]; then
    local jpath
    jpath=$(printf '%s' "${path#.}" | awk -F. '{for(i=1;i<=NF;i++){printf (i>1?",":""); if($i ~ /^[0-9]+$/) printf "%s",$i; else printf "\"%s\"",$i}}')
    jq -r "getpath([$jpath]) // empty | if type == \"string\" then . else tojson end" "$file" 2>/dev/null
  else
    "$JSON_TOOL" -I - "$file" "$path" <<'PY'
import json, sys
try:
    v = json.load(open(sys.argv[1], encoding="utf-8"))
    for part in sys.argv[2].lstrip(".").split("."):
        if part == "":
            continue
        v = v[int(part)] if isinstance(v, list) else v.get(part)
    if v is not None:
        print(v if isinstance(v, str) else json.dumps(v, sort_keys=True))
except Exception:
    pass
PY
  fi
}

# header SIDE NAME -> the header's value (lower-cased name, trimmed).
header() {
  grep -i "^$2:" "$TMP/$1.head" | head -1 | cut -d: -f2- | tr -d '\r' | sed 's/^ *//; s/ *$//'
}

describe() {
  local side=$1 status=$2 want_headers=$3 strip=$4 values=$5 out v
  out="status=$status $(shape "$TMP/$side.body" "$strip")"
  if [ "$want_headers" = 1 ]; then
    out="$out acao=[$(header "$side" access-control-allow-origin)] acam=[$(header "$side" access-control-allow-methods)] vary=[$(header "$side" vary)] cache=[$(header "$side" cache-control)]"
  fi
  for v in $values; do out="$out $v=[$(jv "$side" "$v")]"; done
  printf '%s' "$out"
}

# Notes allowed extra /api/config keys on the fork.
note_allowed() {
  local k val
  for k in $ALLOWED_CONFIG_KEYS; do
    val=$(jv F ".$k")
    if [ -n "$val" ]; then ALLOWED_SEEN+=("$1: fork /api/config has $k=$val"); fi
  done
}

# check NAME [--headers] [--strip-config] [--value .a.b]... [--ip IP] METHOD PATH [BODY] [HEADER...]
check() {
  local name=$1 want_headers=0 strip="" values="" ip=""
  shift
  while :; do
    case "${1:-}" in
      --headers) want_headers=1; shift ;;
      --strip-config) strip=$ALLOWED_CONFIG_KEYS; shift ;;
      --value) values="$values $2"; shift 2 ;;
      --ip) ip=$2; shift 2 ;;
      *) break ;;
    esac
  done
  local method=$1 path=$2 body=""
  shift 2
  if [ $# -gt 0 ]; then body=$1; shift; fi
  [ -n "$ip" ] || ip=$(rand_ip)
  local os fs od fd
  os=$(send O "$method" "$path" "$body" "X-Real-IP: $ip" "$@")
  od=$(describe O "$os" "$want_headers" "" "$values")
  fs=$(send F "$method" "$path" "$body" "X-Real-IP: $ip" "$@")
  fd=$(describe F "$fs" "$want_headers" "$strip" "$values")
  [ -n "$strip" ] && note_allowed "$name"
  if [ "$od" = "$fd" ]; then
    PASS=$((PASS + 1))
    printf 'PASS  %-58s %s\n' "$name" "$od"
  else
    FAIL=$((FAIL + 1))
    FAILED_CASES+=("$name")
    printf 'FAIL  %s\n      oracle: %s\n      fork:   %s\n' "$name" "$od" "$fd"
  fi
}

# seed SIDE METHOD PATH BODY [HEADER...] -> status (fresh IP each time)
seed() {
  local side=$1 method=$2 path=$3 body=$4
  shift 4
  send "$side" "$method" "$path" "$body" "X-Real-IP: $(rand_ip)" "$@"
}

need() { # need SIDE WHAT STATUS EXPECTED
  if [ "$3" != "$4" ]; then
    echo "seeding failed on $1: $2 answered $3 (expected $4): $(head -c 300 "$TMP/$1.body")" >&2
    exit 2
  fi
}

reg_body() { # reg_body EMAIL ROLE [NAME] [EXTRA_JSON]
  printf '{"name":"%s","email":"%s","password":"%s","role":"%s","locale":"ar"%s}' \
    "${3:-Contract User}" "$1" "$PASSWORD" "$2" "${4:-}"
}

email() { echo "c-$RUN-$(next_n)@example.com"; }

# ------------------------------------------------------------------ setup ---

echo "oracle: $ORACLE   fork: $FORK   run: $RUN   json: $JSON_TOOL"
for side in O F; do
  for _ in $(seq 1 60); do
    status=$(send "$side" GET /health "" 2>/dev/null)
    [ "$status" = 200 ] && break
    sleep 1
  done
  touch "$TMP/$side.body"
  need "$side" /health "$status" 200
done

if [ "${CONTRACT_SKIP_ADMIN:-0}" != 1 ]; then
  for svc in oracle fork; do
    MSYS_NO_PATHCONV=1 docker compose -p "$PROJECT" -f "$HERE/docker-compose.contract.yml" exec -T "$svc" \
      /app/maqraa-backend create-admin --name "Contract Admin" --email "$ADMIN_EMAIL" --password "$ADMIN_PASSWORD" \
      >/dev/null 2>&1 || true
  done
fi

LOGIN_ADMIN="{\"email\":\"$ADMIN_EMAIL\",\"password\":\"$ADMIN_PASSWORD\"}"
TEACHER_EMAIL=$(email)
STUDENT_EMAIL=$(email)
for side in O F; do
  status=$(seed "$side" POST /api/auth/login "$LOGIN_ADMIN"); need "$side" "admin login" "$status" 200
  admin=$(jv "$side" .token)
  # AF-022: sign-up makes students only; the admin creates the teacher (both
  # sides the same way), then she signs in.
  status=$(seed "$side" POST /api/users \
    "{\"name\":\"Contract Teacher\",\"email\":\"$TEACHER_EMAIL\",\"password\":\"$PASSWORD\",\"role\":\"teacher\"}" \
    "Authorization: Bearer $admin")
  need "$side" "teacher created by admin" "$status" 200
  status=$(seed "$side" POST /api/auth/login "{\"email\":\"$TEACHER_EMAIL\",\"password\":\"$PASSWORD\"}")
  need "$side" "teacher login" "$status" 200
  teacher=$(jv "$side" .token)
  status=$(seed "$side" POST /api/auth/register "$(reg_body "$STUDENT_EMAIL" student "Contract Student")")
  need "$side" "student register" "$status" 200
  student=$(jv "$side" .token)
  student_id=$(jv "$side" .user.id)
  if [ "$side" = O ]; then
    O[admin]=$admin; O[teacher]=$teacher; O[student]=$student; O[student_id]=$student_id
  else
    F[admin]=$admin; F[teacher]=$teacher; F[student]=$student; F[student_id]=$student_id
  fi
done

# Rooms: 0 and 1 listed (public, set up), 2 private, 3 public but not set up.
WHEN=$(date -u -d '+2 days' +%Y-%m-%dT%H:00:00Z 2>/dev/null || date -u -v+2d +%Y-%m-%dT%H:00:00Z)
for side in O F; do
  for i in 0 1 2 3; do
    public=true; [ "$i" = 2 ] && public=false
    status=$(seed "$side" POST /api/rooms \
      "{\"name\":\"Contract Room $i\",\"is_public\":$public,\"max_students\":10,\"riwaya\":\"hafs\",\"halaqah_type\":\"hifz\",\"description\":\"Room $i\",\"enrollment_open\":true,\"timezone\":\"Asia/Muscat\"}" \
      "Authorization: Bearer {teacher}")
    need "$side" "create room $i" "$status" 200
    room=$(jv "$side" .id)
    if [ "$side" = O ]; then O[room$i]=$room; else F[room$i]=$room; fi
    if [ "$i" != 3 ]; then
      status=$(seed "$side" POST /api/sessions \
        "{\"room_id\":\"$room\",\"title\":\"Session $i\",\"scheduled_at\":\"$WHEN\",\"duration_minutes\":45}" \
        "Authorization: Bearer {teacher}")
      need "$side" "create session $i" "$status" 201
      status=$(seed "$side" PUT "/api/rooms/$room/setup-complete" "" "Authorization: Bearer {teacher}")
      need "$side" "setup room $i" "$status" 200
    fi
  done
  status=$(seed "$side" POST /api/share-links "{\"target_type\":\"halaqah\",\"target_id\":\"{room0}\"}" \
    "Authorization: Bearer {teacher}")
  need "$side" "share link" "$status" 201
done
O[none]=$(cat /proc/sys/kernel/random/uuid 2>/dev/null || echo 00000000-0000-4000-8000-000000000001)
F[none]=${O[none]}

# ------------------------------------------------------------ public config ---

echo "== /api/config"
check "config" --strip-config --headers GET /api/config "" "Origin: https://elsewhere.example"
check "config (registration closed)" --strip-config GET /closed/api/config

# ------------------------------------------------------------- registration ---

echo "== register: success and duplicates"
E=$(email)
check "register student" POST /api/auth/register "$(reg_body "$E" student)"
check "register duplicate" POST /api/auth/register "$(reg_body "$E" student)"
check "register duplicate, other case" POST /api/auth/register "$(reg_body "$(echo "$E" | tr a-z A-Z)" student)"
# AF-022: differs on purpose (oracle 200, fork 403 teacher_signup_closed).
check "register teacher" POST /api/auth/register "$(reg_body "$(email)" teacher)"
check "register Arabic name" POST /api/auth/register "$(reg_body "$(email)" student '\u0639\u0627\u0626\u0634\u0629 \u0645\u062d\u0645\u062f')"
check "register name with spaces around" POST /api/auth/register "$(reg_body "$(email)" student '   Spaced Name   ')"
check "register e-mail without @" POST /api/auth/register "$(reg_body "noat-$RUN-x.example.com" student)"
check "register unknown timezone" POST /api/auth/register "$(reg_body "$(email)" student "Tz User" ',"timezone":"Mars/Olympus"')"
check "register unknown share token" POST /api/auth/register "$(reg_body "$(email)" student "Share User" ',"share_token":"nope"')"
check "register demographics" POST /api/auth/register "$(reg_body "$(email)" student "Demo User" ',"gender":"female","birth_year":1990,"country_code":"om"')"

echo "== register: bad input"
check "role admin" POST /api/auth/register "$(reg_body "$(email)" admin)"
check "role empty" POST /api/auth/register "$(reg_body "$(email)" "")"
check "role missing" POST /api/auth/register "{\"name\":\"No Role\",\"email\":\"$(email)\",\"password\":\"$PASSWORD\"}"
check "email empty" POST /api/auth/register "$(reg_body "   " student)"
check "password 7 chars" POST /api/auth/register "{\"name\":\"Short Pw\",\"email\":\"$(email)\",\"password\":\"1234567\",\"role\":\"student\"}"
check "password 8 chars" POST /api/auth/register "{\"name\":\"Ok Pw\",\"email\":\"$(email)\",\"password\":\"12345678\",\"role\":\"student\"}"
check "gender other" POST /api/auth/register "$(reg_body "$(email)" student "G User" ',"gender":"other"')"
check "birth year 1800" POST /api/auth/register "$(reg_body "$(email)" student "B User" ',"birth_year":1800')"
check "country XYZ" POST /api/auth/register "$(reg_body "$(email)" student "C User" ',"country_code":"XYZ"')"
check "malformed JSON" POST /api/auth/register '{"name":'
check "wrong JSON type" POST /api/auth/register '{"name":1,"email":"x","password":"y","role":"student"}'

echo "== register: names"
for nm in 'x' '   ' 'ab' "$(printf 'a%.0s' $(seq 60))" "$(printf 'a%.0s' $(seq 61))" \
  'Visit www.example' 'my http page' 'mail me@home' 'bit.ly fan' 't.me fan' 'see a://b' \
  'shop.com' 'shop.co' 'my.site' 'go.link' 'x.io' 'a.ly' 'a.me' 'a.ru' 'a.tr' 'a.top' 'a.xyz' 'a.net' 'a.org' \
  'a.comedy' 'a.com_' 'a .com' 'Dr. Ali' 'A.B. Smith' 'a-.com' \
  '\ud83d\ude00\ud83d\ude00' '\ud83d\ude00\ud83d\ude00\ud83d\ude00' '\u2764\ufe0f\u2764\ufe0f\u2764\ufe0f' \
  '\ud83d\udc4d\ud83c\udffd\ud83d\udc4d\ud83c\udffd' 'ok\u00a9\u00a9\u00a9' \
  'bad\u202ename' 'zero\u200bwidth' 'tab\there' 'ctl\u0085x' 'iso\u2066x' \
  '\u0639\u0627\u0626\u0634\u0629'; do
  check "name '$nm'" POST /api/auth/register "$(reg_body "$(email)" student "$nm")"
done

echo "== register: disposable e-mail"
for em in "x$RUN@mailinator.com" "x$RUN@YOPMAIL.com" "x$RUN@sub.guerrillamail.com" "x$RUN@mailinator.com." \
  "x$RUN@notmailinator.com" "x$RUN@moravita.com" "x$RUN@mytemp.email"; do
  check "email $em" POST /api/auth/register "$(reg_body "$em" student)"
done
check "disposable + bad name (name first)" POST /api/auth/register "$(reg_body "y$RUN@mailinator.com" student x)"

echo "== register: honeypot"
check "honeypot filled" POST /api/auth/register "$(reg_body "$(email)" student "Bot" ',"website":"http://spam.example"')"
check "honeypot filled, bad fields" POST /api/auth/register '{"name":"x","email":"","password":"","role":"admin","website":"y"}'
check "honeypot blank" POST /api/auth/register "$(reg_body "$(email)" student "Human" ',"website":"   "')"

echo "== register: Turnstile (needs internet for the pass/fail variants)"
check "captcha: no token" POST /captcha-pass/api/auth/register "$(reg_body "$(email)" student)"
check "captcha: blank token" POST /captcha-pass/api/auth/register "$(reg_body "$(email)" student "Cap User" ',"turnstile_token":"  "')"
check "captcha: test key passes" POST /captcha-pass/api/auth/register "$(reg_body "$(email)" student "Cap User" ',"turnstile_token":"XXXX.DUMMY.TOKEN.XXXX"')"
check "captcha: test key fails" POST /captcha-fail/api/auth/register "$(reg_body "$(email)" student "Cap User" ',"turnstile_token":"XXXX.DUMMY.TOKEN.XXXX"')"
check "captcha: service down" POST /captcha-down/api/auth/register "$(reg_body "$(email)" student "Cap User" ',"turnstile_token":"tok"')"
check "captcha: down, bad name" POST /captcha-down/api/auth/register "$(reg_body "$(email)" student x ',"turnstile_token":"tok"')"
check "captcha: honeypot first" POST /captcha-down/api/auth/register "$(reg_body "$(email)" student "Bot" ',"website":"x"')"

echo "== register: closed and circuit breaker"
check "closed" POST /closed/api/auth/register "$(reg_body "$(email)" student)"
check "closed + honeypot" POST /closed/api/auth/register "$(reg_body "$(email)" student "Bot" ',"website":"x"')"
check "closed + bad input" POST /closed/api/auth/register '{"name":"x","email":"","password":"","role":"admin"}'
check "global limit reached" POST /lowglobal/api/auth/register "$(reg_body "$(email)" student)"
check "global limit + honeypot" POST /lowglobal/api/auth/register "$(reg_body "$(email)" student "Bot" ',"website":"x"')"

echo "== register: 51 attempts from one address (limit 50 per hour)"
IP=$(rand_ip)
same=0
for i in $(seq 1 50); do
  os=$(send O POST /api/auth/register "$(reg_body "ip-$RUN-$i@example.com" student)" "X-Real-IP: $IP")
  fs=$(send F POST /api/auth/register "$(reg_body "ip-$RUN-$i@example.com" student)" "X-Real-IP: $IP")
  if [ "$os" = "$fs" ] && [ "$os" = 200 ]; then same=$((same + 1)); fi
done
if [ "$same" = 50 ]; then
  PASS=$((PASS + 1)); printf 'PASS  %-58s %s\n' "attempts 1-50 from $IP" "all 200 on both"
else
  FAIL=$((FAIL + 1)); FAILED_CASES+=("attempts 1-50"); echo "FAIL  attempts 1-50 from $IP: only $same matched with 200"
fi
check "attempt 51 from the same address" --ip "$IP" POST /api/auth/register "$(reg_body "ip-$RUN-51@example.com" student)"
check "attempt 52, honeypot" --ip "$IP" POST /api/auth/register "$(reg_body "ip-$RUN-52@example.com" student "Bot" ',"website":"x"')"
check "attempt from another address" POST /api/auth/register "$(reg_body "ip-$RUN-53@example.com" student)"

# ------------------------------------------------------------------- login ---

echo "== login"
check "login admin" POST /api/auth/login "$LOGIN_ADMIN"
check "login teacher" POST /api/auth/login "{\"email\":\"$TEACHER_EMAIL\",\"password\":\"$PASSWORD\"}"
check "login student" POST /api/auth/login "{\"email\":\"$STUDENT_EMAIL\",\"password\":\"$PASSWORD\"}"
check "login wrong password" POST /api/auth/login "{\"email\":\"$STUDENT_EMAIL\",\"password\":\"wrong-password\"}"
check "login unknown e-mail" POST /api/auth/login "{\"email\":\"nobody-$RUN@example.com\",\"password\":\"$PASSWORD\"}"
check "google sign-in, not configured" POST /api/auth/google '{"credential":"x","role":"student"}'
check "forgot password" POST /api/auth/password/forgot "{\"email\":\"$STUDENT_EMAIL\"}"

# ---------------------------------------------------------------- profiles ---

echo "== profile names"
check "PUT /api/auth/me bad name" PUT /api/auth/me "{\"name\":\"see www.x\",\"email\":\"$STUDENT_EMAIL\"}" "Authorization: Bearer {student}"
check "PUT /api/auth/me good name" PUT /api/auth/me "{\"name\":\" Contract Student \",\"email\":\"$STUDENT_EMAIL\"}" "Authorization: Bearer {student}"
check "PUT /api/auth/me no e-mail" PUT /api/auth/me '{"name":"Contract Student","email":" "}' "Authorization: Bearer {student}"
check "PUT /api/auth/me taken e-mail" PUT /api/auth/me "{\"name\":\"Contract Student\",\"email\":\"$TEACHER_EMAIL\"}" "Authorization: Bearer {student}"
check "PUT /api/auth/profile bad name" PUT /api/auth/profile '{"name":"x"}' "Authorization: Bearer {student}"
check "PUT /api/auth/profile good name" PUT /api/auth/profile '{"name":"Contract Student"}' "Authorization: Bearer {student}"
check "PUT /api/auth/profile bad gender" PUT /api/auth/profile '{"gender":"other"}' "Authorization: Bearer {student}"
check "PUT /api/users/{id} bad name + bad role" PUT '/api/users/{student_id}' '{"name":"x","role":"nope"}' "Authorization: Bearer {admin}"
check "PUT /api/users/{id} bad role" PUT '/api/users/{student_id}' '{"role":"nope"}' "Authorization: Bearer {admin}"
check "PUT /api/users/{id} taken e-mail" PUT '/api/users/{student_id}' "{\"email\":\"$TEACHER_EMAIL\"}" "Authorization: Bearer {admin}"
check "PUT /api/users/{id} good name" PUT '/api/users/{student_id}' '{"name":"Contract Student"}' "Authorization: Bearer {admin}"
check "PUT /api/users/{id} as teacher" PUT '/api/users/{student_id}' '{"name":"Contract Student"}' "Authorization: Bearer {teacher}"
check "POST /api/users does not check names" POST /api/users "{\"name\":\"x\",\"email\":\"$(email)\",\"password\":\"$PASSWORD\",\"role\":\"student\"}" "Authorization: Bearer {admin}"

# ------------------------------------------------------------- public feed ---

echo "== public halaqat"
SITE="Origin: https://site.example"
check "feed" --headers --value .total GET /api/public/halaqat "" "$SITE"
check "feed, second listed origin" --headers GET /api/public/halaqat "" "Origin: https://www.site.example"
check "feed, other origin" --headers GET /api/public/halaqat "" "Origin: https://evil.example"
check "feed, no origin" --headers GET /api/public/halaqat
check "feed preflight" --headers OPTIONS /api/public/halaqat "" "$SITE" "Access-Control-Request-Method: GET"
check "feed preflight, other origin" --headers OPTIONS /api/public/halaqat "" "Origin: https://evil.example" "Access-Control-Request-Method: GET"
check "feed hifz" --value .total GET '/api/public/halaqat?halaqah_type=hifz'
check "feed tilawa" --value .total GET '/api/public/halaqat?halaqah_type=tilawa'
check "feed empty type" --value .total GET '/api/public/halaqat?halaqah_type='
check "feed bad type" GET '/api/public/halaqat?halaqah_type=bogus'
check "feed limit 1" --value .total GET '/api/public/halaqat?limit=1'
check "feed limit 0" --value .total GET '/api/public/halaqat?limit=0'
check "feed limit -5" --value .total GET '/api/public/halaqat?limit=-5'
check "feed limit 1000" --value .total GET '/api/public/halaqat?limit=1000'
check "feed limit abc" GET '/api/public/halaqat?limit=abc'
check "detail listed" --headers GET '/api/public/halaqat/{room0}' "" "$SITE"
check "detail listed, no share link" GET '/api/public/halaqat/{room1}'
check "detail private" GET '/api/public/halaqat/{room2}'
check "detail not set up" GET '/api/public/halaqat/{room3}'
check "detail unknown" GET '/api/public/halaqat/{none}'
check "detail bad id" GET '/api/public/halaqat/not-a-uuid'

echo "== website listing"
check "listing: no token" PUT '/api/admin/rooms/{room0}/website-listing' '{"website_listed":false}'
check "listing: teacher" PUT '/api/admin/rooms/{room0}/website-listing' '{"website_listed":false}' "Authorization: Bearer {teacher}"
check "listing: student" PUT '/api/admin/rooms/{room0}/website-listing' '{"website_listed":false}' "Authorization: Bearer {student}"
check "listing: admin off" PUT '/api/admin/rooms/{room0}/website-listing' '{"website_listed":false}' "Authorization: Bearer {admin}"
check "feed after off" --value .total GET /api/public/halaqat
check "detail after off" GET '/api/public/halaqat/{room0}'
check "listing: admin on" PUT '/api/admin/rooms/{room0}/website-listing' '{"website_listed":true}' "Authorization: Bearer {admin}"
check "feed after on" --value .total GET /api/public/halaqat
check "listing: private room" PUT '/api/admin/rooms/{room2}/website-listing' '{"website_listed":true}' "Authorization: Bearer {admin}"
check "listing: unknown room" PUT '/api/admin/rooms/{none}/website-listing' '{"website_listed":true}' "Authorization: Bearer {admin}"
check "listing: empty body" PUT '/api/admin/rooms/{room0}/website-listing' '{}' "Authorization: Bearer {admin}"
check "listing: wrong type" PUT '/api/admin/rooms/{room0}/website-listing' '{"website_listed":"yes"}' "Authorization: Bearer {admin}"
check "listing: bad id" PUT '/api/admin/rooms/not-a-uuid/website-listing' '{"website_listed":true}' "Authorization: Bearer {admin}"

echo "== rooms carry website_listed"
check "room detail" --value .website_listed GET '/api/rooms/{room0}' "" "Authorization: Bearer {teacher}"
check "room list (teacher)" GET /api/rooms "" "Authorization: Bearer {teacher}"
check "room list (admin)" GET /api/rooms "" "Authorization: Bearer {admin}"

# ----------------------------------------------------------------- summary ---

echo
echo "matched: $PASS   differed: $FAIL"
if [ ${#ALLOWED_SEEN[@]} -gt 0 ]; then
  echo "allowed differences (not counted):"
  printf '  %s\n' "${ALLOWED_SEEN[@]}"
fi
if [ "$FAIL" -gt 0 ]; then
  echo "differing cases:"
  printf '  %s\n' "${FAILED_CASES[@]}"
  exit 1
fi
