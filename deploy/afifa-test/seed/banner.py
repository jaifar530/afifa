# AF-040 practice site: marks the copy of production's website files (never the source, never production's files).
#   python banner.py <web dir>      edits <web dir>/index.html in place
# Adds: noindex, the page title «موقع التدريب · …», a fixed «موقع التدريب» label on every page of the app (it lets
# clicks through, so it never blocks a button), and a thin coloured line at the top. Removes any analytics tag.
# A small script sends /login and /register (Google only; no Google here) to the password page /staff-login, names
# that page «الدخول إلى موقع التدريب» instead of «دخول مدير النظام», and hides «نسيت كلمة المرور؟» (refused here).
import re, sys

MARK = "<!-- AF-040 practice site -->"
HEAD = MARK + """
<meta name="robots" content="noindex, nofollow, noarchive">
<style id="practice-banner-style">
  #practice-banner{position:fixed;top:0;left:50%;transform:translateX(-50%);z-index:2147483647;pointer-events:none;
    background:#b45309;color:#fff;font:700 13px/1.2 system-ui,"Segoe UI",Tahoma,sans-serif;padding:3px 14px 4px;
    border-radius:0 0 10px 10px;box-shadow:0 2px 6px #0003;white-space:nowrap;opacity:.95}
  #practice-line{position:fixed;top:0;left:0;right:0;height:3px;background:#b45309;z-index:2147483646;pointer-events:none}
  @media (max-width:480px){#practice-banner{font-size:11px;padding:2px 9px 3px}#practice-banner .more{display:none}}
  @media print{#practice-banner,#practice-line{display:none}}
</style>
"""
BODY = """<div id="practice-line" aria-hidden="true"></div><div id="practice-banner" role="note">موقع التدريب<span class="more"> · بيانات وهمية</span></div>
<script>
(function () {
  function fix() {
    var p = location.pathname;
    if (p === '/login' || p === '/register') { location.replace('/staff-login'); return; }
    if (p !== '/staff-login') return;
    document.querySelectorAll('h1,h2,p,div,span').forEach(function (e) {
      if (e.children.length === 0 && e.textContent.trim() === 'دخول مدير النظام') e.textContent = 'الدخول إلى موقع التدريب';
    });
    document.querySelectorAll('a,button').forEach(function (e) {
      if (/نسيت كلمة المرور|Forgot/.test(e.textContent)) e.style.display = 'none';
    });
  }
  new MutationObserver(fix).observe(document.documentElement, {childList: true, subtree: true});
  window.addEventListener('popstate', fix); fix();
})();
</script>
"""

def main(web):
    path = f"{web}/index.html"
    s = open(path, encoding="utf-8").read()
    if MARK in s:
        print("banner: already marked"); return
    # no analytics on the practice site, whatever production carries one day (AF-058)
    s, n = re.subn(r"<script[^>]*googletagmanager[^>]*>\s*</script>|<script[^>]*>[^<]*gtag\([^<]*</script>", "", s, flags=re.I)
    if n: print("banner: removed analytics tags:", n)
    s = re.sub(r'<meta\s+name="robots"[^>]*>', "", s, flags=re.I)
    s, t = re.subn(r"<title>(.*?)</title>", lambda m: f"<title>موقع التدريب · {m.group(1)}</title>", s, count=1, flags=re.S)
    s, h = re.subn(r"</head>", HEAD + "</head>", s, count=1, flags=re.I)
    s, b = re.subn(r"<body([^>]*)>", lambda m: f"<body{m.group(1)}>\n" + BODY, s, count=1, flags=re.I)
    if not (t and h and b):
        sys.exit(f"banner: index.html not as expected (title {t}, head {h}, body {b})")
    with open(path, "w", encoding="utf-8", newline="\n") as f: f.write(s)
    print("banner: index.html marked")

if __name__ == "__main__":
    main(sys.argv[1])
