#!/usr/bin/env bash
# Prepares a fresh Ubuntu/Debian server to run Afifa.
# Idempotent: safe to run again. Run as root.
#
#   ssh <host> 'bash -s' < deploy/afifa/bootstrap-server.sh
#
# What it does:
#   1. Installs Docker Engine + compose plugin, with log rotation
#   2. Locks SSH to key-only login (only if root already has an authorized key)
#   3. Enables UFW with the ports Afifa needs
#   4. Raises UDP buffer sizes for WebRTC/QUIC
#   5. Adds a 2 GB swap file if the host has no swap
#   6. Turns on automatic security updates
#   7. Creates /opt/afifa
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

APP_DIR="${APP_DIR:-/opt/afifa}"
RTC_UDP_START="${RTC_UDP_START:-50000}"
RTC_UDP_END="${RTC_UDP_END:-60000}"
RTC_TCP_PORT="${RTC_TCP_PORT:-7881}"

log() { printf '\n==> %s\n' "$*"; }

[ "$(id -u)" -eq 0 ] || { echo "run as root" >&2; exit 1; }

log "Packages"
apt-get update -qq
apt-get install -y -qq ca-certificates curl gnupg ufw unattended-upgrades jq >/dev/null

log "Docker"
if ! command -v docker >/dev/null 2>&1; then
  curl -fsSL https://get.docker.com | sh >/dev/null
fi
mkdir -p /etc/docker
if [ ! -f /etc/docker/daemon.json ]; then
  cat > /etc/docker/daemon.json <<'JSON'
{
  "log-driver": "json-file",
  "log-opts": { "max-size": "20m", "max-file": "5" }
}
JSON
  systemctl restart docker
fi
systemctl enable -q docker
docker --version
docker compose version

log "SSH: key-only login"
if [ -s /root/.ssh/authorized_keys ]; then
  cat > /etc/ssh/sshd_config.d/00-afifa-hardening.conf <<'CONF'
# Managed by deploy/afifa/bootstrap-server.sh
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
PubkeyAuthentication yes
CONF
  sshd -t
  systemctl reload ssh 2>/dev/null || systemctl reload sshd
  sshd -T | grep -E '^(permitrootlogin|passwordauthentication|kbdinteractiveauthentication|pubkeyauthentication) '
else
  echo "SKIPPED: root has no authorized_keys; refusing to disable password login."
fi

log "Firewall"
ufw default deny incoming >/dev/null
ufw default allow outgoing >/dev/null
ufw allow 22/tcp comment 'ssh' >/dev/null
ufw allow 80/tcp comment 'http (acme + redirect)' >/dev/null
ufw allow 443/tcp comment 'https' >/dev/null
ufw allow 443/udp comment 'http3' >/dev/null
ufw allow "${RTC_TCP_PORT}/tcp" comment 'livekit rtc tcp fallback' >/dev/null
ufw allow "${RTC_UDP_START}:${RTC_UDP_END}/udp" comment 'livekit rtc media' >/dev/null
ufw --force enable >/dev/null
ufw status verbose | sed -n '1,25p'

log "Kernel network buffers"
cat > /etc/sysctl.d/60-afifa-rtc.conf <<'CONF'
# Larger UDP buffers for WebRTC media (LiveKit) and HTTP/3 (Caddy)
net.core.rmem_max = 7500000
net.core.wmem_max = 7500000
CONF
sysctl -q --system
sysctl net.core.rmem_max net.core.wmem_max

log "Swap"
if [ -z "$(swapon --noheadings --show)" ]; then
  fallocate -l 2G /swapfile && chmod 600 /swapfile && mkswap -q /swapfile && swapon /swapfile
  grep -q '^/swapfile ' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
  echo 'vm.swappiness = 10' > /etc/sysctl.d/60-afifa-swap.conf && sysctl -q --system
fi
swapon --show

log "Automatic security updates"
cat > /etc/apt/apt.conf.d/20auto-upgrades <<'CONF'
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
CONF

log "App directory"
mkdir -p "$APP_DIR"/{frontend-dist,data/recordings,backups,images}
chmod 700 "$APP_DIR/backups"
ls -la "$APP_DIR"

log "Done"
