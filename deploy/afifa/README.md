# Afifa deployment

Everything needed to run Afifa on a server, kept host-neutral so the same steps work on
Time4VPS, AWS, DigitalOcean or any Ubuntu/Debian machine with a public IP.

## Layout

| File | Purpose |
|------|---------|
| `bootstrap-server.sh` | Prepares a fresh server: Docker, key-only SSH, firewall, UDP buffers, swap, auto-updates |
| `docker-compose.yml` | The stack: `afifa-db` (Postgres 16), `afifa-backend`, `afifa-livekit`, `afifa-web` (Caddy) |
| `Caddyfile` | TLS (automatic), static frontend, proxy to backend and LiveKit |
| `livekit.yaml` | LiveKit settings (no secrets) |
| `.env.example` | Template for `/opt/afifa/.env` |
| `deploy.sh` | Build on your machine and ship to a server |
| `scripts/backup.sh` | Database dump, 14 days kept (daily cron) |
| `scripts/make-bundle.sh` | One file with database, settings, frontend, recordings and backend image |
| `scripts/restore-bundle.sh` | Restores that file on another server |
| `scripts/status.sh` | One-screen health check |
| `monitoring/` | Grafana Alloy config (metrics and logs to Grafana Cloud) |

On the server everything lives in `/opt/afifa`. State is in three places only:
the `afifa_afifa-pgdata` volume (database), `/opt/afifa/data` (recordings) and `/opt/afifa/.env` (secrets).

## Ports

| Port | Use |
|------|-----|
| 80, 443/tcp, 443/udp | Web (Caddy) |
| 7881/tcp | LiveKit media fallback over TCP |
| 50000-60000/udp | LiveKit media |
| 22/tcp | SSH (key only) |

On a cloud provider, open the same ports in the security group or cloud firewall.

## Move to another server

1. **Prepare the new host**
   `ssh <new> 'bash -s' < deploy/afifa/bootstrap-server.sh`
2. **Pack the current one**
   `ssh <old> /opt/afifa/scripts/make-bundle.sh`
3. **Copy the bundle across** (through your machine)
   `ssh <old> 'cat /opt/afifa/backups/afifa-bundle-<date>.tar.gz' | ssh <new> 'cat > /root/afifa-bundle.tar.gz'`
4. **Restore**
   `ssh <new> 'tar -xzf /root/afifa-bundle.tar.gz -C /root scripts/restore-bundle.sh && /root/scripts/restore-bundle.sh /root/afifa-bundle.tar.gz'`
5. **Point DNS** for the app domain, `www` and the `rtc` domain at the new IP.
   Caddy obtains certificates by itself within a minute of DNS resolving.
6. **Check**: `ssh <new> /opt/afifa/scripts/status.sh`
7. **Monitoring**: `ssh <new> /opt/afifa/monitoring/install-alloy.sh`. The Grafana Cloud
   credentials travel in the bundle, so it starts reporting straight away. Details in `monitoring/README.md`.

Lower the DNS TTL a day before a planned move so the switch is quick. Users in a live
session at the moment of the switch are disconnected; do it outside teaching hours.

If the domain itself changes, edit `APP_DOMAIN`, `RTC_DOMAIN` and the URL values in
`/opt/afifa/.env` before step 5, then `docker compose up -d`.

## Day to day

```bash
ssh afifa /opt/afifa/scripts/status.sh
ssh afifa 'cd /opt/afifa && docker compose logs --tail 100 afifa-backend'
deploy/afifa/deploy.sh afifa config       # after editing compose / Caddyfile / livekit.yaml / scripts / monitoring
AFIFA_ALLOW_APP_DEPLOY=yes deploy/afifa/deploy.sh afifa frontend   # publish a frontend change
AFIFA_ALLOW_APP_DEPLOY=yes deploy/afifa/deploy.sh afifa backend    # publish a backend change (backup first, rolls back if unhealthy)
```

`frontend` and `backend` replace the running application with a build of this source tree, so
they refuse to run without `AFIFA_ALLOW_APP_DEPLOY=yes`. Only use them once the server is meant
to run exactly what is in this repository.

## Capacity notes

Live audio is CPU-bound in LiveKit. On 3 vCPU / 8 GB, plan for roughly 300 to 500 people
in live sessions at once (audio only). Measure before promising a number:
`lk load-test --url wss://<rtc-domain> --api-key ... --api-secret ... --room load --audio-publishers 2 --subscribers 300`
