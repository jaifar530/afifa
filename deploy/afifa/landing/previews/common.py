"""AF-028: pieces shared by the three home-page designs (/1, /2, /3).

Texts come from ../content*.json (the same files as the first home page) and from
extra*.json here (strings only these designs need). This file holds markup only.

AF-043: one of the designs is also the home page at / and /en; ../home.json says which.
build.py sets AS_HOME while it renders that copy: the head is then an indexable home
page head (canonical, social tags, the signed-in redirect), the language link goes
between / and /en, and the bar that links the three previews is left out.
"""
import json
from html import escape
from pathlib import Path

HERE = Path(__file__).resolve().parent
LANDING = HERE.parent
SITE = LANDING / "site"
P = "/landing/p"  # served by the existing /landing/* route (cached for a day)
V = "3"  # bump after changing any css/js under site/landing/p that /2 or /3 load
V1 = "7"  # the same for the files only /1 loads (d1.css, d1.js): /2 and /3 stay byte-identical
# AF-058: the analytics consent banner (one JS and one CSS file for every static page; bump ?v= after changing them)
CONSENT = """  <link rel="stylesheet" href="/landing/consent.css?v=1">
  <script src="/landing/consent.js?v=1" defer></script>
"""
HOME_CHOICES = ("1", "2", "3", "v1")
HOME = json.loads((LANDING / "home.json").read_text(encoding="utf-8"))["home"]  # the design that is the home page
AS_HOME = False  # True while build.py renders the chosen design as the home page
SITE_URL = "https://afifa.om"
AR_DIGITS = "٠١٢٣٤٥٦٧٨٩"
SECTIONS = ("home", "about", "services", "harvest", "contact", "faq")

# The pointed arch of the logo (same path as the live home page), viewBox 0 0 240 304.
ARCH = "M14 300V150C14 86 64 52 120 8c56 44 106 78 106 142v150Z"
# Rub el hizb, the eight-pointed star.
STAR_SHAPES = '<rect x="5" y="5" width="14" height="14"/><rect x="5" y="5" width="14" height="14" transform="rotate(45 12 12)"/>'

ICONS = {
    "megaphone": '<path d="M3.5 10v4h3l6 4.5v-13L6.5 10h-3Z"/><path d="M16 9.2a4 4 0 0 1 0 5.6M18.8 6.6a8 8 0 0 1 0 10.8"/>',
    "trophy": '<path d="M8 4h8v5.5a4 4 0 0 1-8 0V4Z"/><path d="M8 6H4.5v1.2A3.8 3.8 0 0 0 8 11M16 6h3.5v1.2A3.8 3.8 0 0 1 16 11M12 13.5v3.5M8.5 20.5h7M10 17h4v3.5h-4z"/>',
    "cap": '<path d="M2.5 9.5 12 5l9.5 4.5L12 14 2.5 9.5Z"/><path d="M6.5 11.6V16c1.5 1.4 3.5 2.2 5.5 2.2s4-.8 5.5-2.2v-4.4M21.5 9.5v5"/>',
    "play": '<circle cx="12" cy="12" r="9"/><path d="M10 8.6v6.8l5.4-3.4L10 8.6Z"/>',
    "instagram": '<rect x="3.5" y="3.5" width="17" height="17" rx="5"/><circle cx="12" cy="12" r="4"/><circle cx="17.2" cy="6.8" r=".6" fill="currentColor"/>',
    "mail": '<rect x="3" y="5.5" width="18" height="13" rx="2"/><path d="m3.6 7 8.4 6 8.4-6"/>',
    "whatsapp": '<path d="M4.5 19.8 5.7 16A8.2 8.2 0 1 1 8.8 19L4.5 19.8Z"/><path d="M9 8.8c.2 3.3 2.9 6 6.2 6.2l.8-1.8-2-1-1 .9a4.4 4.4 0 0 1-2.1-2.1l.9-1-1-2-1.8.8Z"/>',
    "menu": '<path d="M4 7h16M4 12h16M4 17h16"/>',
    "close": '<path d="M6 6l12 12M18 6 6 18"/>',
    "chat": '<path d="M4 18.5V7a2.5 2.5 0 0 1 2.5-2.5h11A2.5 2.5 0 0 1 20 7v7a2.5 2.5 0 0 1-2.5 2.5H8L4 18.5Z"/><path d="M8.5 9.5h7M8.5 12.5h4.5"/>',
    "pause": '<path d="M9 6.5v11M15 6.5v11"/>',
    "playsm": '<path d="M9 6.5v11l9-5.5-9-5.5Z"/>',
}


def e(s) -> str:
    return escape(str(s), quote=True)


def numf(lang: str):
    """Digits as the page's language writes them."""
    if lang == "ar":
        return lambda n: "".join(AR_DIGITS[int(d)] for d in str(n))
    return str


def icon(name: str, cls: str = "ico") -> str:
    return (
        f'<svg class="{cls}" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" '
        f'stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{ICONS[name]}</svg>'
    )


def star(cls: str = "star") -> str:
    return f'<svg class="{cls}" viewBox="0 0 24 24" aria-hidden="true">{STAR_SHAPES}</svg>'


def url(n: int, lang: str) -> str:
    if AS_HOME:
        return "/" if lang == "ar" else "/en"
    return f"/{n}" if lang == "ar" else f"/{n}/en"


def other(lang: str) -> str:
    return "en" if lang == "ar" else "ar"


def subs(C: dict) -> dict:
    ab, sv = C["about"], C["services"]
    return {
        "about": [("about-brief", ab["brief_title"]), ("founder", ab["founder"]["label"]), ("vision", ab["vision"]["title"]),
                  ("mission", ab["mission"]["title"]), ("goals", ab["goals"]["title"]), ("team", ab["team"]["title"])],
        "services": [(k, sv[k]["title"]) for k in ("audience", "lessons", "place", "activities", "platform")],
    }


def font_face(family: str, file: str, weight: str, lang_range: str) -> str:
    ranges = {
        "arabic": "U+0600-06FF,U+0750-077F,U+0870-088E,U+0890-0891,U+0897-08E1,U+08E3-08FF,U+200C-200E,U+2010-2011,U+204F,U+2E41,U+FB50-FDFF,U+FE70-FE74,U+FE76-FEFC",
        "latin": "U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD",
    }
    return (
        f'@font-face{{font-family:"{family}";font-style:normal;font-weight:{weight};font-display:swap;'
        f'src:url({P}/fonts/{file}) format("woff2");unicode-range:{ranges[lang_range]}}}'
    )


def head(n: int, lang: str, C: dict, X: dict, css: str, preload: list[str], theme: str, faces: str, v: str = V) -> str:
    """<head> of a preview: noindex, no canonical/hreflang/og (these are previews).
    As the home page (AS_HOME): see home_head()."""
    rtl = lang == "ar"
    if AS_HOME:
        return home_head(n, lang, C, css, preload, theme, faces, v)
    name = X["preview"]["names"][n - 1]
    title = f'{C["meta"]["site_name"]} — {X["preview"]["label"]} {numf(lang)(n)}: {name}'
    pre = "\n".join(
        f'  <link rel="preload" href="{P}/fonts/{f}" as="font" type="font/woff2" crossorigin>' for f in preload
    )
    return f"""<!doctype html>
<!-- AF-028 preview {n}. Generated by deploy/afifa/landing/previews/build.py from the content files. Edit those, not this file. -->
<html lang="{lang}" dir="{"rtl" if rtl else "ltr"}" class="d{n}">
<head>
  <meta charset="utf-8">
  <meta name="robots" content="noindex, nofollow">
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <title>{e(title)}</title>
  <meta name="description" content="{e(C["meta"]["description"])}">
  <meta name="theme-color" content="{theme}">
  <link rel="icon" type="image/svg+xml" href="/favicon.svg">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
{pre}
  <style>{faces}</style>
  <link rel="stylesheet" href="{P}/{css}?v={v}">
  <script>document.documentElement.classList.add("js");</script>
{CONSENT}</head>"""


def home_head(n: int, lang: str, C: dict, css: str, preload: list[str], theme: str, faces: str, v: str) -> str:
    """<head> of the chosen design as the home page (AF-043): indexable, with the canonical address,
    the language pair and the social tags of the first home page. The first script sends a signed-in
    user from / to the app (Arabic page only, as before; Caddy serves the app for /?app=1). The second
    sets the menu class before the first paint, so the phone header does not change shape when
    common.js starts."""
    rtl = lang == "ar"
    m = C["meta"]
    page_url = f"{SITE_URL}/" if rtl else f"{SITE_URL}/en"
    redirect = (
        """  <script>
    // Signed-in users go straight to the app (Caddy serves the app for /?app=1).
    try { if (location.pathname === "/" && localStorage.getItem("miqraa_token")) location.replace("/?app=1" + location.search.replace("?", "&") + location.hash); } catch (_) {}
  </script>
"""
        if rtl
        else ""
    )
    pre = "\n".join(
        f'  <link rel="preload" href="{P}/fonts/{f}" as="font" type="font/woff2" crossorigin>' for f in preload
    )
    return f"""<!doctype html>
<!-- Home page: design {n} of deploy/afifa/landing/previews (AF-043; ../home.json says which design is the home page). Generated by deploy/afifa/landing/build.py from the content files. Edit those, not this file. -->
<html lang="{lang}" dir="{"rtl" if rtl else "ltr"}" class="d{n}">
<head>
  <meta charset="utf-8">
{redirect}  <script>
    document.documentElement.classList.add("js");
    // The phone menu panel needs <dialog>; set before the first paint so the header does not move.
    if (window.HTMLDialogElement && "showModal" in HTMLDialogElement.prototype) document.documentElement.classList.add("has-panel");
  </script>
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <title>{e(m["title"])}</title>
  <meta name="description" content="{e(m["description"])}">
  <meta name="theme-color" content="{theme}">
  <link rel="canonical" href="{page_url}">
  <link rel="alternate" hreflang="ar" href="{SITE_URL}/">
  <link rel="alternate" hreflang="en" href="{SITE_URL}/en">
  <meta property="og:type" content="website">
  <meta property="og:locale" content="{e(m["locale"])}">
  <meta property="og:site_name" content="{e(m["site_name"])}">
  <meta property="og:title" content="{e(m["title"])}">
  <meta property="og:description" content="{e(m["description"])}">
  <meta property="og:url" content="{page_url}">
  <meta property="og:image" content="{SITE_URL}/landing/logo-480.png">
  <link rel="icon" type="image/svg+xml" href="/favicon.svg">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
{pre}
  <style>{faces}</style>
  <link rel="stylesheet" href="{P}/{css}?v={v}">
{CONSENT}</head>"""


def menu_panel(n: int, lang: str, C: dict) -> str:
    """Phone menu: a <dialog> panel with the six sections, their sub-items, the actions and the language link."""
    ui = C["ui"]
    sub = subs(C)

    def item(s: str) -> str:
        inner = "".join(f'<li><a href="#{i}">{e(t)}</a></li>' for i, t in sub.get(s, []))
        inner = f'<ul class="pm-sub">{inner}</ul>' if inner else ""
        return f'          <li><a class="pm-main" href="#{s}">{e(ui["menu"][s])}</a>{inner}</li>'

    items = "\n".join(item(s) for s in SECTIONS)
    o = other(lang)
    return f"""  <dialog class="panel" id="menu-panel" aria-labelledby="menu-title">
    <div class="pm">
      <div class="pm-head">
        <p class="pm-title" id="menu-title">{e(ui["menu_title"])}</p>
        <button class="pm-close" type="button" aria-label="{e(ui["menu_close"])}">{icon("close")}</button>
      </div>
      <nav aria-label="{e(ui["nav_label"])}">
        <ul class="pm-list">
{items}
        </ul>
      </nav>
      <div class="pm-foot">
        <a class="btn" href="/register">{e(ui["register"])}</a>
        <a class="btn btn-ghost" href="/login">{e(ui["login"])}</a>
        <p class="pm-lang"><span>{e(ui["lang_label"])}:</span> <a href="{url(n, o)}" hreflang="{o}" lang="{o}">{e(ui["other_lang"])}</a></p>
      </div>
    </div>
  </dialog>"""


def burger(C: dict) -> str:
    ui = C["ui"]
    return (
        f'<button class="burger" type="button" aria-label="{e(ui["menu_open"])}" aria-expanded="false" '
        f'aria-controls="menu-panel">{icon("menu")}</button>'
    )


def support_fab(C: dict) -> str:
    """AF-026 floating support button; filled from GET /api/support-contact, hidden while that is empty."""
    ui = C["ui"]
    return f"""  <div class="fab" id="support" hidden>
    <div class="fab-card" id="support-card" role="dialog" aria-labelledby="support-title" hidden>
      <p class="fab-title" id="support-title">{e(ui["support_title"])}</p>
      <p class="fab-text">{e(ui["support_text"])}</p>
      <a class="fab-link" data-kind="whatsapp" target="_blank" rel="noopener noreferrer" hidden>{icon("whatsapp")}<span>{e(ui["support_whatsapp"])}</span></a>
      <a class="fab-link" data-kind="email" hidden>{icon("mail")}<span class="fab-lbl"><span>{e(ui["support_email"])}</span><small dir="ltr"></small></span></a>
    </div>
    <button class="fab-btn" type="button" aria-expanded="false" aria-controls="support-card" aria-label="{e(ui["support_open"])}" data-open="{e(ui["support_open"])}" data-close="{e(ui["support_close"])}">
      <span class="fab-chat">{icon("chat")}</span><span class="fab-x">{icon("close")}</span>
    </button>
  </div>"""


def contact_items(C: dict, cls: str = "c-card", li_attr: str = "") -> str:
    """Contact entries. E-mail and WhatsApp carry data-support so common.js can fill them (AF-026).
    li_attr: extra attributes for each <li> (design 1 marks them for its entrances)."""
    soon = e(C["ui"]["soon"])
    out = []
    for it in C["contact"]["items"]:
        inner = f'<span class="c-ico">{icon(it["icon"])}</span><span class="c-title">{e(it["title"])}</span>'
        if it["href"]:
            out.append(
                f'          <li{li_attr}><a class="{cls}" href="{e(it["href"])}" rel="noopener">{inner}'
                f'<span class="c-value" dir="ltr">{e(it["value"])}</span></a></li>'
            )
        else:
            kind = {"mail": "email", "whatsapp": "whatsapp"}.get(it["icon"])
            attr = f' data-support="{kind}" data-cls="{cls}"' if kind else ""
            out.append(
                f'          <li{li_attr}><div class="{cls} is-soon"{attr}>{inner}<span class="c-value"><span class="soon">{soon}</span></span></div></li>'
            )
    return "\n".join(out)


def film(X: dict, name: str, alt_key: str, w: int, h: int, sizes: str, big: int, small: int,
         video_big: str, video_small: str | None = None, eager: bool = False, cls: str = "") -> str:
    """A silent looping clip over its poster image, with a pause button. common.js loads and plays it."""
    f = X["film"]
    sm = f' data-src-sm="{P}/media/{video_small}"' if video_small else ""
    srcset = f'{P}/media/{name}-{small}.webp {small}w, {P}/media/{name}-{big}.webp {big}w' if small != big else ""
    srcset_attr = f' srcset="{srcset}" sizes="{sizes}"' if srcset else ""
    load = ' fetchpriority="high"' if eager else ' loading="lazy" decoding="async"'
    return f"""<div class="film {cls}" data-film{' data-eager' if eager else ''}>
          <img class="film-poster" src="{P}/media/{name}-{big}.webp"{srcset_attr} width="{w}" height="{h}" alt="{e(f[alt_key])}"{load}>
          <video muted loop playsinline preload="none" aria-hidden="true" tabindex="-1" data-src="{P}/media/{video_big}"{sm}></video>
          <button class="film-btn" type="button" data-play="{e(f["play"])}" data-pause="{e(f["pause"])}" aria-label="{e(f["play"])}" hidden><span class="i-pause">{icon("pause")}</span><span class="i-play">{icon("playsm")}</span></button>
        </div>"""


def preview_bar(n: int, lang: str, X: dict) -> str:
    """Links the three previews to each other, for the owner. Not on the home page."""
    if AS_HOME:
        return ""
    pv = X["preview"]
    num = numf(lang)
    links = "".join(
        f'<a href="{url(i, lang)}"{" aria-current=\"page\"" if i == n else ""}><b>{num(i)}</b> {e(pv["names"][i - 1])}</a>'
        for i in (1, 2, 3)
    )
    return f"""  <nav class="pvbar" aria-label="{e(pv["nav_label"])}">
    <p>{e(pv["bar"])}</p>
    <div>{links}</div>
  </nav>"""


def scripts(*names: str, v: str = V) -> str:
    return "\n".join(f'  <script src="{P}/{name}?v={v}" defer></script>' for name in names)
