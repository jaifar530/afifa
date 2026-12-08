#!/usr/bin/env bash
# Installs Grafana Alloy on a server prepared with bootstrap-server.sh and wires it
# to the files in /opt/afifa/monitoring. Idempotent. Run as root, on the server:
#
#   /opt/afifa/monitoring/install-alloy.sh
#
# It leaves the service stopped until /etc/default/alloy holds real Grafana Cloud
# values; then run /opt/afifa/monitoring/enable-alloy.sh.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
here="$(cd "$(dirname "$0")" && pwd)"
[ "$(id -u)" -eq 0 ] || { echo "run as root" >&2; exit 1; }

echo "==> Grafana apt repository"
mkdir -p /etc/apt/keyrings
if [ ! -s /etc/apt/keyrings/grafana.gpg ]; then
  curl -fsSL https://apt.grafana.com/gpg.key | gpg --dearmor -o /etc/apt/keyrings/grafana.gpg
fi
echo "deb [signed-by=/etc/apt/keyrings/grafana.gpg] https://apt.grafana.com stable main" > /etc/apt/sources.list.d/grafana.list

echo "==> alloy package"
if ! command -v alloy >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq alloy >/dev/null
fi
alloy --version | head -1

echo "==> config"
install -m 644 "$here/config.alloy" /etc/alloy/config.alloy

echo "==> run as root (needs the Docker socket, cgroups and the journal)"
mkdir -p /etc/systemd/system/alloy.service.d
cat > /etc/systemd/system/alloy.service.d/10-run-as-root.conf <<'CONF'
# Alloy needs the Docker socket, cgroups (cAdvisor) and the journal.
[Service]
User=root
CONF
systemctl daemon-reload

echo "==> credentials file"
if [ -f "$here/alloy.env" ]; then
  # Restored from a migration bundle: reuse the existing Grafana Cloud values.
  install -m 600 -o root -g root "$here/alloy.env" /etc/default/alloy
  echo "restored /etc/default/alloy from the bundle"
  "$here/enable-alloy.sh"
elif ! grep -q '^GCLOUD_RW_API_KEY=' /etc/default/alloy 2>/dev/null; then
  install -m 600 -o root -g root "$here/alloy.env.example" /etc/default/alloy
  echo "Fill in the REPLACE_ME values in /etc/default/alloy, then run $here/enable-alloy.sh"
else
  chmod 600 /etc/default/alloy
  echo "/etc/default/alloy already has Grafana Cloud settings; run $here/enable-alloy.sh to (re)start"
fi
