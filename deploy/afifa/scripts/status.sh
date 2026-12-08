#!/usr/bin/env bash
# One-screen health check.
APP_DIR="${APP_DIR:-/opt/afifa}"; cd "$APP_DIR"
set -a; . ./.env; set +a
docker compose ps --format 'table {{.Name}}\t{{.Status}}'
printf 'backend /health : '; curl -s -m 5 -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3400/health
printf 'site            : '; curl -s -m 10 -o /dev/null -w '%{http_code}\n' "https://$APP_DOMAIN/"
printf 'api via site    : '; curl -s -m 10 -o /dev/null -w '%{http_code}\n' "https://$APP_DOMAIN/health"
printf 'livekit signal  : '; curl -s -m 10 -o /dev/null -w '%{http_code}\n' "https://$RTC_DOMAIN/"
printf 'livekit rooms   : '; curl -s -m 5 http://127.0.0.1:6789/metrics | awk '/^livekit_room_total/{r=$2} /^livekit_participant_total/{p=$2} END{print (r==""?0:r)" rooms, "(p==""?0:p)" participants"}'
printf 'last backup     : '; ls -1t backups/db-*.sql.gz 2>/dev/null | head -1 || echo none
free -h | awk 'NR==2{print "memory          : "$3" used of "$2}'
df -h / | awk 'NR==2{print "disk            : "$3" used of "$2" ("$5")"}'
