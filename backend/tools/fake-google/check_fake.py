#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Self-check of fake_google.py: starts it on a free port and calls every endpoint.

    python3 check_fake.py        # prints "fake-google: all N checks passed", exit 0

Standard library only.
"""

import json
import os
import sys
import threading
import urllib.error
import urllib.parse
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fake_google  # noqa: E402

CHECKS = 0


def check(cond, label):
    global CHECKS
    CHECKS += 1
    if not cond:
        raise AssertionError(label)


def request(base, method, path, body=None, form=None, token="ya29.check"):
    data = None
    headers = {}
    if form is not None:
        data = urllib.parse.urlencode(form).encode()
        headers["Content-Type"] = "application/x-www-form-urlencoded"
    elif body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(base + path, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req) as res:
            raw = res.read()
            return res.status, json.loads(raw) if raw else {}
    except urllib.error.HTTPError as e:
        raw = e.read()
        return e.code, json.loads(raw) if raw else {}


def main():
    server = fake_google.serve("127.0.0.1", 0)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{port}"
    v2 = "/v2"

    # OAuth
    st, tok = request(base, "POST", "/token", form={"grant_type": "authorization_code", "code": "x"})
    check(st == 200 and tok["refresh_token"] and fake_google.MEET_SCOPE in tok["scope"], "code exchange")
    check(tok["id_token"].count(".") == 2, "id token")
    st, _ = request(base, "POST", "/_fake/scope", {"scope": fake_google.CALENDAR_SCOPE})
    st, tok2 = request(base, "POST", "/token", form={"grant_type": "authorization_code", "code": "y"})
    check(tok2["scope"] == fake_google.CALENDAR_SCOPE, "scope control")
    st, ref = request(base, "POST", "/token", form={"grant_type": "refresh_token", "refresh_token": "r"})
    check(st == 200 and ref["access_token"], "refresh")
    request(base, "POST", "/_fake/fail", {"call": "refresh", "status": 400, "error": "invalid_grant"})
    st, ref = request(base, "POST", "/token", form={"grant_type": "refresh_token", "refresh_token": "r"})
    check(st == 400 and ref["error"] == "invalid_grant", "refresh invalid_grant")
    st, _ = request(base, "POST", "/revoke", form={"token": tok["refresh_token"]})
    check(st == 200, "revoke")

    # Meet: auth required
    st, body = request(base, "POST", v2 + "/spaces", {"config": {"accessType": "OPEN"}}, token=None)
    check(st == 401 and body["error"]["status"] == "UNAUTHENTICATED", "bearer required")

    # create, get, patch, end
    st, space = request(base, "POST", v2 + "/spaces", {"config": {"accessType": "OPEN"}})
    check(st == 200 and space["config"]["accessType"] == "OPEN", "create OPEN")
    check(space["meetingUri"].startswith("https://meet.google.com/"), "meeting uri")
    name = space["name"]
    st, got = request(base, "GET", f"{v2}/{name}")
    check(st == 200 and got["name"] == name, "get space")
    st, patched = request(
        base, "PATCH", f"{v2}/{name}?updateMask=config.accessType", {"config": {"accessType": "TRUSTED"}}
    )
    check(st == 200 and patched["config"]["accessType"] == "TRUSTED", "patch closed")
    st, _ = request(base, "GET", f"{v2}/spaces/unknown")
    check(st == 404, "unknown space 404")

    # conference with participants, paged reads
    st, rec = request(
        base,
        "POST",
        "/_fake/conference",
        {
            "space": name,
            "start": "2026-12-14T17:00:00Z",
            "participants": [
                {
                    "kind": "signed_in",
                    "user": "123456789012345678901",
                    "display_name": "Teacher",
                    "sessions": [["2026-12-14T17:00:00Z", "2026-12-14T17:30:00Z"], ["2026-12-14T17:35:00Z"]],
                },
                {"kind": "anonymous", "display_name": "Guest"},
                {"kind": "phone", "display_name": "+968"},
            ],
        },
    )
    check(st == 200 and rec["name"].startswith("conferenceRecords/"), "add conference")
    st, got = request(base, "GET", f"{v2}/{name}")
    check(got["activeConference"]["conferenceRecord"] == rec["name"], "active conference")
    flt = urllib.parse.quote(f'space.name = "{name}" AND start_time <= "2026-12-14T18:00:00Z"')
    st, recs = request(base, "GET", f"{v2}/conferenceRecords?filter={flt}&pageSize=100")
    check(st == 200 and len(recs["conferenceRecords"]) == 1, "list records")
    flt_before = urllib.parse.quote(f'space.name = "{name}" AND start_time <= "2026-12-14T16:00:00Z"')
    st, recs = request(base, "GET", f"{v2}/conferenceRecords?filter={flt_before}")
    check(recs["conferenceRecords"] == [], "records filtered by start time")
    st, p1 = request(base, "GET", f"{v2}/{rec['name']}/participants?pageSize=2")
    check(len(p1["participants"]) == 2 and p1["nextPageToken"], "participants page 1")
    st, p2 = request(base, "GET", f"{v2}/{rec['name']}/participants?pageSize=2&pageToken={p1['nextPageToken']}")
    check(len(p2["participants"]) == 1 and "nextPageToken" not in p2, "participants page 2")
    signed = p1["participants"][0]
    check(signed["signedinUser"]["user"] == "users/123456789012345678901", "user id as text")
    check("latestEndTime" not in signed, "open session has no end")
    st, ss = request(base, "GET", f"{v2}/{signed['name']}/participantSessions?pageSize=250")
    check(len(ss["participantSessions"]) == 2, "participant sessions")
    st, _ = request(base, "POST", f"{v2}/{name}:endActiveConference", {})
    check(st == 200, "end active conference")
    st, got = request(base, "GET", f"{v2}/{name}")
    check("activeConference" not in got, "conference ended")

    # failure injection, each class
    for status in (403, 404, 429, 500):
        request(base, "POST", "/_fake/fail", {"call": "create_space", "status": status})
        st, body = request(base, "POST", v2 + "/spaces", {"config": {"accessType": "OPEN"}})
        check(st == status and body["error"]["code"] == status, f"fail {status}")
    st, _ = request(base, "POST", v2 + "/spaces", {"config": {"accessType": "OPEN"}})
    check(st == 200, "failure is used once")

    # behaviour switches
    request(base, "POST", "/_fake/config", {"open_allowed": False, "close_allowed": False})
    st, space2 = request(base, "POST", v2 + "/spaces", {"config": {"accessType": "OPEN"}})
    check(space2["config"]["accessType"] == "TRUSTED", "open refused by account")
    st, _ = request(
        base,
        "PATCH",
        f"{v2}/{space2['name']}?updateMask=config.accessType",
        {"config": {"accessType": "TRUSTED"}},
    )
    check(st == 400, "closing refused")

    st, state = request(base, "GET", "/_fake/state")
    check(st == 200 and len(state["spaces"]) >= 2 and state["calls"], "state")
    st, _ = request(base, "POST", "/_fake/reset", {})
    st, state = request(base, "GET", "/_fake/state")
    check(state["spaces"] == [], "reset")

    server.shutdown()
    print(f"fake-google: all {CHECKS} checks passed")


if __name__ == "__main__":
    main()
