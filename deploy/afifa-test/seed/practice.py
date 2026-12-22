# AF-040 practice site: the handed-out accounts, the start page and the practice حلقات. Run by afifa-test.sh.
#   python practice.py accounts   make the handed-out accounts' passwords once (one per set), into accounts.tsv
#                                 (mode 600); prints counts only, never a password
#   python practice.py pages      write site/start.html (names and sign-in addresses by set; no password)
#   python practice.py slots      keep a حلقة of each practice group (P1, P2, P3) startable within 15 minutes
#   python practice.py export     the private account list (with passwords) on stdout: redirect it to a private file
import datetime as dt, html, json, os, secrets, sys
import lib

SETS = json.load(open(os.path.join(lib.HERE, "practice_sets.json"), encoding="utf-8"))
D = json.load(open(os.path.join(lib.HERE, "dataset.json"), encoding="utf-8"))
P = {p["key"]: p for p in D["people"]}
ROLE_AR = {"platform_staff": "مشرفة المنصة", "supervisor": "مشرفة الأميرات", "teacher": "أميرة", "student": "طالبة"}


def handed_out():
    """(set, seat label, key) for every handed-out account, in the order of the sheet."""
    out = []
    for s in SETS["sets"]:
        if s["platform_staff"]: out.append((s, "مشرفة المنصة", s["platform_staff"]))
        if s["supervisor"]: out.append((s, "مشرفة الأميرات", s["supervisor"]))
        if s["teacher"]: out.append((s, f"أميرة حلقات {s['group']}", s["teacher"]))
        for g, k in s["students"].items(): out.append((s, f"طالبة في حلقات {g}", k))
    return out


def accounts():
    have = lib.read_accounts()
    rows = {k: [k, v["password"], v["username"], P[k]["role"] if k in P else "", P[k]["name"] if k in P else ""]
            for k, v in have.items()}
    made = 0
    for s in SETS["sets"]:
        keys = [k for (ss, _, k) in handed_out() if ss is s]
        missing = [k for k in keys if k not in rows]
        if not missing: continue
        # one password per set: the one already used by the set, or a new one
        pw = next((rows[k][1] for k in keys if k in rows), None) or ("Tadrib-" + secrets.token_urlsafe(9))
        for k in missing:
            p = P[k]; rows[k] = [k, pw, p["email"], p["role"], p["name"]]; made += 1
    lib.write_accounts(list(rows.values()))
    os.chmod(lib.ACCOUNTS, 0o600)
    print(f"accounts.tsv: {len(rows)} accounts, {made} new handed-out ones, {len(handed_out())} handed out in {len(SETS['sets'])} sets")


def pages():
    rows = []
    for s in SETS["sets"]:
        body = "".join(
            f"<tr><td>{html.escape(seat)}</td><td>{html.escape(P[k]['name'])}</td>"
            f"<td><code dir=\"ltr\">{html.escape(P[k]['email'])}</code> "
            f"<button type=\"button\" data-copy=\"{html.escape(P[k]['email'])}\">نسخ</button></td></tr>"
            for (ss, seat, k) in handed_out() if ss is s)
        rows.append(f"<section><h2>{html.escape(s['label'])}</h2><table><tr><th>المقعد</th><th>الاسم</th>"
                    f"<th>عنوان الدخول</th></tr>{body}</table></section>")
    groups = []
    for g, sk in SETS["groups"].items():
        t = next((s["teacher"] for s in SETS["sets"] if s["group"] == g), None)
        groups.append(f"<li><b>حلقات {g}</b>: الأميرة {html.escape(P[t]['name']) if t else '-'}</li>")
    tpl = open(os.path.join(lib.GUIDE, "site", "start.template.html"), encoding="utf-8").read()
    out = tpl.replace("{{SETS}}", "\n".join(rows)).replace("{{GROUPS}}", "\n".join(groups))
    path = os.path.join(lib.GUIDE, "site", "start.html")
    with open(path + ".new", "w", encoding="utf-8", newline="\n") as f: f.write(out)
    os.replace(path + ".new", path)
    print("site/start.html written:", len(handed_out()), "accounts listed (no password)")


def export():
    have = lib.read_accounts()
    print("# AF-040 practice site test.afifa.om: the handed-out accounts. PRIVATE (passwords). Never commit, never paste")
    print("# into a chat or a shared document; hand each مشرفة only her own set. Sign in at https://test.afifa.om/staff-login")
    print("# after opening the access link once on each device.")
    for s in SETS["sets"]:
        keys = [(seat, k) for (ss, seat, k) in handed_out() if ss is s]
        print(f"\n== {s['label']} (set {s['set']})   password of this set: {have[keys[0][1]]['password']}")
        for seat, k in keys:
            print(f"{seat}\t{P[k]['email']}\t{P[k]['name']}")


def slots():
    """Each practice group always has a حلقة that can be started now: if none of its حلقات is running or due within
    15 minutes (and still has 10 minutes left), one حلقة is moved to the next quarter hour. The same moved حلقة is
    moved again while it has never been started, so an unused group spends one حلقة a day, not one an hour. Moving a
    later حلقة of the year is harmless here: the whole database is rebuilt every night."""
    meta_path = os.path.join(lib.STATE, "snapshots", "running.json")
    if not os.path.exists(meta_path): print("slots: no running snapshot yet"); return
    series = json.load(open(meta_path, encoding="utf-8"))["series"]
    moved = 0
    for g, sk in SETS["groups"].items():
        room = series[sk]
        busy = lib.sql(f"""select count(*) from sessions where room_id = '{room}' and (status::text = 'in_progress' or
                 (status::text = 'scheduled' and scheduled_at <= now() + interval '15 minutes'
                  and scheduled_at + make_interval(mins => duration_minutes) > now() + interval '10 minutes'))""", fetch=True)[0][0]
        if busy != "0": continue
        mark = os.path.join(lib.STATE, f"slot-{g}.id")
        sid = open(mark).read().strip() if os.path.exists(mark) else ""
        ok = sid and lib.sql(f"""select count(*) from sessions where id = '{sid}' and room_id = '{room}'
                 and status::text = 'scheduled' and attendance_confirmed_at is null""", fetch=True)[0][0] == "1"
        if not ok:
            r = lib.sql(f"""select id from sessions where room_id = '{room}' and status::text = 'scheduled'
                 and scheduled_at > now() + interval '15 minutes' order by scheduled_at limit 1""", fetch=True)
            if not r: print(f"slots: {g} has no حلقة left to move"); continue
            sid = r[0][0]
        at = lib.sql(f"""update sessions set scheduled_at = date_trunc('hour', now())
                   + make_interval(mins => (ceil(extract(minute from now()) / 15) * 15)::int)
                 where id = '{sid}' returning to_char(scheduled_at at time zone 'Asia/Muscat', 'YYYY-MM-DD HH24:MI')""", fetch=True)
        with open(mark, "w") as f: f.write(sid); moved += 1
        print(f"slots: {g} ({sk}) حلقة {sid} now at {at[0][0] if at else '?'} Muscat")
    if not moved:
        print(dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"), "slots: every practice group has a حلقة ready")


if __name__ == "__main__":
    {"accounts": accounts, "pages": pages, "slots": slots, "export": export}[sys.argv[1]]()
