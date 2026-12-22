# AF-040 practice site: mail stand-in for the Resend HTTP API (copied from the AF-032 recording clone).
# Served under MAIL_PREFIX (/mail) by the practice site's Caddy, read only. Nothing leaves the machine.
# POST /emails, /emails/batch  store the message (the backend's Resend client posts here; nothing leaves the machine)
# GET  /                       list (RTL)          GET /m/<id>   the message's own HTML, as the recipient would see it
# GET  /latest?to=<address>    redirect to the newest message to that address (for scenes)
# GET  /api/emails             JSON                DELETE /api/emails  empty the store (reset; blocked from the browser by Caddy)
import json, os, re, threading, uuid, datetime, html
from urllib.parse import urlparse, parse_qs
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
STORE = os.environ.get("STORE", "/data/emails.json")
lock = threading.Lock()
def load():
    try:
        with open(STORE, encoding="utf-8") as f: return json.load(f)
    except Exception: return []
def save(items):
    with open(STORE, "w", encoding="utf-8") as f: json.dump(items, f, ensure_ascii=False)
CLONE = os.environ.get("CLONE_SITE", "http://localhost:3500/")
PREFIX = os.environ.get("MAIL_PREFIX", "").rstrip("/")
IMG_ORIGIN = re.compile(r"""<img\b[^>]*?\bsrc\s*=\s*["'](https://[^/"']+/)""", re.I)
def to_clone(body):
    for origin in set(IMG_ORIGIN.findall(body)):
        body = body.replace(origin, CLONE)
    return body
def recipients(it):
    to = it.get("to")
    return [t.lower() for t in (to if isinstance(to, list) else [to]) if t]
class H(BaseHTTPRequestHandler):
    def _send(self, code, body, ctype="application/json", extra=None):
        b = body.encode("utf-8") if isinstance(body, str) else body
        self.send_response(code); self.send_header("Content-Type", ctype + "; charset=utf-8")
        for k, v in (extra or {}).items(): self.send_header(k, v)
        self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        data = json.loads(self.rfile.read(n) or b"{}")
        p = self.path.rstrip("/")
        if p == "/emails/batch": items = data if isinstance(data, list) else []
        elif p == "/emails": items = [data]
        else: return self._send(404, '{"message":"not found"}')
        ids = []
        with lock:
            all_ = load()
            for it in items:
                i = str(uuid.uuid4()); ids.append(i)
                all_.append({"id": i, "at": datetime.datetime.utcnow().isoformat() + "Z", "to": it.get("to"),
                             "subject": it.get("subject"), "html": it.get("html"), "text": it.get("text")})
            save(all_)
        if p == "/emails": return self._send(200, json.dumps({"id": ids[0]}))
        return self._send(200, json.dumps({"data": [{"id": i} for i in ids]}))
    def do_DELETE(self):
        with lock: save([])
        self._send(200, "[]")
    def do_GET(self):
        u = urlparse(self.path); items = load()
        if u.path.startswith("/api/emails"):
            return self._send(200, json.dumps(items, ensure_ascii=False))
        if u.path.startswith("/m/"):
            i = u.path[3:]
            for it in items:
                if it["id"] == i:
                    # The backend writes image links to the public site when its base URL is localhost
                    # (templates.rs website_url). Shown here, every link to the origin the mail's own images use
                    # points at the clone instead, so viewing a mail never requests anything from the public site.
                    # The origin is read from the mail, so no host is named here. The stored message is not changed.
                    body = to_clone(it.get("html") or html.escape(it.get("text") or ""))
                    return self._send(200, body, "text/html")
            return self._send(404, "not found", "text/plain")
        if u.path == "/latest":
            to = (parse_qs(u.query).get("to") or [""])[0].lower()
            for it in reversed(items):
                if to in recipients(it): return self._send(302, "", "text/plain", {"Location": PREFIX + "/m/" + it["id"]})
            return self._send(404, "no message to " + html.escape(to), "text/plain")
        rows = "".join(f'<tr><td>{html.escape(it["at"][:16].replace("T", " "))}</td><td>{html.escape(", ".join(recipients(it)))}</td>'
                       f'<td><a href="{PREFIX}/m/{it["id"]}">{html.escape(it.get("subject") or "")}</a></td></tr>'
                       for it in reversed(items))
        page = (f'<!doctype html><html dir="rtl" lang="ar"><meta charset="utf-8"><title>بريد موقع التدريب</title>'
                f'<body style="font-family:sans-serif"><h1>بريد موقع التدريب ({len(items)})</h1>'
                f'<p>كل رسالة يرسلها موقع التدريب تبقى هنا، ولا يصل أيّ بريد إلى أحد. تُمسح كل ليلة.</p>'
                f'<table border="1" cellpadding="6"><tr><th>الوقت (UTC)</th><th>إلى</th><th>الموضوع</th></tr>{rows}</table>')
        self._send(200, page, "text/html")
    def log_message(self, *a): pass
ThreadingHTTPServer(("0.0.0.0", 8025), H).serve_forever()
