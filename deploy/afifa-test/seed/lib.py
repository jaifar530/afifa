# AF-040 practice site: seed helpers (copied from the AF-032 recording clone, guide-stack/seed/lib.py).
# Talks only to the practice site on 127.0.0.1 and to containers of the compose project afifa-test, whose file is
# the docker-compose.yml beside this folder. Refuses anything else, so it can never reach production.
import json, os, subprocess, sys, time, urllib.request, urllib.error, secrets, csv
HERE = os.path.dirname(os.path.abspath(__file__))
GUIDE = os.path.dirname(HERE)                      # the practice stack's folder (/opt/afifa-test on the host)
PROJECT = "afifa-test"
BASE = os.environ.get("PRACTICE_BASE", "http://127.0.0.1:3500")
SEED_KEY = os.environ.get("PRACTICE_SEED_KEY", "")
COMPOSE_FILE = os.path.join(GUIDE, "docker-compose.yml")
def _guard():
    if not BASE.startswith("http://127.0.0.1:"):
        sys.exit(f"refused: base {BASE}")
    if not SEED_KEY:
        sys.exit("refused: PRACTICE_SEED_KEY is not set (run through afifa-test.sh)")
    with open(COMPOSE_FILE, encoding="utf-8") as f:
        if "\nname: afifa-test\n" not in "\n" + f.read():
            sys.exit(f"refused: {COMPOSE_FILE} is not the afifa-test project")
_guard()
API = BASE + "/api"
STATE = os.path.join(GUIDE, "state")
ACCOUNTS = os.path.join(GUIDE, "accounts.tsv")

class ApiError(Exception):
    def __init__(self, code, body, where):
        super().__init__(f"{where} -> {code} {body[:400]}"); self.code = code; self.body = body

def call(method, path, body=None, token=None, ok_codes=(), headers=None):
    req = urllib.request.Request(API + path, method=method,
        data=None if body is None else json.dumps(body).encode(),
        headers={"content-type": "application/json", "x-practice-seed": SEED_KEY,
                 **({"authorization": "Bearer " + token} if token else {}),
                 **(headers or {})})
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            raw = r.read().decode() or "null"
            try: return json.loads(raw)
            except ValueError: return raw
    except urllib.error.HTTPError as e:
        txt = e.read().decode()
        if e.code in ok_codes:
            return {"_status": e.code, "_body": txt}
        raise ApiError(e.code, txt, f"{method} {path}")

def dc(*args, input=None, check=True, capture=False):
    env = dict(os.environ, COMPOSE_PROJECT_NAME=PROJECT, COMPOSE_FILE=COMPOSE_FILE, MSYS_NO_PATHCONV="1")
    return subprocess.run(["docker", "compose", *args], input=input, check=check, env=env, cwd=GUIDE,
                          capture_output=capture, text=True, encoding="utf-8")

def sql(q, fetch=False):
    r = dc("exec", "-T", "db", "psql", "-v", "ON_ERROR_STOP=1", "-U", "maqraa", "-d", "maqraa", "-qAt",
           input=q, capture=True)
    if r.returncode: sys.exit(r.stderr)
    return [l.split("|") for l in r.stdout.strip().splitlines() if l] if fetch else None

def shift(interval):
    with open(os.path.join(HERE, "sql", "shift.sql"), encoding="utf-8") as f:
        sql(f.read() + f"\nBEGIN; SELECT pg_temp.guide_shift('{interval}'); COMMIT;")

def wait_health():
    for _ in range(120):
        try:
            urllib.request.urlopen(urllib.request.Request(BASE + "/health", headers={"x-practice-seed": SEED_KEY}),
                                   timeout=3).read(); return
        except Exception: time.sleep(1)
    sys.exit("practice site not healthy")

def read_accounts():
    """accounts.tsv: account<TAB>password<TAB>username<TAB>role<TAB>name (# lines are comments). Private, mode 600 on
    the host: the handed-out accounts' passwords are made once by `afifa-test.sh init`; the others are random."""
    have = {}
    if os.path.exists(ACCOUNTS):
        with open(ACCOUNTS, encoding="utf-8") as f:
            for line in f:
                if line.strip() and not line.startswith("#"):
                    p = line.rstrip("\n").split("\t")
                    have[p[0]] = {"password": p[1], "username": p[2]}
    return have

def write_accounts(rows):
    old = os.umask(0o077)
    try:
        f = open(ACCOUNTS, "w", encoding="utf-8", newline="\n")
    finally:
        os.umask(old)
    with f:
        f.write("# AF-040 practice site accounts (invented people). PRIVATE: never print, copy or commit.\n")
        f.write("# account\tpassword\tusername\trole\tname\n")
        for r in rows: f.write("\t".join(r) + "\n")

def new_password():
    return "Px-" + secrets.token_urlsafe(12)
