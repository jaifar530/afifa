#!/usr/bin/env bash
# AF-037: offline tests for scripts/email-quota.sh. Fake counts and a fake
# Resend answer (EMAIL_QUOTA_FAKE_SEND): nothing is sent, no database is read,
# the state lives in a temporary folder. Needs bash and GNU date (Git Bash works).
#   deploy/afifa/tests/email-quota.sh
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
script="$here/../scripts/email-quota.sh"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
cfg="$tmp/email-quota.env"
echo 'EMAIL_QUOTA_ALERT_TO=owner@example.invalid' > "$cfg"
pass=0; fail=0
ok()  { pass=$((pass + 1)); echo "ok   - $1"; }
bad() { fail=$((fail + 1)); echo "FAIL - $1"; [ -n "${2:-}" ] && printf '%s\n' "$2" | sed 's/^/       /'; }

# q <state-name> <env...> -- <args>: run the script with a state folder of its own
q() {
  local st="$tmp/state-$1"; shift
  local envs=()
  while [ $# -gt 0 ] && [ "$1" != -- ]; do envs+=("$1"); shift; done
  shift
  env APP_DIR="$tmp/app" EMAIL_QUOTA_CONFIG="$cfg" EMAIL_QUOTA_STATE_DIR="$st" \
      EMAIL_QUOTA_NOW="${NOW:-2026-12-14T10:00:00Z}" "${envs[@]}" bash "$script" "$@" 2>&1
}
has()  { if printf '%s' "$2" | grep -qF -- "$3"; then ok "$1"; else bad "$1 (expected: $3)" "$2"; fi; }
hasnt(){ if printf '%s' "$2" | grep -qF -- "$3"; then bad "$1 (did not expect: $3)" "$2"; else ok "$1"; fi; }

echo "# dry runs with fake counts: below, at and above each threshold"
for c in "79 nothing" "80 daily-warn" "81 daily-warn" "99 daily-warn" "100 daily-full" "130 daily-full"; do
  set -- $c
  out=$(q dry EMAIL_QUOTA_FAKE_DAILY="$1" EMAIL_QUOTA_FAKE_MONTHLY=10 -- --dry-run)
  if [ "$2" = nothing ]; then has "day $1 of 100: nothing" "$out" "would send: nothing"
  else has "day $1 of 100: $2" "$out" "would send: $2 2026-12-14 $1 100"; fi
done
out=$(q dry EMAIL_QUOTA_FAKE_DAILY=100 -- --dry-run)
hasnt "day 100: only the stronger e-mail, not the 80% one too" "$out" "would send: daily-warn"
for c in "2399 nothing" "2400 monthly-warn" "2401 monthly-warn" "3000 monthly-full" "3500 monthly-full"; do
  set -- $c
  out=$(q dry EMAIL_QUOTA_FAKE_DAILY=5 EMAIL_QUOTA_FAKE_MONTHLY="$1" -- --dry-run)
  if [ "$2" = nothing ]; then has "month $1 of 3000: nothing" "$out" "would send: nothing"
  else has "month $1 of 3000: $2" "$out" "would send: $2 2026-12-01 $1 3000"; fi
done
out=$(q dry EMAIL_QUOTA_FAKE_DAILY=85 EMAIL_QUOTA_FAKE_MONTHLY=2500 -- --dry-run)
has "day and month both over 80%: two warnings (day)" "$out" "would send: daily-warn"
has "day and month both over 80%: two warnings (month)" "$out" "would send: monthly-warn"
out=$(q dry EMAIL_QUOTA_FAKE_DAILY=40 EMAIL_QUOTA_FAKE_EXHAUSTED=daily -- --dry-run)
has "Resend said daily_quota_exceeded at a count of 40: limit reached" "$out" "would send: daily-full 2026-12-14 100 100"

echo "# the message"
out=$(q dry EMAIL_QUOTA_FAKE_DAILY=82 -- --dry-run)
has "subject in Arabic and English" "$out" "Subject: تنبيه عفيفة: 82 من 100 رسالة بريد اليوم | Afifa: 82 of 100 e-mails used today"
has "Arabic body gives the count and the limit" "$out" "82 رسالة بريد إلكتروني، والحد اليومي في خطة Resend Free هو 100 رسالة، أي 82% من الحد"
has "advice with the price read on 2026-12-14" "$out" "Pro at \$20 a month: 50,000 e-mails a month, no daily limit."
has "Arabic advice" "$out" "Pro بـ 20 دولارًا في الشهر"
has "tells that the warning itself costs one e-mail" "$out" "This message itself counts as one e-mail against the limit."
has "recipient from the settings file" "$out" "recipient: owner@example.invalid"
out=$(q dry EMAIL_QUOTA_FAKE_DAILY=100 -- --dry-run)
has "100% message is the urgent one" "$out" "URGENT: Afifa reached the daily e-mail limit (100 of 100)"
out=$(q dry EMAIL_QUOTA_FAKE_MONTHLY=3000 -- --dry-run)
has "monthly 100% names the next month" "$out" "until the next month starts"
out=$(q dry EMAIL_QUOTA_FAKE_MONTHLY=2400 -- --dry-run)
has "monthly warning names the reset day" "$out" "until the next month starts (2027-01-01)"
out=$(q dry EMAIL_QUOTA_FAKE_DAILY=82 EMAIL_QUOTA_ADVICE_EN="Move to Scale." -- --dry-run)
has "advice can be replaced by a setting" "$out" "Move to Scale."

echo "# fake counts can never send"
out=$(q guard EMAIL_QUOTA_FAKE_DAILY=95 --)
has "fake counts without FAKE_SEND fall back to a dry run" "$out" "dry run at"
[ ! -e "$tmp/state-guard" ] && ok "dry run wrote no state" || bad "dry run wrote state"

echo "# one e-mail per threshold per day"
out=$(q seq EMAIL_QUOTA_FAKE_DAILY=85 EMAIL_QUOTA_FAKE_SEND=200 --)
has "85: warning sent" "$out" "sent daily-warn 2026-12-14"
out=$(q seq EMAIL_QUOTA_FAKE_DAILY=90 EMAIL_QUOTA_FAKE_SEND=200 --)
[ -z "$out" ] && ok "90 later the same day: already warned, nothing sent, nothing printed" || bad "90: expected silence" "$out"
out=$(q seq EMAIL_QUOTA_FAKE_DAILY=100 EMAIL_QUOTA_FAKE_SEND=200 --)
has "100: the stronger e-mail goes" "$out" "sent daily-full 2026-12-14"
out=$(q seq EMAIL_QUOTA_FAKE_DAILY=104 EMAIL_QUOTA_FAKE_SEND=200 --)
[ -z "$out" ] && ok "104: already warned at 100%, nothing sent" || bad "104: expected silence" "$out"
out=$(q seq EMAIL_QUOTA_FAKE_DAILY=104 -- --dry-run)
has "dry run after both warnings: nothing to send" "$out" "would send: nothing"
out=$(NOW=2026-12-15T00:10:00Z q seq EMAIL_QUOTA_FAKE_DAILY=81 EMAIL_QUOTA_FAKE_SEND=200 --)
has "next UTC day at 81: warns again" "$out" "sent daily-warn 2026-12-15"
n=$(grep -c ' 200 ' "$tmp/state-seq/sent.log")
[ "$n" = 3 ] && ok "sent.log holds exactly the 3 e-mails sent" || bad "sent.log has $n e-mails, expected 3" "$(cat "$tmp/state-seq/sent.log")"
out=$(q seq EMAIL_QUOTA_FAKE_MONTHLY=2450 EMAIL_QUOTA_FAKE_SEND=200 --)
has "month at 2450: monthly warning" "$out" "sent monthly-warn 2026-12-01"
out=$(NOW=2026-12-20T10:00:00Z q seq EMAIL_QUOTA_FAKE_MONTHLY=2600 EMAIL_QUOTA_FAKE_SEND=200 --)
[ -z "$out" ] && ok "later in the month at 2600: already warned" || bad "2600: expected silence" "$out"
out=$(NOW=2027-01-02T10:00:00Z q seq EMAIL_QUOTA_FAKE_MONTHLY=2500 EMAIL_QUOTA_FAKE_SEND=200 --)
has "next month at 2500: warns again" "$out" "sent monthly-warn 2027-01-01"

echo "# the limit is already used up: Resend refuses the warning (429)"
out=$(NOW=2026-12-14T21:00:00Z q full EMAIL_QUOTA_FAKE_DAILY=100 EMAIL_QUOTA_FAKE_SEND=429 --)
has "429: logged as not delivered" "$out" "Resend refused daily-full 2026-12-14: HTTP 429"
[ -e "$tmp/state-full/pending/daily-full-2026-12-14" ] && ok "429: kept in pending/" || bad "429: not kept"
out=$(NOW=2026-12-14T21:00:00Z q full EMAIL_QUOTA_FAKE_DAILY=100 -- --status)
has "status shows the undelivered warning" "$out" "NOT DELIVERED: daily-full-2026-12-14"
has "status shows the limit reached" "$out" "DAILY LIMIT REACHED"
out=$(NOW=2026-12-14T21:15:00Z q full EMAIL_QUOTA_FAKE_DAILY=101 EMAIL_QUOTA_FAKE_SEND=429 --)
has "next run: tried again" "$out" "Resend refused daily-full 2026-12-14"
hasnt "next run: no second threshold e-mail queued" "$out" "threshold crossed"
out=$(NOW=2026-12-15T00:15:00Z q full EMAIL_QUOTA_FAKE_DAILY=1 EMAIL_QUOTA_FAKE_SEND=200 --)
has "after midnight UTC: the held warning goes out, still naming its day" "$out" "sent daily-full 2026-12-14"
[ ! -e "$tmp/state-full/pending/daily-full-2026-12-14" ] && ok "delivered: removed from pending/" || bad "still pending"
out=$(NOW=2026-12-14T21:00:00Z q old EMAIL_QUOTA_FAKE_DAILY=100 EMAIL_QUOTA_FAKE_SEND=429 --)
out=$(NOW=2026-12-22T21:00:00Z q old EMAIL_QUOTA_FAKE_DAILY=1 EMAIL_QUOTA_FAKE_SEND=429 --)
has "undelivered for more than 7 days: dropped" "$out" "dropping daily-full-2026-12-14"

echo "# Resend's own count (quota headers of this script's last send)"
mkdir -p "$tmp/state-hdr"
# Resend reports the count before the e-mail it took: 78 + that e-mail = 79.
echo "$(date -u -d 2026-12-14T09:00:00Z +%s) 2026-12-14T09:00:00Z test 2026-12-14 200 78 2398" > "$tmp/state-hdr/sent.log"
out=$(q hdr EMAIL_QUOTA_FAKE_DAILY=5 EMAIL_QUOTA_FAKE_MONTHLY=5 -- --dry-run)
has "header day 78 (+1): 79, below the warning" "$out" "would send: nothing"
has "header shown" "$out" "Resend said at 2026-12-14 09:00 UTC, plus 0 sent since: day 79, month 2399"
echo "$(date -u -d 2026-12-14T09:30:00Z +%s) 2026-12-14T09:30:00Z test 2026-12-14 200 79 2399" >> "$tmp/state-hdr/sent.log"
out=$(q hdr EMAIL_QUOTA_FAKE_DAILY=5 EMAIL_QUOTA_FAKE_MONTHLY=5 -- --dry-run)
has "header day 79 (+1) beats a lower table count: day warning" "$out" "would send: daily-warn 2026-12-14 80 100"
has "header month 2399 (+1): month warning" "$out" "would send: monthly-warn 2026-12-01 2400 3000"
out=$(NOW=2026-12-15T09:00:00Z q hdr EMAIL_QUOTA_FAKE_DAILY=5 EMAIL_QUOTA_FAKE_MONTHLY=5 -- --dry-run)
hasnt "yesterday's header does not count for today" "$out" "would send: daily-warn"
has "but still counts for the month" "$out" "would send: monthly-warn 2026-12-01 2400 3000"
out=$(q hdr EMAIL_QUOTA_FAKE_DAILY=5 -- --status)
has "status shows Resend's count on its own line" "$out" "resend's count  : at 2026-12-14 09:30 UTC, plus 0 sent since: day 80, month 2400"

echo "# backend e-mails Resend refused with HTTP 429 (resend-rs keeps no quota name)"
out=$(q ref EMAIL_QUOTA_FAKE_DAILY=30 EMAIL_QUOTA_FAKE_REFUSED=4 -- --dry-run)
has "dry run shows the refusals" "$out" "refused today with HTTP 429: 4"
has "refusals alone send no e-mail" "$out" "would send: nothing"
out=$(q ref EMAIL_QUOTA_FAKE_DAILY=30 EMAIL_QUOTA_FAKE_REFUSED=4 -- --status)
has "status shows the refusals" "$out" "Resend refused 4 backend e-mails today with HTTP 429"
out=$(q ref EMAIL_QUOTA_FAKE_DAILY=30 EMAIL_QUOTA_FAKE_REFUSED=4 EMAIL_QUOTA_FAKE_SEND=200 --)
has "run: logged once" "$out" "Resend refused 4 backend e-mails today"
hasnt "run: no e-mail" "$out" "sent "
out=$(q ref EMAIL_QUOTA_FAKE_DAILY=30 EMAIL_QUOTA_FAKE_REFUSED=6 EMAIL_QUOTA_FAKE_SEND=200 --)
[ -z "$out" ] && ok "run again the same day: not logged twice" || bad "logged twice" "$out"

echo "# settings"
out=$(q set EMAIL_QUOTA_FAKE_DAILY=500 EMAIL_QUOTA_DAILY_LIMIT=0 EMAIL_QUOTA_MONTHLY_LIMIT=50000 -- --dry-run)
has "paid plan (daily limit 0): no daily warning at 500" "$out" "would send: nothing"
out=$(q set EMAIL_QUOTA_FAKE_DAILY=60 EMAIL_QUOTA_DAILY_WARN_PERCENT=60 -- --dry-run)
has "warn percent is a setting" "$out" "would send: daily-warn 2026-12-14 60 100"
out=$(q set EMAIL_QUOTA_FAKE_MONTHLY=100 EMAIL_QUOTA_MONTH_START_DAY=15 -- --dry-run)
has "month start day 15, on 14 December: month began 15 November" "$out" "month since 2026-11-15"
out=$(NOW=2026-01-10T00:00:00Z q set EMAIL_QUOTA_FAKE_MONTHLY=100 EMAIL_QUOTA_MONTH_START_DAY=20 -- --dry-run)
has "month start day 20 across a year end" "$out" "month since 2025-12-20"
out=$(NOW=2026-12-14T23:59:59Z q set EMAIL_QUOTA_FAKE_DAILY=1 -- --dry-run)
has "23:59:59 UTC is still the same UTC day" "$out" "day   2026-12-14 (UTC)"
out=$(TZ=Pacific/Kiritimati NOW=2026-12-14T23:00:00Z q set EMAIL_QUOTA_FAKE_DAILY=1 -- --dry-run)
has "the machine's time zone does not move the day" "$out" "day   2026-12-14 (UTC)"
out=$(q set EMAIL_QUOTA_FAKE_DAILY=1 EMAIL_QUOTA_DAILY_LIMIT=abc -- --dry-run)
has "a bad number is refused" "$out" "must be a whole number"
echo 'EMAIL_QUOTA_ALERT_TO=' > "$tmp/empty.env"
out=$(EMAIL_QUOTA_CONFIG="$tmp/empty.env" q none EMAIL_QUOTA_CONFIG="$tmp/empty.env" EMAIL_QUOTA_FAKE_DAILY=90 EMAIL_QUOTA_FAKE_SEND=200 --)
has "no recipient: logged only" "$out" "logged only"
[ ! -e "$tmp/state-none/sent.log" ] && ok "no recipient: nothing sent" || bad "no recipient: something was sent"
out=$(q st EMAIL_QUOTA_FAKE_DAILY=12 EMAIL_QUOTA_FAKE_MONTHLY=340 -- --status)
has "status line" "$out" "emails sent     : today 12 / 100 (UTC day 2026-12-14), month 340 / 3000 (since 2026-12-01)"
has "status: no warnings" "$out" "email warnings  : none"

echo
echo "$pass passed, $fail failed"
[ "$fail" = 0 ]
