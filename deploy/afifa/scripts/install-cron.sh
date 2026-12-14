#!/usr/bin/env bash
# Scheduled jobs:
#   daily database backup at 01:30 server time
#   AF-037: e-mail quota check every 15 minutes (the script works in UTC itself)
# Safe to run again: it rewrites the same files. deploy.sh config runs it.
set -euo pipefail
APP_DIR="${APP_DIR:-/opt/afifa}"
cat > /etc/cron.d/afifa-backup <<CRON
30 1 * * * root $APP_DIR/scripts/backup.sh >> /var/log/afifa-backup.log 2>&1
CRON
cat > /etc/cron.d/afifa-email-quota <<CRON
*/15 * * * * root $APP_DIR/scripts/email-quota.sh >> /var/log/afifa-email-quota.log 2>&1
CRON
chmod 644 /etc/cron.d/afifa-backup /etc/cron.d/afifa-email-quota
echo "installed /etc/cron.d/afifa-backup and /etc/cron.d/afifa-email-quota"
