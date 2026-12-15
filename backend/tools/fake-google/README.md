# Fake Google (AF-035, local stack only)

`fake_google.py` stands in for Google's OAuth token and revoke endpoints and for the Google Meet REST API v2,
so the Meet flows of AF-035 can be run in the local stack without a Google account. It is a developer tool:
it is **not** built into any image and must never be reachable from production. It accepts any code and any
bearer token.

Python 3 standard library only, no packages.

```bash
python3 backend/tools/fake-google/fake_google.py --port 8169            # 127.0.0.1 only
python3 backend/tools/fake-google/fake_google.py --host 0.0.0.0 --port 8169   # reachable from containers
python3 backend/tools/fake-google/check_fake.py                         # self-check: calls every endpoint
```

Backend settings that point at it (the client id, secret and token key still have to be set, any values):

```
GOOGLE_OAUTH_TOKEN_URL=http://<host>:8169/token
GOOGLE_OAUTH_REVOKE_URL=http://<host>:8169/revoke
GOOGLE_MEET_API_BASE=http://<host>:8169/v2
```

## Google endpoints it answers

| Call | Path |
|---|---|
| code exchange, refresh | `POST /token` (form: `grant_type=authorization_code` or `refresh_token`) |
| revoke | `POST /revoke` |
| `spaces.create` | `POST /v2/spaces` body `{"config": {"accessType": "OPEN"}}` |
| `spaces.get` | `GET /v2/spaces/{id}` (also by meeting code) |
| `spaces.patch` | `PATCH /v2/spaces/{id}?updateMask=config.accessType` |
| `spaces.endActiveConference` | `POST /v2/spaces/{id}:endActiveConference` |
| `conferenceRecords.list` | `GET /v2/conferenceRecords?filter=space.name = "spaces/X" AND start_time <= "…"&pageSize&pageToken` (newest first) |
| `participants.list` | `GET /v2/conferenceRecords/{id}/participants?pageSize&pageToken` |
| `participantSessions.list` | `GET /v2/conferenceRecords/{id}/participants/{p}/participantSessions` |

Every `/v2/` call needs an `Authorization: Bearer …` header (any value); without one it answers 401
`UNAUTHENTICATED`. Errors use Google's body `{"error": {"code", "message", "status"}}`.

The code exchange answers a refresh token, an ID token (`sub`, `email` from `/_fake/identity`) and `scope` = the
last value given to `/_fake/scope` (default: openid, email, the Meet and the Calendar permissions).

## Control endpoints

| Path | Body | Effect |
|---|---|---|
| `POST /_fake/conference` | `{space, start, end?, participants: [{kind: signed_in\|anonymous\|phone, user?, display_name, sessions: [[start, end?], …]}]}` | Adds a conference record to the space (by name, meeting code or address). Without `end` it is the space's active conference. |
| `POST /_fake/fail` | `{call, status, times?, error?}` | The next `times` (default 1; negative: every) calls of `call` fail with `status`. `call`: `token`, `refresh`, `revoke`, `create_space`, `get_space`, `patch_access`, `end_active_conference`, `list_conference_records`, `list_participants`, `list_participant_sessions`. `status` 0 or absent clears it. For `refresh`, `{"status": 400, "error": "invalid_grant"}` is a dead credential. |
| `POST /_fake/scope` | `{scope}` | The scope list the next code exchange answers. |
| `POST /_fake/identity` | `{sub, email}` | The Google account the next code exchange reports. |
| `POST /_fake/config` | `{open_allowed?, close_allowed?}` | `open_allowed: false`: a space asked as OPEN comes back TRUSTED (notice `not_open`). `close_allowed: false`: a patch to TRUSTED/RESTRICTED is refused (notice `not_closed`). |
| `POST /_fake/reset` | `{}` | Forget everything. |
| `GET /_fake/state` | | Spaces, records, participants, sessions, pending failures, settings and every call received. |
