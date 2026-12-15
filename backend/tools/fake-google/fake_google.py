#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""AF-035: a fake Google for the local stack (OAuth token/revoke and the Meet REST API v2).

Python 3 standard library only. Never deploy it: it accepts any code and any token.
See README.md in this folder.

    python3 fake_google.py --port 8169 [--host 0.0.0.0]

Point the backend at it:
    GOOGLE_OAUTH_TOKEN_URL=http://<host>:<port>/token
    GOOGLE_OAUTH_REVOKE_URL=http://<host>:<port>/revoke
    GOOGLE_MEET_API_BASE=http://<host>:<port>/v2
"""

import argparse
import base64
import json
import random
import string
import sys
import threading
import uuid
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

MEET_SCOPE = "https://www.googleapis.com/auth/meetings.space.created"
CALENDAR_SCOPE = "https://www.googleapis.com/auth/calendar.events.owned"

# Call names accepted by POST /_fake/fail.
CALLS = (
    "token",
    "refresh",
    "revoke",
    "create_space",
    "get_space",
    "patch_access",
    "end_active_conference",
    "list_conference_records",
    "list_participants",
    "list_participant_sessions",
)

STATUS_NAMES = {
    400: "INVALID_ARGUMENT",
    401: "UNAUTHENTICATED",
    403: "PERMISSION_DENIED",
    404: "NOT_FOUND",
    429: "RESOURCE_EXHAUSTED",
    500: "INTERNAL",
    503: "UNAVAILABLE",
}


def now_rfc3339():
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def parse_time(value):
    if value is None:
        return None
    v = value.strip()
    if v.endswith("Z"):
        v = v[:-1] + "+00:00"
    return datetime.fromisoformat(v)


def meeting_code():
    def part(n):
        return "".join(random.choice(string.ascii_lowercase) for _ in range(n))

    return f"{part(3)}-{part(4)}-{part(3)}"


def b64url(data):
    return base64.urlsafe_b64encode(data).decode().rstrip("=")


class State:
    """Everything the fake keeps, behind one lock."""

    def __init__(self):
        self.lock = threading.Lock()
        self.reset()

    def reset(self):
        self.spaces = {}  # name -> space dict
        self.records = {}  # name -> record dict (with "participants": [names])
        self.participants = {}  # name -> participant dict (with "sessions": [names])
        self.sessions = {}  # name -> participant session dict
        self.fail = {}  # call -> {"status": int, "times": int | None, "error": str | None}
        self.scope = f"openid email {MEET_SCOPE} {CALENDAR_SCOPE}"
        self.open_allowed = True
        self.close_allowed = True
        self.sub = "100000000000000000001"
        self.email = "teacher.google@example.com"
        self.calls = []  # [{call, method, path}]
        self.refresh_tokens = set()

    def snapshot(self):
        return {
            "spaces": list(self.spaces.values()),
            "conference_records": [
                {k: v for k, v in r.items() if k != "participants"} for r in self.records.values()
            ],
            "participants": list(self.participants.values()),
            "participant_sessions": list(self.sessions.values()),
            "fail": self.fail,
            "scope": self.scope,
            "open_allowed": self.open_allowed,
            "close_allowed": self.close_allowed,
            "calls": self.calls,
        }


STATE = State()


def google_error(status, message=None):
    return status, {
        "error": {
            "code": status,
            "message": message or STATUS_NAMES.get(status, "error"),
            "status": STATUS_NAMES.get(status, "UNKNOWN"),
        }
    }


def page(items, query, key, default_size):
    size = int((query.get("pageSize") or [default_size])[0] or default_size)
    size = max(1, min(size, 1000))
    start = int((query.get("pageToken") or ["0"])[0] or 0)
    out = {key: items[start : start + size]}
    if start + size < len(items):
        out["nextPageToken"] = str(start + size)
    return out


def public_space(space):
    out = {k: v for k, v in space.items() if not k.startswith("_")}
    active = space.get("_active_record")
    if active:
        out["activeConference"] = {"conferenceRecord": active}
    return out


def find_space(ref):
    """A space by name (spaces/X), meeting code or meeting URI."""
    if ref in STATE.spaces:
        return STATE.spaces[ref]
    code = ref.rsplit("/", 1)[-1]
    for space in STATE.spaces.values():
        if space["meetingCode"] == code:
            return space
    return None


class Handler(BaseHTTPRequestHandler):
    server_version = "AfifaFakeGoogle/1"

    def log_message(self, fmt, *args):  # quieter than the default
        sys.stderr.write("fake-google: " + (fmt % args) + "\n")

    # ───────── helpers ─────────

    def send_json(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def read_body(self):
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        ctype = self.headers.get("Content-Type") or ""
        if "application/x-www-form-urlencoded" in ctype:
            return {k: v[0] for k, v in parse_qs(raw.decode()).items()}
        if not raw:
            return {}
        try:
            return json.loads(raw.decode())
        except ValueError:
            return {}

    def injected(self, call):
        """The status to fail `call` with, or None."""
        rule = STATE.fail.get(call)
        if not rule:
            return None
        # times: how many calls fail (default 1); a negative number: every call.
        if rule["times"] >= 0:
            rule["times"] -= 1
            if rule["times"] <= 0:
                del STATE.fail[call]
        return rule

    def record(self, call):
        STATE.calls.append({"call": call, "method": self.command, "path": self.path})

    def authorised(self):
        auth = self.headers.get("Authorization") or ""
        return auth.startswith("Bearer ") and len(auth) > len("Bearer ")

    # ───────── dispatch ─────────

    def do_GET(self):
        self.dispatch("GET")

    def do_POST(self):
        self.dispatch("POST")

    def do_PATCH(self):
        self.dispatch("PATCH")

    def dispatch(self, method):
        url = urlparse(self.path)
        query = parse_qs(url.query)
        path = url.path
        body = self.read_body() if method in ("POST", "PATCH") else {}
        with STATE.lock:
            status, answer = self.route(method, path, query, body)
        if status == 204:
            self.send_response(204)
            self.end_headers()
        else:
            self.send_json(status, answer)

    def route(self, method, path, query, body):
        if path.startswith("/_fake/"):
            return self.control(method, path, body)
        if path == "/token" and method == "POST":
            return self.token(body)
        if path == "/revoke" and method == "POST":
            self.record("revoke")
            rule = self.injected("revoke")
            if rule:
                return rule["status"], {"error": rule.get("error") or "server_error"}
            STATE.refresh_tokens.discard(body.get("token"))
            return 200, {}
        if path.startswith("/v2/"):
            if not self.authorised():
                return google_error(401)
            return self.meet(method, path[len("/v2/") :], query, body)
        return 404, {"error": "unknown path"}

    # ───────── OAuth ─────────

    def token(self, form):
        grant = form.get("grant_type")
        if grant == "authorization_code":
            self.record("token")
            rule = self.injected("token")
            if rule:
                return rule["status"], {"error": rule.get("error") or "invalid_grant"}
            refresh = "1//fake-refresh-" + uuid.uuid4().hex
            STATE.refresh_tokens.add(refresh)
            claims = {"sub": STATE.sub, "email": STATE.email, "iss": "https://accounts.google.com"}
            id_token = ".".join(
                [b64url(b'{"alg":"none"}'), b64url(json.dumps(claims).encode()), "sig"]
            )
            return 200, {
                "access_token": "ya29.fake-" + uuid.uuid4().hex,
                "expires_in": 3599,
                "refresh_token": refresh,
                "scope": STATE.scope,
                "token_type": "Bearer",
                "id_token": id_token,
            }
        if grant == "refresh_token":
            self.record("refresh")
            rule = self.injected("refresh")
            if rule:
                return rule["status"], {"error": rule.get("error") or "invalid_grant"}
            return 200, {
                "access_token": "ya29.fake-" + uuid.uuid4().hex,
                "expires_in": 3599,
                "scope": STATE.scope,
                "token_type": "Bearer",
            }
        return 400, {"error": "unsupported_grant_type"}

    # ───────── Meet ─────────

    def meet(self, method, rest, query, body):
        # spaces
        if rest == "spaces" and method == "POST":
            return self.call("create_space", lambda: self.create_space(body))
        if rest.startswith("spaces/"):
            name, _, action = rest.partition(":")
            if action == "endActiveConference" and method == "POST":
                return self.call("end_active_conference", lambda: self.end_conference(name))
            if not action and method == "GET":
                return self.call("get_space", lambda: self.get_space(name))
            if not action and method == "PATCH":
                return self.call("patch_access", lambda: self.patch_space(name, query, body))
        # conference records
        if rest == "conferenceRecords" and method == "GET":
            return self.call("list_conference_records", lambda: self.list_records(query))
        parts = rest.split("/")
        if method == "GET" and len(parts) == 3 and parts[0] == "conferenceRecords" and parts[2] == "participants":
            record = "/".join(parts[:2])
            return self.call("list_participants", lambda: self.list_participants(record, query))
        if (
            method == "GET"
            and len(parts) == 5
            and parts[0] == "conferenceRecords"
            and parts[2] == "participants"
            and parts[4] == "participantSessions"
        ):
            participant = "/".join(parts[:4])
            return self.call(
                "list_participant_sessions", lambda: self.list_sessions(participant, query)
            )
        return google_error(404, "unknown method")

    def call(self, name, fn):
        self.record(name)
        rule = self.injected(name)
        if rule:
            return google_error(rule["status"])
        return fn()

    def create_space(self, body):
        wanted = ((body or {}).get("config") or {}).get("accessType") or "TRUSTED"
        access = wanted if (wanted != "OPEN" or STATE.open_allowed) else "TRUSTED"
        sid = uuid.uuid4().hex[:12]
        code = meeting_code()
        space = {
            "name": f"spaces/{sid}",
            "meetingUri": f"https://meet.google.com/{code}",
            "meetingCode": code,
            "config": {
                "accessType": access,
                "entryPointAccess": "ALL",
                "moderation": "OFF",
                "attendanceReportGenerationType": "DO_NOT_GENERATE",
            },
        }
        STATE.spaces[space["name"]] = space
        return 200, public_space(space)

    def get_space(self, name):
        space = find_space(name)
        if not space:
            return google_error(404)
        return 200, public_space(space)

    def patch_space(self, name, query, body):
        space = find_space(name)
        if not space:
            return google_error(404)
        mask = (query.get("updateMask") or [""])[0]
        access = ((body or {}).get("config") or {}).get("accessType")
        if "config.accessType" not in mask or not access:
            return google_error(400, "updateMask must name config.accessType")
        if access != "OPEN" and not STATE.close_allowed:
            return google_error(400, "access type not allowed for this account")
        if access == "OPEN" and not STATE.open_allowed:
            access = "TRUSTED"
        space["config"]["accessType"] = access
        return 200, public_space(space)

    def end_conference(self, name):
        space = find_space(name)
        if not space:
            return google_error(404)
        active = space.pop("_active_record", None)
        if active and active in STATE.records and "endTime" not in STATE.records[active]:
            STATE.records[active]["endTime"] = now_rfc3339()
        return 200, {}

    def list_records(self, query):
        flt = (query.get("filter") or [""])[0]
        space_name = None
        before = None
        for clause in flt.split(" AND "):
            clause = clause.strip()
            if clause.startswith("space.name"):
                space_name = clause.split("=", 1)[1].strip().strip('"')
            elif clause.startswith("start_time"):
                before = parse_time(clause.split("<=", 1)[1].strip().strip('"'))
        records = [
            {k: v for k, v in r.items() if k != "participants"}
            for r in STATE.records.values()
            if (space_name is None or r["space"] == space_name)
            and (before is None or parse_time(r["startTime"]) <= before)
        ]
        records.sort(key=lambda r: r["startTime"], reverse=True)
        return 200, page(records, query, "conferenceRecords", 100)

    def list_participants(self, record, query):
        rec = STATE.records.get(record)
        if not rec:
            return google_error(404)
        items = [STATE.participants[p] for p in rec["participants"]]
        items = [{k: v for k, v in p.items() if k != "sessions"} for p in items]
        return 200, page(items, query, "participants", 100)

    def list_sessions(self, participant, query):
        p = STATE.participants.get(participant)
        if not p:
            return google_error(404)
        items = [STATE.sessions[s] for s in p["sessions"]]
        return 200, page(items, query, "participantSessions", 100)

    # ───────── control ─────────

    def control(self, method, path, body):
        if path == "/_fake/state" and method == "GET":
            return 200, STATE.snapshot()
        if method != "POST":
            return 405, {"error": "POST only"}
        if path == "/_fake/reset":
            STATE.reset()
            return 200, {"ok": True}
        if path == "/_fake/scope":
            STATE.scope = body.get("scope") or ""
            return 200, {"scope": STATE.scope}
        if path == "/_fake/identity":
            STATE.sub = str(body.get("sub") or STATE.sub)
            STATE.email = body.get("email") or STATE.email
            return 200, {"sub": STATE.sub, "email": STATE.email}
        if path == "/_fake/config":
            if "open_allowed" in body:
                STATE.open_allowed = bool(body["open_allowed"])
            if "close_allowed" in body:
                STATE.close_allowed = bool(body["close_allowed"])
            return 200, {"open_allowed": STATE.open_allowed, "close_allowed": STATE.close_allowed}
        if path == "/_fake/fail":
            call = body.get("call")
            if call not in CALLS:
                return 400, {"error": f"call must be one of {', '.join(CALLS)}"}
            status = body.get("status")
            if not status:
                STATE.fail.pop(call, None)
                return 200, {"fail": STATE.fail}
            STATE.fail[call] = {
                "status": int(status),
                "times": int(body.get("times", 1)),
                "error": body.get("error"),
            }
            return 200, {"fail": STATE.fail}
        if path == "/_fake/conference":
            return self.add_conference(body)
        return 404, {"error": "unknown control path"}

    def add_conference(self, body):
        space = find_space(body.get("space") or "")
        if not space:
            return 404, {"error": "unknown space"}
        rid = uuid.uuid4().hex[:12]
        record_name = f"conferenceRecords/{rid}"
        start = body.get("start") or now_rfc3339()
        record = {
            "name": record_name,
            "startTime": start,
            "expireTime": body.get("expire") or start,
            "space": space["name"],
            "participants": [],
        }
        if body.get("end"):
            record["endTime"] = body["end"]
        else:
            space["_active_record"] = record_name
        for i, person in enumerate(body.get("participants") or []):
            pname = f"{record_name}/participants/{i + 1}"
            kind = person.get("kind") or "signed_in"
            entry = {"name": pname}
            if kind == "signed_in":
                user = str(person.get("user") or "")
                entry["signedinUser"] = {
                    "user": user if user.startswith("users/") else f"users/{user}",
                    "displayName": person.get("display_name") or "",
                }
            elif kind == "phone":
                entry["phoneUser"] = {"displayName": person.get("display_name") or ""}
            else:
                entry["anonymousUser"] = {"displayName": person.get("display_name") or ""}
            sessions = person.get("sessions") or [[start, body.get("end")]]
            names = []
            for j, pair in enumerate(sessions):
                sname = f"{pname}/participantSessions/{j + 1}"
                s = {"name": sname, "startTime": pair[0]}
                if len(pair) > 1 and pair[1]:
                    s["endTime"] = pair[1]
                STATE.sessions[sname] = s
                names.append(sname)
            starts = [STATE.sessions[n]["startTime"] for n in names]
            ends = [STATE.sessions[n].get("endTime") for n in names]
            entry["earliestStartTime"] = min(starts)
            if all(ends):
                entry["latestEndTime"] = max(ends)
            entry["sessions"] = names
            STATE.participants[pname] = entry
            record["participants"].append(pname)
        STATE.records[record_name] = record
        return 200, {k: v for k, v in record.items() if k != "participants"}


def serve(host, port):
    server = ThreadingHTTPServer((host, port), Handler)
    return server


def main():
    parser = argparse.ArgumentParser(description="Fake Google for Afifa's local stack")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8169)
    args = parser.parse_args()
    server = serve(args.host, args.port)
    sys.stderr.write(f"fake-google listening on http://{args.host}:{args.port}\n")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
