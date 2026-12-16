# Afifa deployment

Everything needed to run Afifa on a server, kept host-neutral so the same steps work on
Time4VPS, AWS, DigitalOcean or any Ubuntu/Debian machine with a public IP.

## Layout

| File | Purpose |
|------|---------|
| `bootstrap-server.sh` | Prepares a fresh server: Docker, key-only SSH, firewall, UDP buffers, swap, auto-updates |
| `docker-compose.yml` | The stack: `afifa-db` (Postgres 16), `afifa-backend`, `afifa-livekit`, `afifa-web` (Caddy); with the `recording` profile also `afifa-redis`, `afifa-garage`, `afifa-egress` |
| `Caddyfile` | TLS (automatic), static frontend, proxy to backend and LiveKit |
| `livekit.yaml` | LiveKit settings (no secrets) |
| `garage.toml` | Garage (S3 storage for recordings) settings (no secrets) |
| `.env.example` | Template for `/opt/afifa/.env` |
| `deploy.sh` | Build on your machine and ship to a server |
| `help-videos/prepare.sh` | Makes the web copies of the help videos (`.mp4` + `.vtt`) for `deploy.sh videos` |
| `scripts/backup.sh` | Database dump, 14 days kept (daily cron) |
| `scripts/make-bundle.sh` | One file with database, settings, frontend, recordings and backend image |
| `scripts/restore-bundle.sh` | Restores that file on another server |
| `scripts/status.sh` | One-screen health check |
| `scripts/recording-init.sh` | Recording keys into `.env`; `--after-start`: bucket quota and checks |
| `scripts/check-livekit-restart.sh` | Used by `deploy.sh config`: refuses a change that would recreate `afifa-livekit` |
| `scripts/email-quota.sh` | AF-037: e-mails the owner at 80% and 100% of the Resend daily/monthly limits (cron every 15 min); settings in the server-only `email-quota.env` (template `scripts/email-quota.env.example`); `--dry-run`, `--status`, `--test` |
| `scripts/install-cron.sh` | Writes the cron files (backup, e-mail quota); run by `deploy.sh config` and `restore-bundle.sh` |
| `monitoring/` | Grafana Alloy config (metrics and logs to Grafana Cloud) |

On the server everything lives in `/opt/afifa`. State is in three places only:
the `afifa_afifa-pgdata` volume (database), `/opt/afifa/data` (recordings: `data/garage` holds the
recordings bucket) and `/opt/afifa/.env` (secrets).

## Ports

| Port | Use |
|------|-----|
| 80, 443/tcp, 443/udp | Web (Caddy) |
| 7881/tcp | LiveKit media fallback over TCP |
| 50000-60000/udp | LiveKit media |
| 22/tcp | SSH (key only) |

On a cloud provider, open the same ports in the security group or cloud firewall.

With recording on, these are used on 127.0.0.1 only (never open them): 6379 (Redis),
3900 (Garage S3), 9091 (Egress health), 7979 (Egress templates).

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
deploy/afifa/deploy.sh afifa videos <web-dir>   # publish help videos (.mp4 + .vtt) to /opt/afifa/help-videos; restarts nothing
```

Help videos («فيديوهات الشرح», AF-042) are served by the backend from `/opt/afifa/help-videos`,
mounted read-only. Prepare them with `help-videos/prepare.sh <source-dir> <web-dir>` (web
re-encode and `.srt` to `.vtt`), then publish with `deploy.sh <host> videos <web-dir>`. The folder
is not in the bundle that `make-bundle.sh` writes: after moving to a new server, run the `videos`
step again against it.

`frontend` and `backend` replace the running application with a build of this source tree, so
they refuse to run without `AFIFA_ALLOW_APP_DEPLOY=yes`. Only use them once the server is meant
to run exactly what is in this repository.

## Recording (AF-007/008)

Teachers (and admins) can record a live session: one MP4 per recording (720p, 30 fps) with the
shared screen and every voice in the room (black picture while nobody shares), made by LiveKit Egress and stored in Garage, an S3 server in this stack
(`data/garage`). Plays and downloads go through short-lived signed links under
`https://<domain>/afifa-recordings/` (GET and HEAD only). Files are deleted after
`RECORDING_RETENTION_DAYS` (90) unless kept. The backend speaks plain S3 only: moving the bucket to
AWS S3, DigitalOcean Spaces, R2 or a storage VPS is `rclone sync` plus new `S3_*` values.

It is off by default and the three extra containers do not run. To turn it on, outside teaching
hours and with no session in progress (it recreates `afifa-livekit` once):

1. `ssh afifa 'bash -s' < deploy/afifa/scripts/recording-init.sh` adds the missing keys to `.env`
   (backup first; values never printed). Run from the clone: the first time, the script is not on
   the server yet.
2. `ssh afifa 'bash -s' -- --enable-stack < deploy/afifa/scripts/recording-init.sh` sets
   `COMPOSE_PROFILES=recording`, `COMPOSE_FILE=docker-compose.yml:docker-compose.recording.yml`
   (LiveKit's Redis link) and `LIVEKIT_REDIS_HOST=127.0.0.1:6379`. Check first that 6379,
   3900, 3901, 3903, 9091 and 7979 are free: `ss -ltn`.
3. `AFIFA_ALLOW_LIVEKIT_RESTART=yes deploy/afifa/deploy.sh afifa config` (pulls about 3.9 GB of
   images the first time, starts the three containers, recreates `afifa-livekit` **once**: steps 1
   and 2 come first so the new compose file and the new `.env` land in the same restart). While
   recording is off `afifa-livekit` is unchanged: its Redis keys are only in
   `docker-compose.recording.yml`, which `.env` adds through `COMPOSE_FILE` (AF-027).
4. `ssh afifa /opt/afifa/scripts/recording-init.sh --after-start` sets the 45 GiB bucket quota (above
   the backend's 40 GB limit, so a recording started near the limit can still be saved) and checks
   the bucket, the key, Redis, LiveKit's Redis link and Egress.
5. Deploy a backend with AF-007, then set `RECORDING_ENABLED=true` and restart only the backend
   (`docker compose up -d afifa-backend`). `/api/config` then reports `recording_enabled: true`.

`deploy.sh config` refuses any change that would recreate `afifa-livekit` (a compose or `.env`
change to that service) unless `AFIFA_ALLOW_LIVEKIT_RESTART=yes` is set; nothing on the server
changes when it refuses. `RECORDING_MODE=audio` records voices only (OGG), much lighter on CPU and
disk. `status.sh` shows the bucket size and the recordings in the database. `make-bundle.sh`
packs `data/garage` and `garage.toml`; it pauses Garage while packing and refuses while a
recording runs. There is no off-site copy of the bucket yet.

## Capacity notes

Live audio is CPU-bound in LiveKit. On 3 vCPU / 8 GB, plan for roughly 300 to 500 people
in live sessions at once (audio only). Measure before promising a number:
`lk load-test --url wss://<rtc-domain> --api-key ... --api-secret ... --room load --audio-publishers 2 --subscribers 300`
