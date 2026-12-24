# AF-050 check for the recording clone: does each on-camera account's «ابدئي من هنا» card have every step done?
# The card is built in the website (frontend/src/lib/firstSteps.ts) from GET /api/me/guidance; this ports only the
# "done" rule of each step (of commit 165fad1) and prints one line per account. No password or token is printed.
#   python guidance_check.py            (signs in with the private accounts.tsv; the clone must be up)
import json, sys
import lib

ON_CAMERA = ["admin", "staff1", "sup1", "sup2", "amira1", "amira8", "hajar.balushi", "shamsa.saadi", "hanan.farsi",
             "badriya.siyabi"]
FRESH = ["amira_new", "sup_new", "bushra.jabri"]      # keep their unfinished lists (T01, S01, ST01)


def steps(role, f):
    """[(step, done)], or None when the website shows no card (nothing to show)."""
    C = f.get("course")
    if role == "student":
        S = f.get("student")
        if not S or (f["open_courses"] == 0 and S["ever_seated"]): return None
        seat = S.get("seat") or {}
        return [("account", True), ("choose", seat.get("status") == "approved"), ("attend", S["attended"] > 0)]
    if role == "teacher":
        T = f.get("teaching")
        if not T or (f["open_courses"] == 0 and T["ever_series"]): return None
        out = [("account", True), ("series", T["series_confirmed"] > 0)]
        if f.get("series_approval"): out.append(("approval", T["series_offered"] > 0))
        return out + [("students", T["course_students"] > 0), ("first", T["course_sessions_held"] > 0)]
    if role == "supervisor":
        X = f.get("scope")
        if not X or (f["open_courses"] == 0 and X["ever_series"]): return None
        return [("account", True), ("teachers", X["teachers"] > 0), ("series", X["series_offered"] > 0),
                ("follow", X["course_sessions_held"] > 0)]
    if role in ("admin", "platform_staff"):
        Pl, X = f.get("platform"), f.get("scope")
        if not Pl or not X: return None
        out = [("account", True), ("year_setup", f["open_courses"] > 0), ("team", Pl["teachers"] > 0)]
        if Pl["supervisors"] > 0: out.append(("assign", Pl["teachers"] > Pl["teachers_unassigned"]))
        return out + [("series", X["series_offered"] > 0),
                      ("registration", bool(C) and C["state"] in ("registration", "running"))]
    return None


def one(key, token):
    me = lib.call("GET", "/auth/me", token=token)
    role = (me.get("user") or me).get("role")
    f = lib.call("GET", "/me/guidance", token=token)
    st = steps(role, f)
    if st is None: return role, "no card", ""
    left = [n for n, d in st if not d]
    return role, "complete" if not left else "NOT complete", " ".join(f"{n}:{'done' if d else 'open'}" for n, d in st)


def report(tok, log=print, keys=None):
    rows = []
    for k in keys or ON_CAMERA + FRESH:
        role, verdict, detail = one(k, tok(k))
        rows.append((k, role, verdict, detail))
        log(f"guidance {k:15} {role:15} {verdict:13} {detail}")
    bad = [r[0] for r in rows if r[0] in ON_CAMERA and r[2] == "NOT complete"]
    fresh_done = [r[0] for r in rows if r[0] in FRESH and r[2] != "NOT complete"]
    if bad: log("WARNING: on-camera accounts with an unfinished «ابدئي من هنا»:", bad)
    if fresh_done: log("WARNING: fresh accounts without their unfinished list:", fresh_done)
    return rows


if __name__ == "__main__":
    acc = lib.read_accounts()
    tok = lambda k: lib.call("POST", "/auth/login", {"email": acc[k]["username"], "password": acc[k]["password"]})["token"]
    keys = sys.argv[1:] or None
    report(tok, keys=keys)
