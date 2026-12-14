#!/usr/bin/env bash
# AF-037: warns the owner by e-mail when the platform's e-mail sending nears
# the limits of its Resend plan (free plan: 100 a day, 3,000 a month).
#
#   scripts/email-quota.sh             # check; warn when a threshold is crossed (cron, every 15 minutes)
#   scripts/email-quota.sh --dry-run   # print the counts and what would be sent; sends and changes nothing
#   scripts/email-quota.sh --status    # two lines for status.sh
#   scripts/email-quota.sh --test      # send one warning now with TEST in the subject (costs one e-mail)
#
# What is counted, on Resend's own windows:
#   - the backend's `notifications` rows with status 'sent', by sent_at. Every
#     e-mail the backend sends goes through that table, one recipient a row;
#   - the e-mails this script sent itself (its state folder, sent.log);
#   - day: the UTC calendar day (Resend's daily quota resets at 00:00 UTC,
#     04:00 in Muscat); month: from day EMAIL_QUOTA_MONTH_START_DAY (UTC).
# Corrections from Resend itself:
#   - the x-resend-daily-quota / x-resend-monthly-quota headers that Resend
#     returns when this script sends (usage before that e-mail), plus what was
#     sent after it; the higher of that and the table count wins;
#   - a "daily_quota_exceeded" / "monthly_quota_exceeded" in the backend's log
#     or on a failed notification counts as the limit reached. The backend's
#     resend-rs 0.25 does not keep that name (every HTTP 429 becomes "Too many
#     requests. Limit is ..."), so today this fires only if that changes;
#   - the backend's "Too many requests" refusals of the UTC day are shown by
#     --status and written to the journal once a day. They are not a trigger:
#     a 429 can also be Resend's per-second rate limit.
# Not seen: e-mails sent through the same Resend account by anything else
# (another app, a curl by hand) until this script's next send brings the
# headers; received e-mails, which Resend also counts.
#
# One e-mail per threshold per day or month: a warning at EMAIL_QUOTA_*_WARN_PERCENT
# and a stronger one at 100%. A warning that Resend refuses (the limit is
# already used up) is kept in pending/ and sent again on every run until it
# goes through, at the latest after the quota resets. Every warning is also
# written to the system journal (tag afifa-email-quota; Grafana Alloy ships it
# once monitoring is on) and shown by status.sh.
#
# Settings: $APP_DIR/email-quota.env (see email-quota.env.example). Not .env:
# a new key there changes afifa-backend's compose config hash, so the next
# config deploy would recreate the backend.
set -euo pipefail
APP_DIR="${APP_DIR:-/opt/afifa}"
mode=run
case "${1:-}" in
  "") ;;
  --dry-run) mode=dry ;;
  --status) mode=status ;;
  --test) mode=test ;;
  -h|--help) sed -n '2,39p' "$0"; exit 0 ;;
  *) echo "unknown option: $1 (use --dry-run, --status, --test)" >&2; exit 2 ;;
esac

# ---- settings ------------------------------------------------------------
EMAIL_QUOTA_CONFIG="${EMAIL_QUOTA_CONFIG:-$APP_DIR/email-quota.env}"
if [ -f "$EMAIL_QUOTA_CONFIG" ]; then set -a; . "$EMAIL_QUOTA_CONFIG"; set +a; fi
: "${EMAIL_QUOTA_ALERT_TO:=}"                 # owner's address; empty: journal and log only
: "${EMAIL_QUOTA_PLAN:=Resend Free}"
: "${EMAIL_QUOTA_DAILY_LIMIT:=100}"           # 0: the plan has no daily limit (paid plans)
: "${EMAIL_QUOTA_MONTHLY_LIMIT:=3000}"        # 0: do not watch the month
: "${EMAIL_QUOTA_DAILY_WARN_PERCENT:=80}"
: "${EMAIL_QUOTA_MONTHLY_WARN_PERCENT:=80}"
: "${EMAIL_QUOTA_MONTH_START_DAY:=1}"         # day of the month the plan's month starts (UTC), 1-28
: "${EMAIL_QUOTA_ADVICE_AR:=}"                # one line replacing the built-in price advice
: "${EMAIL_QUOTA_ADVICE_EN:=}"
: "${EMAIL_QUOTA_STATE_DIR:=$APP_DIR/data/email-quota}"
# Test hooks: fake counts never reach Resend unless EMAIL_QUOTA_FAKE_SEND says
# what Resend would have answered (200, 429, ...); then nothing is sent either.
: "${EMAIL_QUOTA_NOW:=}"                      # a fixed time, e.g. 2026-12-14T23:50:00Z
: "${EMAIL_QUOTA_FAKE_DAILY:=}"
: "${EMAIL_QUOTA_FAKE_MONTHLY:=}"
: "${EMAIL_QUOTA_FAKE_EXHAUSTED:=}"           # daily, monthly or daily,monthly
: "${EMAIL_QUOTA_FAKE_REFUSED:=}"             # backend 429 refusals today
: "${EMAIL_QUOTA_FAKE_SEND:=}"

fake_counts=no
if [ -n "$EMAIL_QUOTA_FAKE_DAILY$EMAIL_QUOTA_FAKE_MONTHLY$EMAIL_QUOTA_FAKE_EXHAUSTED$EMAIL_QUOTA_FAKE_REFUSED" ]; then fake_counts=yes; fi
if [ "$fake_counts" = yes ] && [ -z "$EMAIL_QUOTA_FAKE_SEND" ] && [ "$mode" != status ]; then mode=dry; fi

int() { case "$2" in ''|*[!0-9]*) echo "email-quota: $1 must be a whole number, got '$2'" >&2; exit 2 ;; esac; }
int EMAIL_QUOTA_DAILY_LIMIT "$EMAIL_QUOTA_DAILY_LIMIT"
int EMAIL_QUOTA_MONTHLY_LIMIT "$EMAIL_QUOTA_MONTHLY_LIMIT"
int EMAIL_QUOTA_DAILY_WARN_PERCENT "$EMAIL_QUOTA_DAILY_WARN_PERCENT"
int EMAIL_QUOTA_MONTHLY_WARN_PERCENT "$EMAIL_QUOTA_MONTHLY_WARN_PERCENT"
int EMAIL_QUOTA_MONTH_START_DAY "$EMAIL_QUOTA_MONTH_START_DAY"
if [ "$EMAIL_QUOTA_MONTH_START_DAY" -lt 1 ] || [ "$EMAIL_QUOTA_MONTH_START_DAY" -gt 28 ]; then
  echo "email-quota: EMAIL_QUOTA_MONTH_START_DAY must be 1-28" >&2; exit 2
fi

# ---- time windows (always UTC; the server's own zone does not matter) ------
if [ -n "$EMAIL_QUOTA_NOW" ]; then now=$(date -u -d "$EMAIL_QUOTA_NOW" +%s); else now=$(date -u +%s); fi
day_key=$(date -u -d "@$now" +%F)
day_start="${day_key}T00:00:00Z"
day_start_epoch=$(date -u -d "$day_start" +%s)
msd=$(printf %02d "$EMAIL_QUOTA_MONTH_START_DAY")
if [ "$(date -u -d "@$now" +%-d)" -ge "$EMAIL_QUOTA_MONTH_START_DAY" ]; then
  month_key="$(date -u -d "@$now" +%Y-%m)-$msd"
else
  month_key="$(date -u -d "$(date -u -d "@$now" +%Y-%m)-15 -1 month" +%Y-%m)-$msd"
fi
month_start="${month_key}T00:00:00Z"
month_start_epoch=$(date -u -d "$month_start" +%s)
month_next_key=$(date -u -d "$month_key +1 month" +%F)
stamp() { date -u -d "@$now" +%FT%TZ; }

state="$EMAIL_QUOTA_STATE_DIR"
if [ "$mode" != dry ] && [ "$mode" != status ]; then mkdir -p "$state/done" "$state/pending"; chmod 700 "$state"; fi

# ---- counts ----------------------------------------------------------------
psql_q() { docker exec afifa-db psql -U maqraa -d maqraa -Atc "$1"; }

db_sent_since() {  # $1: UTC ISO start
  psql_q "SELECT count(*) FROM notifications WHERE status = 'sent' AND sent_at >= '$1'::timestamptz"
}

own_sent_since() {  # $1: epoch (inclusive). sent.log: epoch iso kind key http daily_hdr monthly_hdr
  if [ -f "$state/sent.log" ]; then
    awk -v s="$1" '$1 >= s && $5 == 200 { n++ } END { print n + 0 }' "$state/sent.log"
  else
    echo 0
  fi
}

# The last quota headers Resend sent back: "epoch daily monthly" (- when absent).
# Resend reports the usage before the e-mail it just took (seen 2026-12-14:
# day 0 on the day's first e-mail), so that e-mail is added: +1.
last_headers() {
  if [ -f "$state/sent.log" ]; then
    awk '$5 == 200 && ($6 != "-" || $7 != "-") {
           l = $1 " " ($6 == "-" ? "-" : $6 + 1) " " ($7 == "-" ? "-" : $7 + 1) }
         END { print l }' "$state/sent.log"
  fi
}

quota_error_since() {  # $1 daily|monthly, $2 UTC ISO start
  # Failed rows only: a queued row keeps its last_error and gets a scheduled_at
  # after the backoff, which can fall in the next day or month.
  local n=0 m=0
  n=$(docker logs --since "$2" afifa-backend 2>&1 | grep -ciE "$1[_ ]quota[_ ]exceeded|your $1 email quota" || true)
  m=$(psql_q "SELECT count(*) FROM notifications WHERE status = 'failed'
              AND last_error ILIKE '%${1}_quota_exceeded%' AND scheduled_at >= '$2'::timestamptz" 2>/dev/null || echo 0)
  echo $(( ${n:-0} + ${m:-0} ))
}

refused_since() {  # $1 UTC ISO start: backend sends Resend answered with HTTP 429
  docker logs --since "$1" afifa-backend 2>&1 | grep -c "email send failed: Too many requests" || true
}

if [ "$fake_counts" = yes ]; then
  daily=${EMAIL_QUOTA_FAKE_DAILY:-0}; monthly=${EMAIL_QUOTA_FAKE_MONTHLY:-0}
  int EMAIL_QUOTA_FAKE_DAILY "$daily"; int EMAIL_QUOTA_FAKE_MONTHLY "$monthly"
  daily_db=$daily; monthly_db=$monthly; daily_own=0; monthly_own=0
  daily_ex=0; monthly_ex=0
  case ",$EMAIL_QUOTA_FAKE_EXHAUSTED," in *,daily,*) daily_ex=1 ;; esac
  case ",$EMAIL_QUOTA_FAKE_EXHAUSTED," in *,monthly,*) monthly_ex=1 ;; esac
  refused=${EMAIL_QUOTA_FAKE_REFUSED:-0}; int EMAIL_QUOTA_FAKE_REFUSED "$refused"
  hdr=$(last_headers)
else
  if ! daily_db=$(db_sent_since "$day_start") || ! monthly_db=$(db_sent_since "$month_start"); then
    echo "$(stamp) email-quota: cannot read the notifications table (is afifa-db running?)" >&2
    [ "$mode" = status ] && { echo "emails sent     : count unavailable"; exit 0; }
    exit 1
  fi
  daily_own=$(own_sent_since "$day_start_epoch"); monthly_own=$(own_sent_since "$month_start_epoch")
  daily=$(( daily_db + daily_own )); monthly=$(( monthly_db + monthly_own ))
  daily_ex=$(quota_error_since daily "$day_start"); monthly_ex=$(quota_error_since monthly "$month_start")
  refused=$(refused_since "$day_start")
  hdr=$(last_headers)
fi
hdr_note=""
if [ -n "$hdr" ]; then
  read -r h_epoch h_daily h_monthly <<<"$hdr"
  # Add what went out after Resend's answer: the table rows sent since then and
  # this script's later sends. That keeps e-mails Resend saw and the table did
  # not (another sender) in the count.
  after=0
  if [ "$fake_counts" = no ]; then
    after=$(( $(db_sent_since "$(date -u -d "@$h_epoch" +%FT%TZ)") + $(own_sent_since $(( h_epoch + 1 ))) ))
  fi
  [ "$h_daily" != "-" ] && h_daily=$(( h_daily + after ))
  [ "$h_monthly" != "-" ] && h_monthly=$(( h_monthly + after ))
  if [ "$h_epoch" -ge "$day_start_epoch" ] && [ "$h_daily" != "-" ] && [ "$h_daily" -gt "$daily" ]; then daily=$h_daily; fi
  if [ "$h_epoch" -ge "$month_start_epoch" ] && [ "$h_monthly" != "-" ] && [ "$h_monthly" -gt "$monthly" ]; then monthly=$h_monthly; fi
  hdr_note="Resend said at $(date -u -d "@$h_epoch" '+%F %H:%M') UTC, plus $after sent since: day $h_daily, month $h_monthly"
fi

warn_at() { echo $(( ($1 * $2 + 99) / 100 )); }   # limit, percent -> count, rounded up

# ---- messages ----------------------------------------------------------------
fmt() { printf "%'d" "$1" 2>/dev/null || printf '%d' "$1"; }

advice_ar() {
  if [ -n "$EMAIL_QUOTA_ADVICE_AR" ]; then printf '%s\n' "$EMAIL_QUOTA_ADVICE_AR"; return; fi
  cat <<'TXT'
ننصح بالاشتراك في خطة مدفوعة من Resend:
- Pro بـ 20 دولارًا في الشهر: 50,000 رسالة في الشهر، بلا حد يومي.
- Pro بـ 35 دولارًا في الشهر: 100,000 رسالة في الشهر.
(الأسعار من صفحة الأسعار resend.com/pricing كما قُرئت يوم 2026-12-14، وتُدفع شهريًا. تأكد منها قبل الدفع.)
للاشتراك: https://resend.com/settings/billing
بعد الاشتراك يجب رفع حد البريد اليومي في المنصة (EMAIL_DAILY_BUDGET، اليوم 100) وحدود هذا التنبيه، وإلا بقيت المنصة تؤخر بعض الرسائل عند 100 في اليوم.
TXT
}

advice_en() {
  if [ -n "$EMAIL_QUOTA_ADVICE_EN" ]; then printf '%s\n' "$EMAIL_QUOTA_ADVICE_EN"; return; fi
  cat <<'TXT'
We advise buying a paid Resend plan:
- Pro at $20 a month: 50,000 e-mails a month, no daily limit.
- Pro at $35 a month: 100,000 e-mails a month.
(Prices from resend.com/pricing as read on 2026-12-14, billed monthly. Check them before paying.)
To subscribe: https://resend.com/settings/billing
After subscribing, the platform's own daily e-mail budget (EMAIL_DAILY_BUDGET, now 100) and this warning's limits must be raised too, or the platform keeps holding back some e-mails at 100 a day.
TXT
}

# compose <kind> <key> <count> <limit>  ->  sets SUBJECT, TEXT, HTML
compose() {
  local kind=$1 key=$2 n=$3 lim=$4 pct ar en ar_subj en_subj
  pct=$(( lim > 0 ? n * 100 / lim : 0 ))
  case "$kind" in
    daily-warn)
      ar_subj="تنبيه عفيفة: $n من $lim رسالة بريد اليوم"
      en_subj="Afifa: $n of $lim e-mails used today"
      ar="أرسلت منصة عفيفة يوم $key (بتوقيت UTC) $n رسالة بريد إلكتروني، والحد اليومي في خطة $EMAIL_QUOTA_PLAN هو $lim رسالة، أي $pct% من الحد.
إذا بلغ العدد $lim رفض Resend كل رسالة أخرى حتى منتصف الليل بتوقيت UTC (الساعة 4:00 فجرًا بتوقيت مسقط): لن تصل رموز الدخول ولا روابط التحقق ولا التذكيرات ولا الدعوات."
      en="On $key (UTC) the Afifa platform has sent $n e-mails. The daily limit of the $EMAIL_QUOTA_PLAN plan is $lim, so $pct% is used.
At $lim Resend refuses every further e-mail until midnight UTC (04:00 in Muscat): sign-in codes, verification links, reminders and invitations will not arrive." ;;
    daily-full)
      ar_subj="عاجل: عفيفة بلغت حد البريد اليومي ($n من $lim)"
      en_subj="URGENT: Afifa reached the daily e-mail limit ($n of $lim)"
      ar="بلغت منصة عفيفة يوم $key (بتوقيت UTC) الحد اليومي للبريد في خطة $EMAIL_QUOTA_PLAN: $n من $lim رسالة.
بعد ذلك يرفض Resend كل رسالة جديدة حتى منتصف الليل بتوقيت UTC (الساعة 4:00 فجرًا بتوقيت مسقط): لا تصل رموز الدخول ولا روابط التحقق ولا التذكيرات. لهذا السبب قد تصلك هذه الرسالة نفسها متأخرة، بعد أن يعود الحد."
      en="On $key (UTC) the Afifa platform reached the daily e-mail limit of the $EMAIL_QUOTA_PLAN plan: $n of $lim.
From then on Resend refuses every new e-mail until midnight UTC (04:00 in Muscat): sign-in codes, verification links and reminders do not arrive. For the same reason this message may reach you late, after the limit resets." ;;
    monthly-warn)
      ar_subj="تنبيه عفيفة: $(fmt "$n") من $(fmt "$lim") رسالة بريد هذا الشهر"
      en_subj="Afifa: $(fmt "$n") of $(fmt "$lim") e-mails used this month"
      ar="أرسلت منصة عفيفة منذ $key (بتوقيت UTC) $(fmt "$n") رسالة بريد إلكتروني، والحد الشهري في خطة $EMAIL_QUOTA_PLAN هو $(fmt "$lim") رسالة، أي $pct% من الحد.
إذا بلغ العدد $(fmt "$lim") رفض Resend كل رسالة أخرى حتى بداية الشهر التالي ($month_next_key)."
      en="Since $key (UTC) the Afifa platform has sent $(fmt "$n") e-mails. The monthly limit of the $EMAIL_QUOTA_PLAN plan is $(fmt "$lim"), so $pct% is used.
At $(fmt "$lim") Resend refuses every further e-mail until the next month starts ($month_next_key)." ;;
    monthly-full)
      ar_subj="عاجل: عفيفة بلغت حد البريد الشهري ($(fmt "$n") من $(fmt "$lim"))"
      en_subj="URGENT: Afifa reached the monthly e-mail limit ($(fmt "$n") of $(fmt "$lim"))"
      ar="بلغت منصة عفيفة في الشهر الذي بدأ يوم $key (بتوقيت UTC) الحد الشهري للبريد في خطة $EMAIL_QUOTA_PLAN: $(fmt "$n") من $(fmt "$lim") رسالة.
بعد ذلك يرفض Resend كل رسالة جديدة حتى بداية الشهر التالي: لا تصل رموز الدخول ولا روابط التحقق ولا التذكيرات. لهذا السبب قد تصلك هذه الرسالة نفسها متأخرة."
      en="In the month that started on $key (UTC) the Afifa platform reached the monthly e-mail limit of the $EMAIL_QUOTA_PLAN plan: $(fmt "$n") of $(fmt "$lim").
From then on Resend refuses every new e-mail until the next month starts: sign-in codes, verification links and reminders do not arrive. For the same reason this message may reach you late." ;;
    *) echo "email-quota: unknown kind $kind" >&2; return 1 ;;
  esac
  SUBJECT="$ar_subj | $en_subj"
  local test_ar="" test_en=""
  if [ "$mode" = test ]; then
    SUBJECT="[تجربة / TEST] $SUBJECT"
    test_ar="هذه رسالة تجربة لتعرف شكل التنبيه، وليست تنبيهًا حقيقيًا. الأرقام فيها هي أرقام اليوم الحقيقية.

"
    test_en="This is a test, sent so you can see what the warning looks like; it is not a real warning. The numbers in it are today's real ones.

"
  fi
  local foot_ar="هذه رسالة آلية من خادم عفيفة (AF-037). هذه الرسالة نفسها تُحسب رسالةً واحدة من الحد."
  local foot_en="An automatic message from the Afifa server (AF-037). This message itself counts as one e-mail against the limit."
  AR_TEXT="السلام عليكم،

${test_ar}${ar}

$(advice_ar)

$foot_ar"
  EN_TEXT="${test_en}${en}

$(advice_en)

$foot_en"
  TEXT="$AR_TEXT

----------------------------------------

$EN_TEXT"
  HTML="<!doctype html><html><head><meta charset=\"utf-8\"></head><body style=\"margin:0;padding:16px;background:#f6f7fb\">
<div dir=\"rtl\" lang=\"ar\" style=\"text-align:right;font-family:Tahoma,Arial,sans-serif;font-size:15px;line-height:1.8;color:#1b2a4a;background:#fff;padding:16px;border-radius:8px\">$(to_html "$AR_TEXT")</div>
<div dir=\"ltr\" lang=\"en\" style=\"text-align:left;font-family:Arial,sans-serif;font-size:14px;line-height:1.6;color:#1b2a4a;background:#fff;padding:16px;border-radius:8px;margin-top:12px\">$(to_html "$EN_TEXT")</div>
</body></html>"
}

to_html() {
  local s=$1
  s=${s//&/&amp;}; s=${s//</&lt;}; s=${s//>/&gt;}
  s=${s//$'\n'/<br>}
  printf '%s' "$s"
}

# ---- sending -------------------------------------------------------------------
env_get() {
  local v
  v="$(grep -E "^$1=" "$APP_DIR/.env" 2>/dev/null | tail -1 | cut -d= -f2- | tr -d '\r')" || true
  v="${v%\"}"; v="${v#\"}"; v="${v%\'}"; v="${v#\'}"
  printf '%s' "$v"
}

log() { echo "$(stamp) $*"; }
journal() { logger -t afifa-email-quota -p "user.$1" -- "$2" 2>/dev/null || true; }

# send <kind> <key>  (SUBJECT, TEXT, HTML set). Returns 0 when Resend took it.
send() {
  local kind=$1 key=$2 code daily_h=- monthly_h=- err=""
  if [ -n "$EMAIL_QUOTA_FAKE_SEND" ]; then
    code=$EMAIL_QUOTA_FAKE_SEND
    [ "$code" = 200 ] || err="fake ${code}"
  else
    local api_key from_email from_name hdr body
    api_key=$(env_get RESEND_API_KEY); from_email=$(env_get EMAIL_FROM_EMAIL); from_name=$(env_get EMAIL_FROM_NAME)
    if [ -z "$api_key" ] || [ -z "$from_email" ]; then
      log "cannot send $kind $key: RESEND_API_KEY or EMAIL_FROM_EMAIL missing in $APP_DIR/.env"; return 1
    fi
    hdr=$(mktemp); body=$(mktemp)
    code=$(jq -n --arg from "${from_name:+$from_name <}$from_email${from_name:+>}" --arg to "$EMAIL_QUOTA_ALERT_TO" \
               --arg subject "$SUBJECT" --arg text "$TEXT" --arg html "$HTML" \
               '{from: $from, to: [$to], subject: $subject, text: $text, html: $html}' \
           | curl -s -m 30 -o "$body" -D "$hdr" -w '%{http_code}' -X POST https://api.resend.com/emails \
               -H "Authorization: Bearer $api_key" -H 'Content-Type: application/json' --data-binary @- ) || code=000
    daily_h=$(awk -F': *' 'tolower($1) == "x-resend-daily-quota" { gsub(/\r/, "", $2); print $2 }' "$hdr")
    monthly_h=$(awk -F': *' 'tolower($1) == "x-resend-monthly-quota" { gsub(/\r/, "", $2); print $2 }' "$hdr")
    [ "$code" = 200 ] || err=$(jq -r '(.name // "") + " " + (.message // "")' "$body" 2>/dev/null | head -c 200 || true)
    rm -f "$hdr" "$body"
  fi
  case "$daily_h" in ''|*[!0-9]*) daily_h=- ;; esac
  case "$monthly_h" in ''|*[!0-9]*) monthly_h=- ;; esac
  echo "$(date -u +%s) $(date -u +%FT%TZ) $kind $key $code $daily_h $monthly_h" >> "$state/sent.log"
  if [ "$code" = 200 ]; then
    log "sent $kind $key to the owner (Resend quota headers: day $daily_h, month $monthly_h)"
    return 0
  fi
  log "Resend refused $kind $key: HTTP $code $err; kept for the next run"
  journal warning "AF-037: e-mail warning $kind $key not delivered (HTTP $code $err)"
  return 1
}

# ---- status ---------------------------------------------------------------------
if [ "$mode" = status ]; then
  line="today $daily"
  [ "$EMAIL_QUOTA_DAILY_LIMIT" -gt 0 ] && line="$line / $EMAIL_QUOTA_DAILY_LIMIT"
  line="$line (UTC day $day_key), month $monthly"
  [ "$EMAIL_QUOTA_MONTHLY_LIMIT" -gt 0 ] && line="$line / $EMAIL_QUOTA_MONTHLY_LIMIT"
  echo "emails sent     : $line (since $month_key)"
  notes=()
  if [ "$EMAIL_QUOTA_DAILY_LIMIT" -gt 0 ]; then
    if [ "$daily" -ge "$EMAIL_QUOTA_DAILY_LIMIT" ] || [ "$daily_ex" -gt 0 ]; then notes+=("DAILY LIMIT REACHED")
    elif [ "$daily" -ge "$(warn_at "$EMAIL_QUOTA_DAILY_LIMIT" "$EMAIL_QUOTA_DAILY_WARN_PERCENT")" ]; then notes+=("daily over ${EMAIL_QUOTA_DAILY_WARN_PERCENT}%"); fi
  fi
  if [ "$EMAIL_QUOTA_MONTHLY_LIMIT" -gt 0 ]; then
    if [ "$monthly" -ge "$EMAIL_QUOTA_MONTHLY_LIMIT" ] || [ "$monthly_ex" -gt 0 ]; then notes+=("MONTHLY LIMIT REACHED")
    elif [ "$monthly" -ge "$(warn_at "$EMAIL_QUOTA_MONTHLY_LIMIT" "$EMAIL_QUOTA_MONTHLY_WARN_PERCENT")" ]; then notes+=("monthly over ${EMAIL_QUOTA_MONTHLY_WARN_PERCENT}%"); fi
  fi
  if [ -d "$state/pending" ]; then
    for f in "$state"/pending/*; do [ -e "$f" ] && notes+=("NOT DELIVERED: $(basename "$f")"); done
  fi
  if [ "$refused" -gt 0 ]; then notes+=("Resend refused $refused backend e-mails today with HTTP 429 (quota or rate limit; see docker logs afifa-backend)"); fi
  [ -z "$EMAIL_QUOTA_ALERT_TO" ] && notes+=("no EMAIL_QUOTA_ALERT_TO: warnings go to the log only")
  if [ ${#notes[@]} -gt 0 ]; then
    printf 'email warnings  : %s\n' "$(IFS=';'; echo "${notes[*]}" | sed 's/;/; /g')"
  else
    echo "email warnings  : none (warn at ${EMAIL_QUOTA_DAILY_WARN_PERCENT}%/day, ${EMAIL_QUOTA_MONTHLY_WARN_PERCENT}%/month; cron every 15 min)"
  fi
  if [ -n "$hdr_note" ]; then echo "resend's count  : ${hdr_note#Resend said }"; fi
  exit 0
fi

# ---- test ------------------------------------------------------------------------
if [ "$mode" = test ]; then
  [ -n "$EMAIL_QUOTA_ALERT_TO" ] || { echo "email-quota: set EMAIL_QUOTA_ALERT_TO in $EMAIL_QUOTA_CONFIG first" >&2; exit 2; }
  kind="${EMAIL_QUOTA_TEST_KIND:-daily-warn}"
  case "$kind" in daily-*) compose "$kind" "$day_key" "$daily" "$EMAIL_QUOTA_DAILY_LIMIT" ;;
                  *) compose "$kind" "$month_key" "$monthly" "$EMAIL_QUOTA_MONTHLY_LIMIT" ;; esac
  log "test: sending $kind with today's counts (day $daily, month $monthly)"
  send test "$day_key"
  exit $?
fi

# ---- decide --------------------------------------------------------------------------
# A crossed threshold becomes a pending file "<kind> <key> <count> <limit> <epoch>";
# done/<kind>-<key> remembers that it was raised, so it is raised once per window.
new=()
check() {  # scope key count limit percent exhausted
  local scope=$1 key=$2 n=$3 lim=$4 pc=$5 ex=$6 level=""
  [ "$lim" -gt 0 ] || return 0
  if [ "$n" -ge "$lim" ] || [ "$ex" -gt 0 ]; then level=full
  elif [ "$n" -ge "$(warn_at "$lim" "$pc")" ]; then level=warn
  else return 0; fi
  if [ "$level" = full ] && [ ! -e "$state/done/$scope-full-$key" ]; then
    new+=("$scope-full $key $(( n > lim ? n : (ex > 0 ? lim : n) )) $lim")
  elif [ ! -e "$state/done/$scope-warn-$key" ] && [ ! -e "$state/done/$scope-full-$key" ]; then
    new+=("$scope-warn $key $n $lim")
  fi
}
check daily "$day_key" "$daily" "$EMAIL_QUOTA_DAILY_LIMIT" "$EMAIL_QUOTA_DAILY_WARN_PERCENT" "$daily_ex"
check monthly "$month_key" "$monthly" "$EMAIL_QUOTA_MONTHLY_LIMIT" "$EMAIL_QUOTA_MONTHLY_WARN_PERCENT" "$monthly_ex"

if [ "$mode" = dry ]; then
  echo "dry run at $(stamp) - nothing is sent or written"
  echo "  day   $day_key (UTC): $daily sent (notifications $daily_db + this script $daily_own), limit $EMAIL_QUOTA_DAILY_LIMIT, warn at $(warn_at "$EMAIL_QUOTA_DAILY_LIMIT" "$EMAIL_QUOTA_DAILY_WARN_PERCENT"), Resend quota errors $daily_ex"
  echo "  month since $month_key (UTC): $monthly sent (notifications $monthly_db + this script $monthly_own), limit $EMAIL_QUOTA_MONTHLY_LIMIT, warn at $(warn_at "$EMAIL_QUOTA_MONTHLY_LIMIT" "$EMAIL_QUOTA_MONTHLY_WARN_PERCENT"), Resend quota errors $monthly_ex"
  [ -n "$hdr_note" ] && echo "  $hdr_note"
  echo "  backend e-mails Resend refused today with HTTP 429: $refused"
  echo "  recipient: ${EMAIL_QUOTA_ALERT_TO:-<none set: journal and log only>}"
  todo=("${new[@]}")
  if [ -d "$state/pending" ]; then
    for f in "$state"/pending/*; do [ -e "$f" ] && todo+=("$(cut -d' ' -f1-4 "$f") (pending from an earlier run)"); done
  fi
  if [ ${#todo[@]} -eq 0 ]; then echo "  would send: nothing"; exit 0; fi
  for item in "${todo[@]}"; do
    read -r kind key n lim _ <<<"$item"
    compose "$kind" "$key" "$n" "$lim"
    echo "  would send: $item"
    echo "  ---- Subject: $SUBJECT"
    printf '%s\n' "$TEXT" | sed 's/^/  | /'
    # EMAIL_QUOTA_HTML_OUT=<file>: also write the HTML part, to look at it in a browser.
    if [ -n "${EMAIL_QUOTA_HTML_OUT:-}" ]; then printf '%s' "$HTML" > "$EMAIL_QUOTA_HTML_OUT"; fi
  done
  exit 0
fi

if [ "$refused" -gt 0 ] && [ ! -e "$state/done/refused-$day_key" ]; then
  touch "$state/done/refused-$day_key"
  log "Resend refused $refused backend e-mails today with HTTP 429 (quota or rate limit)"
  journal warning "AF-037: Resend refused $refused backend e-mails on $day_key with HTTP 429 (quota or rate limit)"
fi

for item in ${new[@]+"${new[@]}"}; do
  read -r kind key n lim <<<"$item"
  scope=${kind%%-*}
  touch "$state/done/$kind-$key"
  [ "${kind#*-}" = full ] && touch "$state/done/$scope-warn-$key"
  log "threshold crossed: $kind $key ($n of $lim)"
  journal warning "AF-037: $kind $key: $n of $lim e-mails (Resend plan $EMAIL_QUOTA_PLAN)"
  if [ -n "$EMAIL_QUOTA_ALERT_TO" ]; then
    echo "$kind $key $n $lim $now" > "$state/pending/$kind-$key"
  else
    log "no EMAIL_QUOTA_ALERT_TO in $EMAIL_QUOTA_CONFIG: logged only"
  fi
done

# Send what is pending, oldest first; give up on a warning after 7 days.
for f in $(ls -1tr "$state/pending" 2>/dev/null); do
  read -r kind key n lim created < "$state/pending/$f"
  if [ $(( now - created )) -gt 604800 ]; then
    log "dropping $f: not delivered for 7 days"; journal err "AF-037: dropped undelivered e-mail warning $f"
    rm -f "$state/pending/$f"; continue
  fi
  [ -n "$EMAIL_QUOTA_ALERT_TO" ] || continue
  compose "$kind" "$key" "$n" "$lim"
  if send "$kind" "$key"; then rm -f "$state/pending/$f"; fi
done
exit 0
