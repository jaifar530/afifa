#!/usr/bin/env bash
# Enable and start Grafana Alloy once /etc/default/alloy holds real
# Grafana Cloud values. Safe to re-run (it restarts Alloy with the new values).
set -euo pipefail

ENV_FILE=/etc/default/alloy
CONFIG=/etc/alloy/config.alloy
REQUIRED=(GCLOUD_HOSTED_METRICS_URL GCLOUD_HOSTED_METRICS_ID GCLOUD_HOSTED_LOGS_URL GCLOUD_HOSTED_LOGS_ID GCLOUD_RW_API_KEY)

[ "$(id -u)" -eq 0 ] || { echo "Run as root." >&2; exit 1; }
[ -f "$ENV_FILE" ] || { echo "$ENV_FILE not found." >&2; exit 1; }

# The file holds a token: keep it private.
chown root:root "$ENV_FILE"
chmod 600 "$ENV_FILE"

fail=0
for var in "${REQUIRED[@]}"; do
  # Last uncommented assignment wins, as with systemd.
  line=$(grep -E "^[[:space:]]*${var}=" "$ENV_FILE" | tail -n 1 || true)
  value=${line#*=}
  value=${value%\"}; value=${value#\"}
  value=${value%\'}; value=${value#\'}
  if [ -z "$line" ]; then
    echo "MISSING      $var is not set in $ENV_FILE" >&2; fail=1
  elif [ -z "$value" ]; then
    echo "EMPTY        $var has no value" >&2; fail=1
  elif printf '%s' "$value" | grep -qiE 'REPLACE_ME|CHANGE_ME|<[^>]*>|^x+$'; then
    echo "PLACEHOLDER  $var still holds a placeholder" >&2; fail=1
  elif [[ "$var" == *_URL && "$value" != https://* ]]; then
    echo "BAD URL      $var must start with https://" >&2; fail=1
  fi
done
if [ "$fail" -ne 0 ]; then
  echo "Edit $ENV_FILE and run this script again. Alloy was not started." >&2
  exit 1
fi

echo "== Validating $CONFIG"
alloy validate "$CONFIG"

echo "== Enabling and (re)starting alloy.service"
systemctl daemon-reload
systemctl enable alloy.service
systemctl restart alloy.service
sleep 8

echo "== Status"
systemctl --no-pager --lines=0 status alloy.service || true

echo "== Last log lines"
journalctl -u alloy.service --no-pager -n 30 || true

if ! systemctl is-active --quiet alloy.service; then
  echo "alloy.service is NOT running - see the log lines above." >&2
  exit 1
fi
echo "== alloy.service is running. Lines with level=error or level=warn above (401/403 = wrong ID or token) need attention."
