# Monitoring

Grafana Alloy sends server, container, LiveKit and Caddy metrics plus logs to Grafana Cloud.

| File | Purpose |
|------|---------|
| `config.alloy` | What is collected. Installed at `/etc/alloy/config.alloy`. No secrets. |
| `alloy.env.example` | Template for `/etc/default/alloy`, which holds the Grafana Cloud endpoints and token |
| `install-alloy.sh` | Installs Alloy on a server and wires it to these files |
| `enable-alloy.sh` | Checks the credentials file, then enables and starts the service |

## Set up on a server

```bash
/opt/afifa/monitoring/install-alloy.sh
nano /etc/default/alloy          # replace the five REPLACE_ME values
/opt/afifa/monitoring/enable-alloy.sh
```

The five values are shown by Grafana Cloud when you create a token in
**Connections → Add new connection → Linux Server** (or on grafana.com under your stack's
Prometheus and Loki "Details"): `GCLOUD_HOSTED_METRICS_URL`, `GCLOUD_HOSTED_METRICS_ID`,
`GCLOUD_HOSTED_LOGS_URL`, `GCLOUD_HOSTED_LOGS_ID`, `GCLOUD_RW_API_KEY`.

After a server move, `restore-bundle.sh` brings the credentials file along and
`install-alloy.sh` picks it up, so nothing has to be re-entered.

## What it collects

| Job label | Source | Use |
|-----------|--------|-----|
| `integrations/node_exporter` | Host: CPU, memory, disk, network, UDP errors, softnet drops, conntrack, pressure | Server load; matches Grafana's "Linux Server" dashboards |
| `integrations/docker` | Per-container CPU, memory, network | Which container is using the server |
| `livekit` | LiveKit on `127.0.0.1:6789` | Rooms, participants, packet loss, NACKs, jitter |
| `caddy` | Caddy on `127.0.0.1:2019` | Request rates and durations |
| logs | systemd journal and every container's output | What happened at the time of a complaint |

Scrape interval is 60 seconds. Each pipeline ends in an allowlist or drop rule to stay inside
the free tier's series limit.

## When live audio is bad

1. **CPU**: `node_cpu_seconds_total`, `node_load1`, `node_pressure_cpu_waiting_seconds_total`. LiveKit is CPU-bound; a saturated CPU shows up as choppy audio for everyone.
2. **Network drops on the server**: `node_netstat_Udp_RcvbufErrors`, `node_netstat_Udp_SndbufErrors`, `node_network_receive_drop_total`, `node_softnet_dropped_total`.
3. **LiveKit**: packet loss, NACK and participant metrics for the affected time.
4. **Logs**: `{container="afifa-livekit"}` and `{container="afifa-backend"}` around the time of the complaint.

If 1 to 3 are clean and only one person is affected, the cause is most likely that person's connection.
