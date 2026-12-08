#!/usr/bin/env bash
# Daily database backup at 01:30 server time.
set -euo pipefail
APP_DIR="${APP_DIR:-/opt/afifa}"
cat > /etc/cron.d/afifa-backup <<CRON
30 1 * * * root $APP_DIR/scripts/backup.sh >> /var/log/afifa-backup.log 2>&1
CRON
chmod 644 /etc/cron.d/afifa-backup
echo "installed /etc/cron.d/afifa-backup"
