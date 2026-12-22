# AF-040 practice site (copied from the AF-032 recording clone's guide-stack/seed/seed.py; differences are marked
# "AF-040"). The nightly rebuild runs it with --until running and leaves the database at teaching week 7.
#
# AF-032: builds the five stage snapshots of the recording clone from nothing, through the clone's own API
# (so every row passes the product's validation), letting the year's calendar pass by moving every date in the
# database back a week at a time (sql/shift.sql): moving all dates back by d is the same as the clock moving
# forward by d. Clone only: refuses any other compose project or a non-loopback address (lib.py).
#
#   python seed.py            all stages        python seed.py --until registration   stop after that stage
import argparse, datetime as dt, gzip, json, os, re, subprocess, sys, time
import lib
from lib import call, sql, shift

ap = argparse.ArgumentParser(); ap.add_argument("--until", default="finished"); args = ap.parse_args()
STAGES = ["start", "preparing", "registration", "running", "finished"]
D = json.load(open(os.path.join(lib.HERE, "dataset.json"), encoding="utf-8"))
P = {p["key"]: p for p in D["people"]}
D_SERIES = {s["key"]: s for s in D["series"]}
SNAP = os.path.join(lib.STATE, "snapshots")      # AF-040
os.makedirs(SNAP, exist_ok=True)
log = lambda *a: print(time.strftime("%H:%M:%S"), *a, flush=True)

def features():
    roles = sql("select unnest(enum_range(null::user_role))::text", fetch=True)
    join = sql("select count(*) from information_schema.columns where table_name='rooms' and column_name='join_code'", fetch=True)
    meet = sql("select to_regclass('public.meet_spaces') is not null", fetch=True)
    return {"af031": ["platform_staff"] in roles, "af030": join[0][0] != "0", "af035": meet[0][0] == "t"}

def fake(path, body=None):
    """AF-041: a control call to the clone's fake Google (/_fake/...), made from inside its own container: the service
    has no port on the host and sits on the inner network only."""
    code = ("import sys, urllib.request as u; b = sys.stdin.read(); "
            "r = u.Request('http://127.0.0.1:8169' + sys.argv[1], data=b.encode() if b else None, "
            "method='POST' if b else 'GET', headers={'content-type': 'application/json'}); "
            "print(u.urlopen(r, timeout=20).read().decode())")
    r = lib.dc("exec", "-T", "fakegoogle", "python", "-c", code, path,
               input="" if body is None else json.dumps(body), capture=True)
    return json.loads(r.stdout or "null")

def drain_mail():
    for _ in range(90):
        n = sql("select count(*) from notifications where status::text in ('queued','sending')", fetch=True)[0][0]
        if n == "0": return
        time.sleep(1)
    left = sql("select status::text, count(*) from notifications where status::text in ('queued','sending') group by 1", fetch=True)
    log("mail still queued, marked dropped so a reset does not send it again:", left)
    sql("update notifications set status = 'dropped' where status::text in ('queued','sending')")

def snapshot(stage):
    """Dump the whole database as it is now, with the real time it was taken (reset shifts from there)."""
    drain_mail()
    now = sql("select to_char(now() at time zone 'utc','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')", fetch=True)[0][0]
    r = lib.dc("exec", "-T", "db", "pg_dump", "-U", "maqraa", "-d", "maqraa", "--no-owner", "--no-privileges", capture=True)
    with gzip.open(os.path.join(SNAP, f"{stage}.sql.gz"), "wt", encoding="utf-8", compresslevel=6) as f:
        f.write(r.stdout)
    counts = expected_counts(f"'{now}'::timestamptz")
    meta = {"stage": stage, "taken_at": now, "commit": os.environ.get("PRACTICE_IMAGE", ""), "features": FEAT, "counts": counts,
            "series": globals().get("SERIES", {})}
    json.dump(meta, open(os.path.join(SNAP, f"{stage}.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    log("snapshot", stage, now, counts)
    if stage == args.until:
        log("stopping after", stage); sys.exit(0)

def expected_counts(at="now()"):
    q = COUNTS_SQL.replace("{AT}", at)
    try:
        return {k: int(v) for k, v in sql(q, fetch=True)}
    except SystemExit:
        return {"error": "count query failed"}

from seed_counts import COUNTS_SQL

# ---------------------------------------------------------------- accounts
ACC = lib.read_accounts()
ACC.pop("admin", None)     # AF-040: the super admin is never handed out; a new random password at every rebuild
def pw(key):
    if key not in ACC: ACC[key] = {"password": lib.new_password(), "username": P[key]["email"]}
    return ACC[key]["password"]
def save_accounts():
    rows = []
    for k, p in P.items():
        if k in ACC: rows.append([k, ACC[k]["password"], p["email"], p["role"], p["name"]])
    lib.write_accounts(rows)
TOK = {}
def tok(key):
    if key not in TOK:
        TOK[key] = call("POST", "/auth/login", {"email": P[key]["email"], "password": pw(key)})["token"]
    return TOK[key]

def fresh_database():
    log("wiping the clone's database")
    lib.dc("stop", "backend")
    lib.dc("exec", "-T", "db", "psql", "-v", "ON_ERROR_STOP=1", "-U", "maqraa", "-d", "postgres", "-q",
           "-c", "DROP DATABASE IF EXISTS maqraa WITH (FORCE)", "-c", "CREATE DATABASE maqraa OWNER maqraa")
    lib.dc("start", "backend"); lib.wait_health()
    lib.dc("exec", "-T", "mailmock", "python", "-c", "import urllib.request as u; u.urlopen(u.Request('http://127.0.0.1:8025/api/emails', method='DELETE'))")

# ---------------------------------------------------------------- stage: start
def stage_start():
    a = P["admin"]
    lib.dc("exec", "-T", "-w", "/app", "backend", "./maqraa-backend", "create-admin", "--name", a["name"],
           "--email", a["email"], "--password", pw("admin"), capture=True)
    A = tok("admin")
    # the admin's own profile step (asked once at the first sign-in), so recordings open on the home page
    call("PUT", "/profile", {"gender": "female", "birth_year": a["birth_year"], "country": "OM", "phone": a["phone"],
                             "university_code": "a_sharqiyah"}, A)
    for code, doms in D["institution_domains"].items():
        call("PUT", f"/admin/institutions/{code}", {"email_domains": doms}, A)
    # staff: supervisors and teachers made by the admin with a password (clone only: they would use Google)
    for p in D["people"]:
        if p["role"] in ("supervisor", "teacher"):
            u = call("POST", "/users", {"name": p["first"] if p.get("fresh") else p["name"], "email": p["email"],
                                        "password": pw(p["key"]), "role": "teacher",
                                        "gender": "female", "birth_year": p["birth_year"], "country_code": "OM"}, A)
            p["id"] = u["id"]
            if p["role"] == "supervisor":
                call("PUT", f"/admin/users/{u['id']}/role", {"role": "supervisor"}, A)
    sql("UPDATE users SET email_verified_at = now() WHERE email LIKE '%@demo.example'")
    for p in D["people"]:
        if p["role"] in ("supervisor", "teacher") and not p.get("fresh"):
            profile(p, teaching=True)
        elif p.get("fresh"):        # invited staff who have not done the name and profile steps (T01, S01)
            sql(f"UPDATE users SET profile_completion_pending = true WHERE id = '{p['id']}'")
    for t in D["people"]:
        if t["role"] == "teacher" and t.get("supervisor"):
            call("PUT", f"/admin/supervision/{t['id']}", {"supervisor_id": P[t["supervisor"]]["id"]}, A)
    # places (founder's list) for every institution
    global PLACES
    PLACES = {}
    for code in ("a_sharqiyah", "utas_ibra", "chs_ibra"):
        for name in D["places"]:
            pl = call("POST", "/places", {"institution_code": code, "name_ar": name}, A)
            PLACES[(code, name)] = pl["id"]
    call("PUT", "/admin/settings", SUPPORT_BODY(), A)
    help_videos_step()
    platform_staff_step()
    save_accounts()

def profile(p, teaching=False):
    T = tok(p["key"])
    call("PUT", "/profile/name", {"first_name": p["first"], "second_name": p["second"], "third_name": p["third"],
                                  "tribe_name": p["tribe"]}, T)
    body = {"gender": "female", "birth_year": p["birth_year"], "country": "OM", "phone": p["phone"],
            "university_code": p["institution"]}
    if teaching: body["qiraat_taught"] = ["hafs_asim"]
    call("PUT", "/profile", body, T)

def platform_staff_step():
    """AF-031: the مشرفات المنصة of the data set (AF-040: four). Skipped cleanly while the build has no platform_staff role."""
    if not FEAT["af031"]:
        log("skip: مشرفات المنصة (this build has no AF-031 platform_staff role)"); return
    A = tok("admin")
    for k in [p["key"] for p in D["people"] if p["role"] == "platform_staff"]:
        p = P[k]
        u = call("POST", "/users", {"name": p["name"], "email": p["email"], "password": pw(k), "role": "teacher",
                                    "gender": "female", "birth_year": p["birth_year"], "country_code": "OM"}, A)
        p["id"] = u["id"]
        call("PUT", f"/admin/users/{u['id']}/role", {"role": "platform_staff"}, A)
        p["institution"] = "a_sharqiyah"
        sql(f"UPDATE users SET email_verified_at = now() WHERE id = '{u['id']}'")
        profile(p)

# ---------------------------------------------------------------- stage: preparing
def next_sunday(d):
    return d + dt.timedelta(days=(6 - d.weekday()) % 7 or 7)

def stage_preparing():
    A = tok("admin"); c = D["course"]
    today = dt.datetime.now(dt.timezone.utc).date()
    opens = (dt.datetime.now(dt.timezone.utc) - dt.timedelta(hours=2)).replace(minute=0, second=0, microsecond=0) + dt.timedelta(days=7)
    closes = opens + dt.timedelta(days=7, hours=15)
    start = next_sunday((closes + dt.timedelta(days=1)).date())
    weeks = c["teaching_weeks"] + 1                              # one break week inside
    end = start + dt.timedelta(weeks=weeks) - dt.timedelta(days=1)   # Saturday of the last week
    brk = start + dt.timedelta(weeks=c["break_after_week"])
    global COURSE
    # AF-049: the مقرر is a سورة (67, سورة الملك); the server derives its name («سورة الملك», shown «مقرر سورة الملك»).
    # The setting «عدد المقررات في العام» stays on one (courses.parallel off, the default).
    COURSE = call("POST", "/admin/courses", {
        "surah": COURSE_SURAH, "academic_year": c["academic_year"], "timezone": "Asia/Muscat",
        "registration_opens_at": opens.isoformat().replace("+00:00", "Z"),
        "registration_closes_at": closes.isoformat().replace("+00:00", "Z"),
        "teaching_starts_on": start.isoformat(), "teaching_ends_on": end.isoformat(),
        "default_capacity": c["capacity"], "default_duration_minutes": c["duration"],
        "breaks": [{"starts_on": brk.isoformat(), "ends_on": (brk + dt.timedelta(days=6)).isoformat(), "label": "إجازة منتصف الفصل"}]}, A)
    call("POST", f"/admin/courses/{COURSE['id']}/publish", {}, A)
    log("course", COURSE["id"], COURSE.get("name_ar"), "surah", COURSE.get("surah"), "registration", opens, "teaching", start, "to", end)
    global SERIES
    SERIES = {}
    for s in D["series"]:
        t = P[s["teacher"]]
        body = {"weekday": (s["weekday"] + 6) % 7, "start_minute": s["start_minute"],
                "delivery_mode": "in_person" if s["mode"] == "in_person" else "online", "draft": False}
        if s["mode"] == "in_person":
            body["place_id"] = PLACES[(t["institution"], s["place"])]
        r = call("POST", f"/courses/{COURSE['id']}/series", body, tok(t["key"]))
        SERIES[s["key"]] = r["id"] if "id" in r else r["series"]["id"]
        if s["capacity"] != c["capacity"]:
            call("PUT", f"/series/{SERIES[s['key']]}/capacity", {"max_students": s["capacity"]}, A)
    meet_step()

# ---------------------------------------------------------------- stage: registration
def make_students():
    A = tok("admin")
    for p in D["people"]:
        if p["role"] != "student": continue
        u = call("POST", "/users", {"name": p["first"] if p["state"] == "fresh" else p["name"], "email": p["email"],
                                    "password": pw(p["key"]), "role": "student", "gender": "female",
                                    "birth_year": p["birth_year"], "country_code": "OM"}, A)
        p["id"] = u["id"]
    # a Google sign-up arrives with a verified address; the clone's accounts are made by the admin instead
    sql("UPDATE users SET email_verified_at = now() WHERE role = 'student' AND email LIKE '%@demo.example'")
    for p in D["people"]:
        if p["role"] != "student": continue
        if p["state"] == "fresh":
            sql(f"UPDATE users SET profile_completion_pending = true WHERE id = '{p['id']}'"); continue
        profile(p)
        if p.get("uni_email"):
            # the university-mail step (a code sent to that address) done; written directly, the code goes to an
            # address on a reserved domain that cannot receive mail
            if not p.get("uni_email_unverified"):
                call("POST", f"/admin/users/{p['id']}/university-email/verify", {"email": p["uni_email"]}, A)
    save_accounts()

def subscribe(p):
    call("POST", f"/series/{SERIES[p['series']]}/subscribe", {}, tok(p["key"]))

def stage_registration():
    # let one week pass: registration opens (it was set to open a week after the snapshot "preparing")
    shift("-7 days")
    make_students()
    # seats filling: the full and the nearly full series first, then about two thirds of the others
    reg = [p for p in D["people"] if p["role"] == "student" and p.get("series")]
    first = [p for p in reg if p["series"] in ("s03", "s06")] + [p for p in reg if p["series"] not in ("s03", "s06")][::3] \
          + [p for p in reg if p["series"] not in ("s03", "s06")][1::3]
    for p in reg:
        if p.get("uni_email_unverified") and p["institution"] == "a_sharqiyah":
            p["late"] = True                 # cannot take a seat before her university mail is confirmed
    for p in first:
        if not p.get("late"): subscribe(p); p["seated"] = True

# ---------------------------------------------------------------- stage: running
LATE_CHOOSER_SERIES = "s08"
STATUS_CYCLE = ["present"] * 16 + ["late"] * 2 + ["excused", "absent"]

def hijri(d):
    """Tabular Hijri date, same arithmetic as backend/src/certificates/hijri.rs."""
    jdn = d.toordinal() + 1721425; E = 1948440
    jh = lambda y, m, dd: dd + (59 * (m - 1) + 1) // 2 + (y - 1) * 354 + (3 + 11 * y) // 30 + E - 1
    y = (30 * (jdn - E) + 10646) // 10631; m = 1
    while m < 12 and jdn >= jh(y, m + 1, 1): m += 1
    return {"y": y, "m": m, "d": jdn - jh(y, m, 1) + 1}

def course_row():
    r = sql(f"select teaching_starts_on, teaching_ends_on from courses where id = '{COURSE['id']}'", fetch=True)[0]
    return dt.date.fromisoformat(r[0]), dt.date.fromisoformat(r[1])

def jump_to(target_day_index):
    """Move the calendar (whole weeks) so that today is about target_day_index days after the first teaching day."""
    start, _ = course_row()
    today = dt.datetime.now(dt.timezone.utc).date()
    weeks = -(-((target_day_index - (today - start).days)) // 7)     # ceil
    if weeks > 0:
        shift(f"-{weeks * 7} days"); log("calendar moved", weeks, "weeks forward")
    start, end = course_row()
    log("today is day", (today - start).days, "of the course; teaching", start, "to", end)

def sessions_of(skey, where="true"):
    return sql(f"select id, scheduled_at, duration_minutes from sessions where room_id = '{SERIES[skey]}' and {where} order by scheduled_at", fetch=True)

def take_sheet(skey, sid, editor_key=None, seed=0):
    t = P[D_SERIES[skey]["teacher"]]
    sheet = call("GET", f"/sessions/{sid}/attendance-sheet", token=tok(t["key"]))
    rows = []
    for i, r in enumerate(sheet["rows"]):
        st = STATUS_CYCLE[(hash_int(r["student_id"]) + seed) % len(STATUS_CYCLE)]
        rows.append({"student_id": r["student_id"], "status": st})
    if rows:
        call("PUT", f"/sessions/{sid}/attendance-sheet", {"rows": rows, "confirm": True}, tok(editor_key or t["key"]))

def hash_int(u):
    return int(u.replace("-", "")[:8], 16)

def stage_running():
    A = tok("admin")
    reg = [p for p in D["people"] if p["role"] == "student" and p.get("series")]
    for p in reg:
        if not p.get("seated") and not p.get("late"): subscribe(p); p["seated"] = True
    # AF-050: badriya.siyabi is filmed choosing her series at "registration" (ST03, no seat there); from "running" on she
    # has a seat (taken before registration closed) and attendance, so her «ابدئي من هنا» is finished like every
    # on-camera account's. s08: her institution's online series (chs_ibra), not issued in "finished".
    b = P["badriya.siyabi"]
    if not b.get("series"):
        b["series"] = LATE_CHOOSER_SERIES; subscribe(b); b["seated"] = True
    # the year has started: today is a weekday of teaching week 7 (one break week after week 4)
    jump_to(7 * 7 + 1)
    # a late student, added by her مشرفة after her university mail was confirmed by hand
    for p in reg:
        if p.get("late"):
            t = P[D_SERIES[p["series"]]["teacher"]]
            call("POST", f"/admin/users/{p['id']}/university-email/verify", {"email": p["uni_email"]}, A)
            sup = t.get("supervisor") or "admin"
            call("POST", f"/rooms/{SERIES[p['series']]}/enrollments", {"student_id": p["id"]}, tok(sup) if sup != "admin" else A)
            p["seated"] = True; p.pop("uni_email_unverified", None)
    # one student moved by the admin to another series
    mover = next(p for p in reg if p["series"] == "s07")
    enr = sql(f"select id from enrollments where student_id = '{mover['id']}' and status = 'approved'", fetch=True)[0][0]
    call("POST", f"/rooms/{SERIES['s07']}/enrollments/{enr}/move", {"to_room_id": SERIES["s09"]}, A)
    mover["series"] = "s09"
    # titles for some حلقات of three series (past and coming)
    # AF-049: the مقرر is سورة الملك all year, so the titles stay inside it (30 آيات)
    TITLES = ["سورة الملك: الآيات ١-٥", "سورة الملك: الآيات ٦-١٠", "سورة الملك: الآيات ١١-١٤", "سورة الملك: الآيات ١٥-١٨",
              "مراجعة سورة الملك: الآيات ١-١٨", "سورة الملك: الآيات ١٩-٢٢", "سورة الملك: الآيات ٢٣-٢٦", "سورة الملك: الآيات ٢٧-٣٠"]
    for sk in ("s01", "s04", "s11"):
        ss = sessions_of(sk)[:len(TITLES)]
        call("PUT", f"/series/{SERIES[sk]}/titles", {"titles": [{"session_id": x[0], "title": TITLES[i]} for i, x in enumerate(ss)]},
             tok(D_SERIES[sk]["teacher"]))
    # attendance: every past sheet confirmed, except two left open (one a day old, one older)
    past = sql("""select s.id, r.id, s.scheduled_at from sessions s join rooms r on r.id = s.room_id
                  where r.course_id is not null and s.status::text <> 'cancelled'
                    and s.scheduled_at + make_interval(mins => s.duration_minutes) <= now() order by s.scheduled_at""", fetch=True)
    key_of = {v: k for k, v in SERIES.items()}
    now = dt.datetime.now(dt.timezone.utc)
    ended = lambda x: dt.datetime.fromisoformat(x[2].replace(" ", "T") + ("" if "+" in x[2][-6:] else "+00:00"))
    by_age = sorted(past, key=lambda x: abs((now - ended(x)).total_seconds() - 86400))
    leave_open = {by_age[0][0]}
    # not s10's: its last held sheet is the one read from Meet (on a Saturday it was also the "older" pick, 2 open not 3)
    older = [x for x in past if 3 * 86400 < (now - ended(x)).total_seconds() < 7 * 86400 and x[1] != by_age[0][1]
             and key_of[x[1]] != "s10"]
    if older: leave_open.add(older[0][0])
    not_held = [x for x in past if key_of[x[1]] == "s12"][2][0]     # one in-person حلقة that did not take place
    from_meet = meet_attendance_step(past)                          # AF-035: one s10 sheet read from Google Meet
    for i, x in enumerate(past):
        if x[0] in leave_open or x[0] == from_meet: continue
        if x[0] == not_held:
            call("POST", f"/sessions/{x[0]}/attendance-sheet/not-held", {"reason": "اعتذار الأميرة لظرف طارئ"},
                 tok(D_SERIES["s12"]["teacher"])); continue
        take_sheet(key_of[x[1]], x[0], seed=i)
    # confirmations happened a few hours after each حلقة, not today
    sql("""UPDATE sessions s SET attendance_confirmed_at = s.scheduled_at + make_interval(mins => s.duration_minutes)
              + make_interval(mins => 30 + (abs(hashtext(s.id::text)) % 900))
           WHERE attendance_confirmed_at IS NOT NULL;
           UPDATE session_attendance a SET marked_at = s.attendance_confirmed_at FROM sessions s
           WHERE s.id = a.session_id AND a.marked_at IS NOT NULL""")
    log("open sheets left:", len(leave_open), "not held: 1")
    mark_live_held()
    recitations()
    change_requests()
    templates()
    # one place change by the أميرة (students get «تغيّر المكان»)
    nxt = sessions_of("s09", "scheduled_at > now()")[0][0]
    t9 = D_SERIES["s09"]["teacher"]
    call("PUT", f"/sessions/{nxt}/place", {"place_id": PLACES[(P[t9]["institution"], "استراحة الطالبات")]}, tok(t9))
    run_jobs()

COURSE_SURAH, SURAH_AYAHS = 67, 30          # AF-049: the مقرر is سورة الملك (30 آيات)
# each s01 student moves through the سورة at her own pace over the last three held حلقات, so the series page's
# «التقدّم في السورة: الآية N من M» varies: 24, 30 (she completes it: «أتممن السورة»), 15 and 9 of 30
RECITATION_STEP = {"hajar.balushi": 8, "amal.jabri": 10, "zainab.kindi": 5, "shamsa.siyabi": 3}
# one recitation of another سورة (so «خارج المقرر» shows): hajar (the filmed student) and zainab, سورة القلم 1..8
OUTSIDE = {"hajar.balushi": (68, 1, 8, "good"), "zainab.kindi": (68, 1, 6, "excellent")}

def mark_live_held():
    """A حلقة in the Afifa room becomes 'completed' when its أميرة ends it live (session_life.rs); the seed takes the
    sheets without going live, so every past حلقة of an online Afifa-room series (venue livekit) is marked held live
    here, as it would be on the platform: started at its time, completed. Without this the مشرفة's cards read
    «لم تعقد حلقة بعد» at week 7. In-person and Google Meet حلقات stay 'scheduled': the product never completes them
    (noticed 2026-12-17, AF-033 R; reported, not changed)."""
    n = sql("""WITH u AS (UPDATE sessions s SET status = 'completed', started_at = COALESCE(s.started_at, s.scheduled_at + interval '2 minutes')
               FROM rooms r WHERE r.id = s.room_id AND r.course_id IS NOT NULL AND r.delivery_mode::text = 'online'
                 AND r.venue::text = 'livekit' AND s.status::text = 'scheduled'
                 AND s.scheduled_at + make_interval(mins => s.duration_minutes) <= now() RETURNING 1)
               SELECT count(*) FROM u""", fetch=True)[0][0]
    log("حلقات in the Afifa room marked held live:", n)

def recitations():
    """Recitation records with grades and corrections in the featured series s01 (أميرة amira1). AF-049: every آية
    inside 1..30 (سورة الملك has 30); every s01 student graded in the مقرر's سورة."""
    t = tok("amira1")
    studs = [p for p in D["people"] if p.get("series") == "s01" and p.get("seated")]
    past = sessions_of("s01", "attendance_confirmed_at is not null")[-3:]
    GR = ["excellent", "good", "needs_work", "good", "excellent", "weak"]
    clamp = lambda x: max(1, min(SURAH_AYAHS, x))
    def at_session(rid, sid, minutes):      # recorded during that حلقة, not today
        sql(f"UPDATE recitations SET created_at = (select scheduled_at from sessions where id = '{sid}') + interval '{minutes} minutes' WHERE id = '{rid}'")
    for si, (sid, _, _) in enumerate(past):
        for j, p in enumerate(studs):
            step = RECITATION_STEP.get(p["key"], 4 + j)
            a = clamp(1 + step * si); e = clamp(a + step - 1)
            r = call("POST", "/recitations", {"student_id": p["id"], "room_id": SERIES["s01"], "surah": COURSE_SURAH,
                     "ayah_start": a, "ayah_end": e, "grade": GR[(si + j) % len(GR)], "teacher_notes": "أحسنتِ، انتبهي للمدود.",
                     "turn_type": "dars"}, t)
            at_session(r["id"], sid, 10 + 5 * j)
            if (si + j) % 2 == 0:
                call("POST", "/error-annotations", {"recitation_id": r["id"], "surah": COURSE_SURAH, "ayah": clamp(min(e, a + 1)),
                     "word_position": 2, "error_severity": "khafi", "error_category": "madd", "teacher_comment": "مدّ طبيعي بحركتين"}, t)
            if (si + j) % 3 == 0:
                call("POST", "/error-annotations", {"recitation_id": r["id"], "surah": COURSE_SURAH, "ayah": clamp(e),
                     "word_position": 1, "error_severity": "jali", "error_category": "haraka", "teacher_comment": "ضمّة لا فتحة"}, t)
    sid = past[-1][0]
    for j, p in enumerate(studs):
        if p["key"] not in OUTSIDE: continue
        su, a, e, g = OUTSIDE[p["key"]]
        r = call("POST", "/recitations", {"student_id": p["id"], "room_id": SERIES["s01"], "surah": su, "ayah_start": a,
                 "ayah_end": e, "grade": g, "teacher_notes": "مراجعة من سورة القلم، أحسنتِ.", "turn_type": "dars"}, t)
        at_session(r["id"], sid, 40 + 3 * j)
    bad = sql(f"select count(*) from recitations where surah = {COURSE_SURAH} and (ayah_start not between 1 and {SURAH_AYAHS} "
              f"or ayah_end not between 1 and {SURAH_AYAHS})", fetch=True)[0][0]
    if bad != "0": sys.exit(f"recitations of {COURSE_SURAH} outside 1..{SURAH_AYAHS}: {bad}")

def change_requests():
    A = tok("admin")
    call("PUT", "/admin/role-settings", {"key": "teacher_change_series_time", "enabled": True}, A)
    start, _ = course_row()
    now = dt.datetime.now(dt.timezone.utc)
    week = (now.date() - start).days // 7
    # 1) pending: move one حلقة later the same course week (any series with a حلقة still ahead this week)
    done = False
    for sk in ("s04", "s07", "s11", "s05", "s02", "s01"):     # s01 last: ./reset.sh --live s01 moves its next حلقة
        for sid, at, dur in sessions_of(sk, "scheduled_at > now() + interval '3 hours'"):
            d = dt.datetime.fromisoformat(at.replace(" ", "T")).date() if "T" in at or " " in at else None
            local = sql(f"select (scheduled_at at time zone 'Asia/Muscat')::date, extract(hour from scheduled_at at time zone 'Asia/Muscat')*60 + extract(minute from scheduled_at at time zone 'Asia/Muscat') from sessions where id = '{sid}'", fetch=True)[0]
            ld = dt.date.fromisoformat(local[0])     # same day, 90 minutes later: always inside its own course week
            r = call("POST", f"/sessions/{sid}/change-requests", {"kind": "time", "proposed_date": ld.isoformat(),
                     "proposed_start_minute": int(float(local[1])) + 90, "reason": "موعد اختبار في الجامعة يتعارض مع الحلقة"},
                     tok(D_SERIES[sk]["teacher"]), ok_codes=(400, 409))
            if "_status" not in r: done = True; log("pending change request: one حلقة of", sk)
            break
        if done: break
    if not done: sys.exit("no حلقة found for the one-time move request")
    # 2) pending: a whole series to another day
    call("POST", f"/series/{SERIES['s04']}/change-requests", {"proposed_weekday": 1, "proposed_start_minute": 17 * 60,
         "reason": "تغيّر جدول محاضراتي في الفصل الثاني"}, tok("amira3"))
    # 3) decided: cancelling a coming حلقة, rejected by her مشرفة with a note
    sid = sessions_of("s07", "scheduled_at > now() + interval '7 days'")[0][0]
    r = call("POST", f"/sessions/{sid}/change-requests", {"kind": "cancel", "reason": "سفر عائلي"}, tok(D_SERIES["s07"]["teacher"]))
    call("POST", f"/change-requests/{r['id']}/reject", {"note": "نقترح نقل الحلقة بدل إلغائها، تواصلي معي"},
         tok(P[D_SERIES["s07"]["teacher"]]["supervisor"]))

def templates():
    A = tok("admin")
    T = {}
    for key, starter, name, kind in [("classic", "classic", "شهادة حضور مقرر عفيفة", "attendance"),
                                     ("modern", "modern", "شهادة إتمام", "completion"),
                                     ("draft", "modern", "شهادة شكر وتقدير (مسودة)", "appreciation")]:
        t = call("POST", "/certificate-templates/from-starter", {"starter": starter, "name": name, "kind": kind}, A)
        T[key] = t["id"]
        if key != "draft": call("POST", f"/certificate-templates/{t['id']}/publish", {}, A)
    global TEMPLATES; TEMPLATES = T

# ---------------------------------------------------------------- stage: finished
# attendance certificates are issued for these series; s07 (Tuesday 17:30, S08 issues it on camera) is left out.
# AF-047: HELD_SERIES's certificates stay held (P12 shows the held filter and «تسليم»), the others are handed over.
ISSUED_SERIES = ("s01", "s03", "s04", "s11", "s12")
HELD_SERIES = "s04"
def stage_finished():
    A = tok("admin")
    start, end = course_row()
    jump_to((end - start).days + 3)          # the last teaching week has passed
    open_ = sql("""select s.id, r.id from sessions s join rooms r on r.id = s.room_id
                   where r.course_id is not null and s.status::text <> 'cancelled' and s.attendance_confirmed_at is null
                     and s.scheduled_at + make_interval(mins => s.duration_minutes) <= now() order by s.scheduled_at""", fetch=True)
    key_of = {v: k for k, v in SERIES.items()}
    for i, (sid, rid) in enumerate(open_):
        take_sheet(key_of[rid], sid, seed=1000 + i)
    sql("""UPDATE sessions s SET attendance_confirmed_at = s.scheduled_at + make_interval(mins => s.duration_minutes)
              + make_interval(mins => 30 + (abs(hashtext(s.id::text)) % 900))
           WHERE attendance_confirmed_at > s.scheduled_at + make_interval(mins => s.duration_minutes) + interval '1 day';
           UPDATE session_attendance a SET marked_at = s.attendance_confirmed_at FROM sessions s
           WHERE s.id = a.session_id AND a.marked_at IS NOT NULL""")
    log("sheets confirmed now:", len(open_))
    mark_live_held()
    today = dt.datetime.now(dt.timezone(dt.timedelta(hours=4))).date()
    issued = []
    for sk in ISSUED_SERIES:
        studs = [p["id"] for p in D["people"] if p.get("series") == sk and p.get("seated")]
        # AF-049 A5: no «الإنجاز» sent, so the server fills its default from the مقرر («مقرر سورة الملك …»).
        # AF-047: issued held (no "release"); handed over below.
        body = {"template_id": TEMPLATES["classic"], "room_id": SERIES[sk], "issued_on": today.isoformat(), "hijri": hijri(today),
                "students": [{"id": i} for i in studs], "send_email": True}
        r = call("POST", "/certificates", body, A, ok_codes=(409,))
        if isinstance(r, dict) and r.get("_status") == 409:
            low = json.loads(r["_body"]).get("students") or []
            low = [x["id"] if isinstance(x, dict) else x for x in low]
            body["students"] = [{"id": i} for i in studs if i not in low]
            log(sk, "below the required attendance:", len(low))
            r = call("POST", "/certificates", body, A) if body["students"] else []
        issued += r
    log("certificates issued (held):", len(issued))
    # AF-047: hand over («تسليم», POST /certificates/release by series) every series' certificates except HELD_SERIES's,
    # so the staff videos can show held ones and the hand-over; s07 (Tuesday 17:30, S08's) stays not issued at all
    for sk in ISSUED_SERIES:
        if sk == HELD_SERIES: continue
        r = call("POST", "/certificates/release", {"room_id": SERIES[sk], "send_email": True}, A)
        log("handed over", sk, r if not isinstance(r, dict) else {k: v for k, v in r.items() if not isinstance(v, list)})
        drain_mail()                              # at most 40 certificate e-mails may wait at once
    # one revoked (issued to the wrong series), handed over before; one handed over and not yet opened by its student;
    # neither is hajar.balushi's (ST09 films her handed-over certificate)
    by_student = {c["student_id"]: c for c in issued}
    revoked, unopened = by_student[P["amal.jabri"]["id"]], by_student[P["zainab.kindi"]["id"]]
    call("POST", f"/certificates/{revoked['id']}/revoke", {"reason": "صدرت باسم حلقات غير صحيحة"}, A)
    sql(f"""UPDATE certificates SET seen_at = greatest(created_at, released_at) + make_interval(mins => 60 + abs(hashtext(id::text)) % 2000)
            WHERE status = 'issued' AND released_at IS NOT NULL AND id <> '{unopened['id']}'""")
    st = sql("""select count(*) filter (where status = 'issued'), count(*) filter (where status = 'issued' and released_at is not null),
                count(*) filter (where status = 'issued' and released_at is null), count(*) filter (where status = 'revoked'),
                count(*) filter (where status = 'issued' and released_at is not null and seen_at is null) from certificates""", fetch=True)[0]
    log("certificates: issued", st[0], "handed over", st[1], "held", st[2], "revoked", st[3], "handed over not opened", st[4])
    h = sql(f"select count(*) from certificates where student_id = '{P['hajar.balushi']['id']}' and status = 'issued' and released_at is not null", fetch=True)[0][0]
    if h == "0": sys.exit("hajar.balushi has no handed-over certificate")
    run_jobs()

# AF-040: certificates already exist at "running" on the practice site (the clone has them only at "finished"):
# attendance certificates of s11 handed over («شهاداتي» shows one to its students) and of s12 still held (to practise
# «تسليم»). Issuing needs no finished course, only the required attendance, so more can be issued on the site.
PRACTICE_CERT_SERIES = {"s11": True, "s12": False}     # series -> hand over
def practice_certificates():
    A = tok("admin")
    today = dt.datetime.now(dt.timezone(dt.timedelta(hours=4))).date()
    for sk, release in PRACTICE_CERT_SERIES.items():
        studs = [p["id"] for p in D["people"] if p.get("series") == sk and p.get("seated")]
        body = {"template_id": TEMPLATES["classic"], "room_id": SERIES[sk], "issued_on": today.isoformat(), "hijri": hijri(today),
                "students": [{"id": i} for i in studs], "send_email": True}
        r = call("POST", "/certificates", body, A, ok_codes=(409,))
        if isinstance(r, dict) and r.get("_status") == 409:
            low = json.loads(r["_body"]).get("students") or []
            low = [x["id"] if isinstance(x, dict) else x for x in low]
            body["students"] = [{"id": i} for i in studs if i not in low]
            r = call("POST", "/certificates", body, A) if body["students"] else []
        log("practice certificates", sk, "issued:", len(r) if isinstance(r, list) else r)
        if release and r:
            call("POST", "/certificates/release", {"room_id": SERIES[sk], "send_email": True}, A)
            drain_mail()

def run_jobs(at=None):
    args = ["exec", "-T", "-w", "/app", "backend", "./maqraa-backend", "run-jobs"] + (["--now", at] if at else [])
    r = lib.dc(*args, capture=True); log("run-jobs:", (r.stdout or r.stderr).strip()[-300:])

# AF-030 pasted-link way: the أميرة pastes a Meet link on her series' page. The links are invented (pattern
# abc-defg-hij); the clone's backend has no internet route, and Google's pages are never filmed.
MEET_LINKS = {"s05": "https://meet.google.com/afy-demo-one", "s08": "https://meet.google.com/afy-demo-two",
              "s10": "https://meet.google.com/afy-demo-thr"}
# AF-035 (AF-041): the series whose Meet room Afifa makes in Google (the clone's fake Google), and the أميرات connected
# to Google for Meet: s10's أميرة, and amira1, who is filmed in the أميرة videos (T05 shows the three ways on her series).
SYSTEM_MEET = "s10"
MEET_TESTERS = ("amira1", "amira8")

def google_sub(key):
    """An invented Google account id (21 digits, like Google's), fixed per person so every seed gives the same."""
    return "1077" + str(int.from_bytes(key.encode(), "big") % 10 ** 17).zfill(17)

def meet_step():
    """AF-030: three series delivered by Google Meet. s05 and s08 with pasted invented links; s10 with the room Afifa
    makes in Google (AF-035) when the build has it, else a pasted link too. Skipped while the build has no join link."""
    if not FEAT["af030"]:
        log("skip: Google Meet series and join links (this build has no AF-030); s05, s08, s10 stay online in the Afifa room")
        return
    system = FEAT.get("af035")
    if system:
        # the super admin lets the test accounts make Meet rooms (production ships with this off), then each أميرة
        # connects her Google account (the fake Google answers the code exchange with the account set just before)
        A = tok("admin")
        fake("/_fake/reset", {})      # the database was wiped: rooms and meetings of an earlier seed belong to nothing
        # meet_attendance_auto_close_hours 0 (never; production keeps the default 48): s10's last held حلقة is up to a
        # week old on the recording day, and its sheet read from Meet must stay open for P21 to sort out
        call("PUT", "/admin/settings", {"meet_auto_mode": "testers", "meet_attendance_auto_close_hours": 0}, A)
        call("PUT", "/admin/google/testers", {"user_ids": [P[k]["id"] for k in MEET_TESTERS]}, A)
        for k in MEET_TESTERS:
            fake("/_fake/identity", {"sub": google_sub(k), "email": P[k]["email"]})
            # the browser's request carries this header (the backend's guard against a cross-site form post)
            call("POST", "/google/connect", {"code": f"guide-{k}", "purpose": "meet"}, tok(k),
                 headers={"x-requested-with": "XMLHttpRequest"})
            log("Google connected for Meet (fake Google):", k)
    else:
        log("this build has no AF-035: s10 gets a pasted link like s05 and s08")
    for sk, link in MEET_LINKS.items():
        if D_SERIES[sk].get("mode") != "meet": continue
        t = D_SERIES[sk]["teacher"]
        if system and sk == SYSTEM_MEET:
            call("POST", f"/rooms/{SERIES[sk]}/meet-space", {}, tok(t))
            r = call("PUT", f"/rooms/{SERIES[sk]}/venue", {"venue": "google_meet"}, tok(t))
            made = sql(f"select meeting_uri from meet_spaces where room_id = '{SERIES[sk]}' and state = 'active'", fetch=True)
            log("Google Meet (room made by Afifa)", sk, r.get("venue") if isinstance(r, dict) else r, made)
            continue
        try:
            r = call("PUT", f"/rooms/{SERIES[sk]}/venue", {"venue": "google_meet", "meet_link": link}, tok(t))
        except lib.ApiError as e:
            log("venue as the أميرة refused, trying as admin:", e)
            r = call("PUT", f"/rooms/{SERIES[sk]}/venue", {"venue": "google_meet", "meet_link": link}, tok("admin"))
        log("Google Meet (pasted link)", sk, r.get("venue") if isinstance(r, dict) else r)

def meet_attendance_step(past):
    """AF-035 (AF-041): the last held حلقة of s10 (room made by Afifa) gets its attendance from Google Meet. The fake
    Google is given the meeting: the أميرة, two students on time and one late (recognised by their Google accounts),
    and two the system cannot place (a guest without an account, and the fourth student signed in with another
    account). Then the أميرة presses «أعيدي الجلب». The sheet stays open with those two for her to sort out.
    Returns the حلقة's id so the seed does not also fill its sheet by hand."""
    if not FEAT.get("af035") or not FEAT["af030"]:
        return None
    room = SERIES[SYSTEM_MEET]
    mine = [x for x in past if x[1] == room]
    if not mine:
        log("no held حلقة of", SYSTEM_MEET, "yet: no Meet attendance"); return None
    sid = mine[-1][0]
    at, minutes = sql(f"select to_char(scheduled_at at time zone 'utc','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), duration_minutes "
                      f"from sessions where id = '{sid}'", fetch=True)[0]
    start = dt.datetime.fromisoformat(at.replace("Z", "+00:00")); minutes = int(minutes)
    t = lambda m: (start + dt.timedelta(minutes=m)).strftime("%Y-%m-%dT%H:%M:%SZ")
    space = sql(f"select space_name from meet_spaces where room_id = '{room}' and state = 'active' limit 1", fetch=True)[0][0]
    teacher = D_SERIES[SYSTEM_MEET]["teacher"]
    studs = sorted((p for p in D["people"] if p.get("series") == SYSTEM_MEET and p.get("seated")), key=lambda p: p["key"])
    known, other = studs[:3], studs[3:]
    for p in known:     # students sign in to Afifa with Google: their Google account is on their user
        sql(f"UPDATE users SET google_sub = '{google_sub(p['key'])}' WHERE id = '{p['id']}'")
    parts = [{"kind": "signed_in", "user": "users/" + google_sub(teacher), "display_name": P[teacher]["name"],
              "sessions": [[t(-4), t(minutes)]]}]
    for i, p in enumerate(known):
        come = 22 if i == 2 else 1 + i            # the third comes 22 minutes late
        parts.append({"kind": "signed_in", "user": "users/" + google_sub(p["key"]), "display_name": p["name"],
                      "sessions": [[t(come), t(minutes - 1)]]})
    parts.append({"kind": "anonymous", "display_name": "أم سلمى", "sessions": [[t(5), t(minutes - 3)]]})
    for p in other:     # signed in with a second Google account the system does not know
        parts.append({"kind": "signed_in", "user": "users/" + google_sub(p["key"] + ".2"), "display_name": p["first"],
                      "sessions": [[t(2), t(minutes - 2)]]})
    fake("/_fake/conference", {"space": space, "start": t(-4), "end": t(minutes), "participants": parts})
    sheet = call("POST", f"/sessions/{sid}/meet-attendance/refetch", {}, tok(teacher))
    st = sql(f"select meet_attendance_state, attendance_confirmed_at is not null from sessions where id = '{sid}'", fetch=True)
    log("Meet attendance read for", SYSTEM_MEET, sid, "state/confirmed:", st,
        "participants:", sql(f"select matched_as, count(*) from meet_participants where session_id = '{sid}' group by 1", fetch=True),
        "sheet keys:", sorted(sheet)[:8] if isinstance(sheet, dict) else sheet)
    return sid

def help_videos_step():
    """AF-042 as on production: the catalogue outputs/AF-042/help-videos.json imported through the product's admin
    import (54 entries: 51 published, T14, S08, P12 hidden); the files are the read-only mount /app/help-videos."""
    # AF-040: the catalogue file is copied to state/ at install (not in git); the files are production's, read-only
    path = os.path.join(lib.STATE, "help-videos.json")
    if not os.path.exists(path):
        log("skip: no help-video catalogue at", path); return
    cat = json.load(open(path, encoding="utf-8"))
    af053_catalogue(cat)
    r = call("POST", "/admin/help-videos/import", cat, tok("admin"))
    st = sql("select status::text, count(*) from help_videos group by 1 order by 1", fetch=True)
    log("help videos imported:", {k: len(v) for k, v in r.items() if isinstance(v, list)}, "by status:", st)
    if r.get("file_missing"): log("WARNING help video files missing:", r["file_missing"])

# AF-053 (wording): until outputs/AF-042/help-videos.json is regenerated with the new texts (the re-film's job), the
# clone imports a copy with the texts proposed in plans/AF-053-notes.md section 4. Only a field that still holds an old
# word is replaced, so this does nothing once the file is clean. The file itself is not changed.
OLD_WORDS = re.compile(r"سلسل|سلاسل|حص[ةص]|جلس[ةت]|اختاري حلقتك")
AF053_TEXTS = {
    "P07": {"title_ar": "الحلقات والأماكن",
            "summary_ar": "تتابعين من صفحة المقرر الحلقات التي أضافتها الأميرات، وتضيفين حلقات لأميرة، ومكانًا للحلقات الحضورية."},
    "S04": {"title_ar": "إضافة حلقات لأميرة وتعديلها",
            "summary_ar": "تضيفين حلقات لأميرة بعد فتح التسجيل، وتغيّرين يومها ووقتها."},
    "ST03": {"title_ar": "«اختاري حلقاتكِ»",
             "summary_ar": "تختارين حلقاتكِ حين يُفتح التسجيل وتشتركين فيها، وتعرفين كيف تنتقلين إلى حلقات أخرى أو تغادرينها."},
    "T03": {"title_ar": "«أضيفي حلقاتكِ»: حلقات عن بُعد",
            "summary_ar": "تضيفين حلقاتكِ عن بُعد بيومها ووقتها ومدتها، ثم تجدين رابط الانضمام الذي ترسلينه لطالباتكِ."},
    "T04": {"title_ar": "حلقات حضورية واختيار المكان",
            "summary_ar": "تضيفين حلقات حضورية وتختارين مكانها، وتعرفين كيف تغيّرين المكان لكل الحلقات القادمة أو لحلقة واحدة."},
    "T11": {"summary_ar": "تطلبين نقل حلقة إلى موعد آخر أو إلغاءها، وتتابعين طلبكِ في «طلباتي» أو تسحبينه، وتعرفين كيف تطلبين تغيير موعد الحلقات كلها."},
    "S02": {"summary_ar": "تفتحين صفحة الأميرة من «أميراتي» وترين حلقاتها وطالباتها، وتستمعين إلى حلقتها المباشرة."},
    "S05": {"summary_ar": "ترفعين عدد مقاعد الحلقات، وتضيفين طالبة متأخرة، وتنقلين طالبة إلى حلقات أخرى."},
    "S07": {"summary_ar": "تقرّرين في طلبات أميراتكِ لنقل حلقة أو نقل الحلقات كلها أو إلغاء حلقة: تعاينين الطلب، ثم توافقين أو ترفضين مع ذكر السبب."},
    "S08": {"summary_ar": "تصدرين شهادات الحضور لطالبات أميراتكِ بعد نهاية المقرر: القالب والحلقات والطالبات، والإنجاز المقترح من المقرر، ثم المعاينة والإصدار، ثم تسليمها للطالبات."},
    "S09": {"summary_ar": "تتابعين حلقات أميراتكِ في العام الدراسي: ما يحتاج متابعة، وحلقات كل أميرة ومواعيدها ومقاعدها، وتفتحين صفحة الأميرة منها."},
    "P08": {"summary_ar": "تتابعين التسجيل المفتوح، وترفعين مقاعد حلقات ممتلئة، وتضيفين طالبة متأخرة، وتنقلين طالبة إلى حلقات أخرى."},
    "P10": {"summary_ar": "تراجعين طلبات نقل حلقة أو نقل الحلقات كلها أو الإلغاء، فتوافقين أو ترفضين مع السبب، وتعرفين أين تجدين صلاحيات الأدوار."},
    "P14": {"summary_ar": "تضبطين زر الدعم، وتعرفين أين تحلّين أكثر المشكلات: الدخول، ورمز البريد الجامعي، والتسجيل في حلقات خطأ، والصوت."},
    "P17": {"summary_ar": "ترين المنصة كما تراها الأميرة: صفحتها الرئيسية، وقائمتها القصيرة، وحلقاتها وحدودها."},
    "P18": {"summary_ar": "ترين المنصة كما تراها الطالبة: إنشاء حسابها، وصفحتها الرئيسية، وصفحة الانضمام، و«اختاري حلقاتكِ»، و«شهاداتي»."},
    "P20": {"summary_ar": "تؤرشفين مقرر العام المنتهي، ثم تبدئين «إعداد العام القادم» من مقرر العام الماضي بمواعيده وقيمه وحلقاته."},
    "P21": {"summary_ar": "تتعرفين على رابط الانضمام الثابت للحلقات، وطرق عقد الحلقة، وما يُسجَّل من الحضور في كل طريقة ومنها Google Meet."},
}
KEYWORD_SWAPS = [("سلاسل حلقاتي", "حلقاتي"), ("إضافة سلسلة", "إضافة حلقات"), ("سلسلة جديدة", "حلقات جديدة"),
                 ("سلسلة ممتلئة", "حلقات ممتلئة"), ("سلسلة حضورية", "حلقات حضورية"), ("السلاسل", "الحلقات"),
                 ("سلاسل", "حلقات"), ("سلسلة", "حلقات")]

def af053_catalogue(cat):
    changed = []
    for v in cat["videos"]:
        for field, text in AF053_TEXTS.get(v["code"], {}).items():
            if OLD_WORDS.search(v.get(field) or ""):
                v[field] = text; changed.append(f"{v['code']}.{field}")
        kw = v.get("keywords") or ""
        if OLD_WORDS.search(kw):
            for a, b in KEYWORD_SWAPS: kw = kw.replace(a, b)
            out = []
            for k in (x.strip() for x in kw.split(",")):
                if k and k not in out: out.append(k)
            v["keywords"] = ", ".join(out); changed.append(f"{v['code']}.keywords")
    left = [f"{v['code']}.{f}" for v in cat["videos"] for f in ("title_ar", "summary_ar", "keywords", "staff_note")
            if OLD_WORDS.search(str(v.get(f) or ""))]
    log("AF-053 catalogue texts applied in the clone:", len(changed), changed)
    if left: sys.exit(f"old words left in the help-video catalogue: {left}")

SUPPORT_BODY = lambda: {"support_enabled": True, "support_whatsapp": D["support"]["whatsapp"], "support_email": D["support"]["email"]}

if __name__ == "__main__":
    # AF-040: no Google on the practice site (no fake Google either): s10 gets a pasted link like s05 and s08
    FEAT = dict(features(), af035=False)
    log("features", FEAT, "image", os.environ.get("PRACTICE_IMAGE"))
    fresh_database()
    FEAT = dict(features(), af035=False)
    stage_start()
    snapshot("start")
    stage_preparing()
    snapshot("preparing")
    stage_registration()
    snapshot("registration")
    stage_running()
    import guidance_check
    guidance_check.report(lambda k: tok(k), log)
    practice_certificates()          # AF-040
    snapshot("running")
    stage_finished()
    log("courses:", sql("select name_ar, surah, academic_year from courses", fetch=True),
        "setting courses.parallel:", sql("select value from app_settings where key = 'courses.parallel'", fetch=True) or "unset (off)")
    snapshot("finished")
