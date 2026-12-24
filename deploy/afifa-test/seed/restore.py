# AF-040 practice site: the nightly rebuild's fallback. Restores the last good "running" snapshot (made by the last
# seed that succeeded) and moves every date forward by the whole weeks since then, so weekdays and course weeks stay
# right. Adapted from the AF-032 clone's reset.py. Acts only on the afifa-test project (lib.py refuses anything else).
import datetime as dt, gzip, json, os, sys
import lib
from lib import sql

SNAP = os.path.join(lib.STATE, "snapshots")
meta = json.load(open(os.path.join(SNAP, "running.json"), encoding="utf-8"))
taken = dt.datetime.fromisoformat(meta["taken_at"].replace("Z", "+00:00"))
now = dt.datetime.now(dt.timezone.utc)
weeks = max(0, (now - taken).days // 7)
print(f"restore running: snapshot of {meta['taken_at']}, moved {weeks} week(s)")
lib.dc("stop", "backend", capture=True)
r = lib.dc("exec", "-T", "db", "psql", "-v", "ON_ERROR_STOP=1", "-U", "maqraa", "-d", "postgres", "-q",
           "-c", "DROP DATABASE IF EXISTS maqraa WITH (FORCE)", "-c", "CREATE DATABASE maqraa OWNER maqraa", capture=True)
if r.returncode: sys.exit(r.stderr[-2000:])
with gzip.open(os.path.join(SNAP, "running.sql.gz"), "rt", encoding="utf-8") as f:
    r = lib.dc("exec", "-T", "db", "psql", "-v", "ON_ERROR_STOP=1", "-U", "maqraa", "-d", "maqraa", "-q", input=f.read(), capture=True)
if r.returncode: sys.exit(r.stderr[-2000:])
if weeks:
    lib.shift(f"{weeks * 7} days")
lib.dc("exec", "-T", "mailmock", "python", "-c",
       "import urllib.request as u; u.urlopen(u.Request('http://127.0.0.1:8025/api/emails', method='DELETE'))", capture=True)
lib.dc("start", "backend", capture=True); lib.wait_health()
print("restored; backend healthy")
