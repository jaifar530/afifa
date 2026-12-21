#!/usr/bin/env python3
"""AF-014 / AF-025: renders the first home page from the content files, and (AF-043)
is the one command that writes every page of the landing site.

    python deploy/afifa/landing/build.py

Since AF-043 (2026-12-15) the home page at / is one of the designs in previews/; which one
is set in home.json. This first home page is kept as a backup:

- content.json    (Arabic)  -> site/preview/home-v1.html      served at /home-v1
- content.en.json (English) -> site/preview/home-v1-en.html   served at /home-v1/en
- content.fr.json (French)  -> checked only: French is off on the platform, so
                               it is rendered in memory and not written.

The backup copies are marked noindex and link to each other. With "home": "v1" in
home.json this file also writes site/index.html and site/en.html (served at /, /about
and /en) exactly as it did before AF-043. At the end it runs previews/build.py, which
writes the designs at /1, /2, /3 and, when one of them is chosen, the home page.

All texts come from the content files; this file holds only the structure.
The three files must have the same keys (the build stops otherwise).
A null "value", "text" or "href" in a content file shows the «soon» label.
The output is committed, so deploying needs no build step.
"""
import json
import runpy
import sys
from html import escape
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOME_CHOICES = ("1", "2", "3", "v1")
AR_DIGITS = "٠١٢٣٤٥٦٧٨٩"
CSS_VERSION = "10"


def load(name: str) -> dict:
    return json.loads((HERE / name).read_text(encoding="utf-8"))


def shape(v):
    """The key structure of a content file, with list lengths."""
    if isinstance(v, dict):
        return {k: shape(x) for k, x in v.items() if k != "_note"}
    if isinstance(v, list):
        return [shape(x) for x in v]
    return "null" if v is None else "value"


def e(s: str) -> str:
    return escape(s, quote=True)


ICONS = {
    "megaphone": '<path d="M3.5 10v4h3l6 4.5v-13L6.5 10h-3Z"/><path d="M16 9.2a4 4 0 0 1 0 5.6M18.8 6.6a8 8 0 0 1 0 10.8"/>',
    "trophy": '<path d="M8 4h8v5.5a4 4 0 0 1-8 0V4Z"/><path d="M8 6H4.5v1.2A3.8 3.8 0 0 0 8 11M16 6h3.5v1.2A3.8 3.8 0 0 1 16 11M12 13.5v3.5M8.5 20.5h7M10 17h4v3.5h-4z"/>',
    "cap": '<path d="M2.5 9.5 12 5l9.5 4.5L12 14 2.5 9.5Z"/><path d="M6.5 11.6V16c1.5 1.4 3.5 2.2 5.5 2.2s4-.8 5.5-2.2v-4.4M21.5 9.5v5"/>',
    "play": '<circle cx="12" cy="12" r="9"/><path d="M10 8.6v6.8l5.4-3.4L10 8.6Z"/>',
    "instagram": '<rect x="3.5" y="3.5" width="17" height="17" rx="5"/><circle cx="12" cy="12" r="4"/><circle cx="17.2" cy="6.8" r=".6" fill="currentColor"/>',
    "mail": '<rect x="3" y="5.5" width="18" height="13" rx="2"/><path d="m3.6 7 8.4 6 8.4-6"/>',
    "whatsapp": '<path d="M4.5 19.8 5.7 16A8.2 8.2 0 1 1 8.8 19L4.5 19.8Z"/><path d="M9 8.8c.2 3.3 2.9 6 6.2 6.2l.8-1.8-2-1-1 .9a4.4 4.4 0 0 1-2.1-2.1l.9-1-1-2-1.8.8Z"/>',
    "users": '<circle cx="9" cy="8.5" r="3.2"/><path d="M3.5 19c.6-3.2 2.8-5 5.5-5s4.9 1.8 5.5 5"/><circle cx="16.5" cy="9.5" r="2.6"/><path d="M15.5 14.2c2.6-.3 4.5 1.3 5 4.3"/>',
    "book": '<path d="M12 6.5C10 5 7 4.5 3.5 5v13c3.5-.5 6.5 0 8.5 1.5 2-1.5 5-2 8.5-1.5V5C17 4.5 14 5 12 6.5Z"/><path d="M12 6.5v13"/>',
    "pin": '<path d="M12 21s-6.5-5.6-6.5-11a6.5 6.5 0 0 1 13 0c0 5.4-6.5 11-6.5 11Z"/><circle cx="12" cy="10" r="2.4"/>',
    "spark": '<path d="M12 3.5v4M12 16.5v4M3.5 12h4M16.5 12h4M6 6l2.6 2.6M15.4 15.4 18 18M6 18l2.6-2.6M15.4 8.6 18 6"/>',
    "screen": '<rect x="3" y="4" width="18" height="12" rx="1.5"/><path d="M9 20h6M12 16v4"/>',
    "eye": '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z"/><circle cx="12" cy="12" r="3"/>',
    "compass": '<circle cx="12" cy="12" r="9"/><path d="m15.5 8.5-2 5-5 2 2-5 5-2Z"/>',
    "arrow": '<path d="M19 12H5M11 6l-6 6 6 6"/>',
}

# Rub el hizb: the eight-pointed star, used as the gold ornament.
STAR = '<svg class="star" viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="5" width="14" height="14"/><rect x="5" y="5" width="14" height="14" transform="rotate(45 12 12)"/></svg>'

# The pointed arch of the logo.
ARCH = "M14 300V150C14 86 64 52 120 8c56 44 106 78 106 142v150Z"

SECTIONS = ("home", "about", "services", "harvest", "contact", "faq")


def icon(name: str, cls: str = "ico") -> str:
    return (
        f'<svg class="{cls}" viewBox="0 0 24 24" aria-hidden="true" fill="none" '
        'stroke="currentColor" stroke-width="1.6" stroke-linecap="round" '
        f'stroke-linejoin="round">{ICONS[name]}</svg>'
    )


def render(C: dict, lang: str, backup: bool = False) -> str:
    """backup: the copy kept at /home-v1 (noindex, its language link stays among the backup copies)."""
    rtl = lang == "ar"
    num = (lambda n: "".join(AR_DIGITS[int(d)] for d in str(n))) if rtl else str
    m, ui, h, hl, ab, sv, hv, ct, fq, cta, ft = (
        C[k] for k in ("meta", "ui", "hero", "highlights", "about", "services", "harvest", "contact", "faq", "cta", "footer")
    )
    soon = e(ui["soon"])
    page_url = "https://afifa.om/" if rtl else "https://afifa.om/en"
    other_href = "/en" if rtl else "/"
    if backup:
        other_href = "/home-v1/en" if rtl else "/home-v1"

    def heading(id_: str, title: str, intro: str | None = None, cls: str = "") -> str:
        p = f'\n          <p class="sec-intro">{e(intro)}</p>' if intro else ""
        return (
            f'        <header class="sec-head {cls}">\n'
            f'          <h2 id="t-{id_}">{STAR}<span>{e(title)}</span></h2>{p}\n'
            f"        </header>"
        )

    def soon_badge() -> str:
        return f'<span class="soon">{soon}</span>'

    menu = "\n".join(
        f'          <li><a href="#{s}">{e(ui["menu"][s])}</a></li>' for s in SECTIONS
    )
    subs = {
        "about": [("about-brief", ab["brief_title"]), ("founder", ab["founder"]["label"]), ("vision", ab["vision"]["title"]),
                  ("mission", ab["mission"]["title"]), ("goals", ab["goals"]["title"]), ("team", ab["team"]["title"])],
        "services": [(k, sv[k]["title"]) for k in ("audience", "lessons", "place", "activities", "platform")],
    }

    def panel_item(s: str) -> str:
        sub = "".join(f'<li><a href="#{i}">{e(t)}</a></li>' for i, t in subs.get(s, []))
        sub = f'<ul class="pm-sub">{sub}</ul>' if sub else ""
        return f'            <li><a class="pm-main" href="#{s}">{e(ui["menu"][s])}</a>{sub}</li>'

    panel_menu = "\n".join(panel_item(s) for s in SECTIONS)
    foot_menu = "\n".join(
        f'          <a href="#{s}">{e(ui["menu"][s])}</a>' for s in SECTIONS
    )
    facts = "\n".join(f"          <li>{STAR}<span>{e(x)}</span></li>" for x in h["facts"])

    highlights = "\n".join(
        f"""          <li class="hl-card">
            <div class="hl-media">{icon(it["icon"], "hl-ico")}{soon_badge()}</div>
            <h3>{e(it["title"])}</h3>
            <p>{e(it["text"])}</p>
          </li>"""
        for it in hl["items"]
    )

    brief = "\n".join(f"            <p>{e(x)}</p>" for x in ab["brief"])
    fo = ab["founder"]
    goals = "\n".join(
        f'            <li><span class="goal-num" aria-hidden="true">{num(i)}</span><p>{e(x)}</p></li>'
        for i, x in enumerate(ab["goals"]["items"], 1)
    )
    tm = ab["team"]
    ranks = "\n".join(
        f"""            <li class="rank rank-{i}">
              <p class="rank-name">{e(r["name"])}</p>
              <p class="rank-label">{e(r["label"])}</p>
              <p>{e(r["text"])}</p>
            </li>"""
        for i, r in enumerate(tm["ranks"], 1)
    )

    def val(x):
        return e(x) if x is not None else soon_badge()

    lessons = "\n".join(
        f'              <li><h4>{e(it["title"])}</h4><p>{val(it["text"])}</p></li>' for it in sv["lessons"]["items"]
    )
    place = "\n".join(
        f'              <li><h4>{e(it["title"])}</h4><p>{val(it["text"])}</p></li>' for it in sv["place"]["items"]
    )
    activities = "\n".join(f"              <li>{STAR}<span>{e(x)}</span></li>" for x in sv["activities"]["items"])

    tiles = "\n".join(
        f"""          <li class="tile">
            <p class="tile-num{"" if it["value"] is not None else " is-soon"}">{e(num(it["value"])) if it["value"] is not None else soon}</p>
            <p class="tile-label">{e(it["label"])}</p>
          </li>"""
        for it in hv["items"]
    )

    def contact_card(it: dict) -> str:
        inner = (
            f'<span class="c-ico">{icon(it["icon"])}</span>'
            f'<span class="c-title">{e(it["title"])}</span>'
        )
        if it["href"]:
            return (
                f'          <li><a class="c-card" href="{e(it["href"])}" rel="noopener">{inner}'
                f'<span class="c-value" dir="ltr">{e(it["value"])}</span></a></li>'
            )
        # AF-026: the e-mail and WhatsApp cards are filled from the admin settings when the page loads.
        kind = {"mail": "email", "whatsapp": "whatsapp"}.get(it["icon"])
        attr = f' data-support="{kind}"' if kind else ""
        return f'          <li><div class="c-card is-soon"{attr}>{inner}<span class="c-value">{soon_badge()}</span></div></li>'

    contacts = "\n".join(contact_card(it) for it in ct["items"])

    faq = "\n".join(
        f"""        <details>
          <summary>{e(it["q"])}</summary>
          <p>{e(it["a"])}</p>
        </details>"""
        for it in fq["items"]
    )

    redirect = (
        """  <script>
    // Signed-in users go straight to the app (Caddy serves the app for /?app=1).
    try { if (location.pathname === "/" && localStorage.getItem("miqraa_token")) location.replace("/?app=1" + location.search.replace("?", "&") + location.hash); } catch (_) {}
  </script>
"""
        if rtl and not backup
        else ""
    )
    if backup:
        note = "AF-043: the first home page (AF-025), kept as a backup at /home-v1. Generated"
        links = '  <meta name="robots" content="noindex, nofollow">\n'
        og_url = ""
    else:
        note = "Generated"
        links = f"""  <link rel="canonical" href="{page_url}">
  <link rel="alternate" hreflang="ar" href="https://afifa.om/">
  <link rel="alternate" hreflang="en" href="https://afifa.om/en">
"""
        og_url = f'  <meta property="og:url" content="{page_url}">\n'
    fonts = (
        """  <link rel="preload" href="/landing/fonts/ibm-plex-sans-arabic-arabic-400-normal.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="preload" href="/landing/fonts/amiri-arabic-700-normal.woff2" as="font" type="font/woff2" crossorigin>"""
        if rtl
        else """  <link rel="preload" href="/landing/fonts/ibm-plex-sans-arabic-latin-400-normal.woff2" as="font" type="font/woff2" crossorigin>"""
    )

    return f"""<!doctype html>
<!-- {note} by deploy/afifa/landing/build.py from the content files. Edit those, not this file. -->
<html lang="{lang}" dir="{"rtl" if rtl else "ltr"}">
<head>
  <meta charset="utf-8">
{redirect}  <script>
    // AF-025: the phone menu panel needs <dialog>; set before the first paint so the header does not move.
    if (window.HTMLDialogElement && "showModal" in HTMLDialogElement.prototype) document.documentElement.classList.add("has-panel");
  </script>
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <title>{e(m["title"])}</title>
  <meta name="description" content="{e(m["description"])}">
  <meta name="theme-color" content="#00399E">
{links}  <meta property="og:type" content="website">
  <meta property="og:locale" content="{e(m["locale"])}">
  <meta property="og:site_name" content="{e(m["site_name"])}">
  <meta property="og:title" content="{e(m["title"])}">
  <meta property="og:description" content="{e(m["description"])}">
{og_url}  <meta property="og:image" content="https://afifa.om/landing/logo-480.png">
  <link rel="icon" type="image/svg+xml" href="/favicon.svg">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
{fonts}
  <link rel="stylesheet" href="/landing/home.css?v={CSS_VERSION}">
  <link rel="stylesheet" href="/landing/consent.css?v=1">
  <script src="/landing/consent.js?v=1" defer></script>
</head>
<body>
  <a class="skip" href="#main">{e(ui["skip"])}</a>
  <header class="hdr">
    <div class="wrap hdr-in">
      <a class="brand" href="#home" aria-label="{e(ui["home_label"])}">
        <img src="/landing/logo-240.webp" width="44" height="44" alt="">
        <span>{e(ui["brand"])}</span>
      </a>
      <nav class="menu" aria-label="{e(ui["nav_label"])}">
        <ul>
{menu}
        </ul>
      </nav>
      <div class="hdr-acts">
        <a class="lang" href="{other_href}" hreflang="{"en" if rtl else "ar"}" lang="{"en" if rtl else "ar"}" aria-label="{e(ui["other_lang_label"])}">{e(ui["other_lang"])}</a>
        <a class="link hdr-login" href="/login">{e(ui["login"])}</a>
        <a class="btn btn-sm" href="/register">{e(ui["register"])}</a>
        <button class="burger" type="button" aria-label="{e(ui["menu_open"])}" aria-expanded="false" aria-controls="menu-panel">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M4 12h16M4 17h16"/></svg>
        </button>
      </div>
    </div>
  </header>
  <dialog class="panel" id="menu-panel" aria-labelledby="menu-title">
    <div class="pm">
      <div class="pm-head">
        <p class="pm-title" id="menu-title">{e(ui["menu_title"])}</p>
        <button class="pm-close" type="button" aria-label="{e(ui["menu_close"])}">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg>
        </button>
      </div>
      <nav aria-label="{e(ui["nav_label"])}">
        <ul class="pm-list">
{panel_menu}
        </ul>
      </nav>
      <div class="pm-foot">
        <a class="btn" href="/register">{e(ui["register"])}</a>
        <a class="btn btn-ghost" href="/login">{e(ui["login"])}</a>
        <p class="pm-lang"><span>{e(ui["lang_label"])}:</span> <a href="{other_href}" hreflang="{"en" if rtl else "ar"}" lang="{"en" if rtl else "ar"}">{e(ui["other_lang"])}</a></p>
      </div>
    </div>
  </dialog>

  <main id="main">
    <section class="hero" id="home" aria-labelledby="t-home">
      <div class="wrap hero-in">
        <div class="hero-text">
          <p class="kicker">{e(h["kicker"])}</p>
          <h1 id="t-home">{e(h["title"])}</h1>
          <p class="subtitle">{e(h["subtitle"])}</p>
          <p class="slogan">{e(h["slogan"])}</p>
          <p class="lead">{e(h["text"])}</p>
          <div class="actions">
            <a class="btn" href="/register">{e(h["primary"])}</a>
            <a class="btn btn-ghost" href="/login">{e(h["secondary"])}</a>
          </div>
        </div>
        <div class="hero-art" aria-hidden="true">
          <svg class="arch" viewBox="0 0 240 304">
            <path class="arch-fill" d="{ARCH}"/>
            <path class="arch-line" d="{ARCH}" pathLength="1"/>
          </svg>
          <img class="arch-logo" src="/landing/logo-480.webp" width="480" height="482" alt="">
        </div>
      </div>
      <div class="wrap">
        <ul class="facts" aria-label="{e(h["facts_label"])}">
{facts}
        </ul>
      </div>
    </section>

    <section class="sec hl" aria-labelledby="t-hl">
      <div class="wrap">
{heading("hl", hl["title"], hl["intro"])}
        <ul class="hl-grid">
{highlights}
        </ul>
      </div>
    </section>

    <section class="sec about" id="about" aria-labelledby="t-about">
      <div class="wrap">
{heading("about", ab["title"])}
        <div class="about-in">
          <div class="brief" id="about-brief">
            <h3>{e(ab["brief_title"])}</h3>
{brief}
          </div>
          <figure class="about-img"><img src="/landing/img/temp-mushaf-1000.webp" srcset="/landing/img/temp-mushaf-560.webp 560w, /landing/img/temp-mushaf-1000.webp 1000w" sizes="(max-width: 860px) 100vw, 480px" width="1000" height="753" loading="lazy" decoding="async" alt="{e(ab["image_alt"])}"></figure>
        </div>

        <article class="founder" id="founder" aria-labelledby="t-founder">
          <div class="founder-mark" aria-hidden="true"><svg viewBox="0 0 240 304"><path d="{ARCH}"/></svg><span>{e(fo["monogram"])}</span></div>
          <div class="founder-text">
            <p class="founder-label">{e(fo["label"])}</p>
            <h3 id="t-founder">{e(fo["name"])}</h3>
            <p class="founder-role">{e(fo["role"])}</p>
            <p class="founder-title">{e(fo["title"])}</p>
          </div>
        </article>

        <div class="vm">
          <article class="vm-card" id="vision">
            <h3>{icon("eye")}<span>{e(ab["vision"]["title"])}</span></h3>
            <p>{e(ab["vision"]["text"])}</p>
          </article>
          <article class="vm-card vm-mission" id="mission">
            <h3>{icon("compass")}<span>{e(ab["mission"]["title"])}</span></h3>
            <p>{e(ab["mission"]["text"])}</p>
          </article>
        </div>

        <div class="goals" id="goals">
          <h3>{e(ab["goals"]["title"])}</h3>
          <ol>
{goals}
          </ol>
        </div>

        <div class="team" id="team">
          <h3>{e(tm["title"])}</h3>
          <p class="team-intro">{e(tm["intro"])}</p>
          <ol class="ranks">
{ranks}
          </ol>
          <p class="rule"><strong>{e(tm["rule_title"])}:</strong> {e(tm["rule"])}</p>
        </div>
      </div>
    </section>

    <section class="sec services" id="services" aria-labelledby="t-services">
      <div class="wrap">
{heading("services", sv["title"], sv["intro"])}
        <div class="bento">
          <article class="b-card b-audience" id="audience">
            {icon("users", "b-ico")}
            <h3>{e(sv["audience"]["title"])}</h3>
            <p class="b-lead">{e(sv["audience"]["lead"])}</p>
            <p>{e(sv["audience"]["text"])}</p>
          </article>
          <article class="b-card b-lessons" id="lessons">
            {icon("book", "b-ico")}
            <h3>{e(sv["lessons"]["title"])}</h3>
            <ul class="b-list">
{lessons}
            </ul>
          </article>
          <article class="b-card b-place" id="place">
            {icon("pin", "b-ico")}
            <h3>{e(sv["place"]["title"])}</h3>
            <ul class="b-list">
{place}
            </ul>
          </article>
          <article class="b-card b-activities" id="activities">
            {icon("spark", "b-ico")}
            <h3>{e(sv["activities"]["title"])}</h3>
            <ul class="chips">
{activities}
            </ul>
          </article>
          <article class="b-card b-platform" id="platform">
            {icon("screen", "b-ico")}
            <h3>{e(sv["platform"]["title"])}</h3>
            <p>{e(sv["platform"]["text"])}</p>
            <a class="btn btn-gold btn-sm" href="/login">{e(sv["platform"]["button"])}</a>
          </article>
        </div>
      </div>
    </section>

    <section class="sec harvest" id="harvest" aria-labelledby="t-harvest">
      <div class="wrap">
{heading("harvest", hv["title"], hv["intro"], "on-dark")}
        <ul class="tiles">
{tiles}
        </ul>
      </div>
    </section>

    <section class="sec contact" id="contact" aria-labelledby="t-contact">
      <div class="wrap">
{heading("contact", ct["title"], ct["intro"])}
        <ul class="c-grid">
{contacts}
        </ul>
      </div>
    </section>

    <section class="sec faq" id="faq" aria-labelledby="t-faq">
      <div class="wrap narrow">
{heading("faq", fq["title"])}
{faq}
      </div>
    </section>

    <section class="cta" aria-labelledby="t-cta">
      <div class="wrap cta-in">
        <h2 id="t-cta">{e(cta["title"])}</h2>
        <p>{e(cta["text"])}</p>
        <div class="actions">
          <a class="btn btn-gold" href="/register">{e(cta["button"])}</a>
          <a class="btn btn-line" href="/login">{e(cta["secondary"])}</a>
        </div>
      </div>
    </section>
  </main>

  <footer class="foot">
    <div class="wrap foot-in">
      <div class="foot-brand">
        <img src="/landing/logo-240.webp" width="56" height="56" alt="" loading="lazy">
        <p>{e(ft["about"])}</p>
      </div>
      <nav aria-label="{e(ft["sections_label"])}">
{foot_menu}
      </nav>
      <nav aria-label="{e(ft["links_label"])}">
        <a href="/privacy">{e(ft["privacy"])}</a>
        <a href="/terms">{e(ft["terms"])}</a>
        <a href="/privacy#analytics" data-consent-open>{e(ft["consent"])}</a>
        <a href="/login">{e(ft["login"])}</a>
        <a href="/register">{e(ft["register"])}</a>
        <a href="https://www.instagram.com/al_afifa.7/" rel="noopener">{e(ft["instagram"])}</a>
      </nav>
      <p class="rights">{e(ft["rights"])}</p>
    </div>
  </footer>
  <div class="fab" id="support" hidden>
    <div class="fab-card" id="support-card" role="dialog" aria-labelledby="support-title" hidden>
      <p class="fab-title" id="support-title">{e(ui["support_title"])}</p>
      <p class="fab-text">{e(ui["support_text"])}</p>
      <a class="fab-link" data-kind="whatsapp" target="_blank" rel="noopener noreferrer" hidden>{icon("whatsapp")}<span>{e(ui["support_whatsapp"])}</span></a>
      <a class="fab-link" data-kind="email" hidden>{icon("mail")}<span class="fab-lbl"><span>{e(ui["support_email"])}</span><small dir="ltr"></small></span></a>
    </div>
    <button class="fab-btn" type="button" aria-expanded="false" aria-controls="support-card" aria-label="{e(ui["support_open"])}" data-open="{e(ui["support_open"])}" data-close="{e(ui["support_close"])}">
      <svg class="fab-chat" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 18.5V7a2.5 2.5 0 0 1 2.5-2.5h11A2.5 2.5 0 0 1 20 7v7a2.5 2.5 0 0 1-2.5 2.5H8L4 18.5Z"/><path d="M8.5 9.5h7M8.5 12.5h4.5"/></svg>
      <svg class="fab-x" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg>
    </button>
  </div>
  <script>
    // AF-026: support contact from the admin settings; one source for the contact cards and the floating button.
    (function () {{
      var fab = document.getElementById("support");
      if (!fab || !window.fetch) return;
      fetch("/api/support-contact", {{ headers: {{ accept: "application/json" }} }})
        .then(function (r) {{ return r.ok ? r.json() : null; }})
        .then(function (c) {{
          if (!c) return;
          var href = {{
            whatsapp: c.whatsapp && /^[0-9]{{8,15}}$/.test(c.whatsapp) ? "https://wa.me/" + c.whatsapp : null,
            email: c.email && c.email.indexOf("@") > 0 ? "mailto:" + c.email : null,
          }};
          var shown = {{ whatsapp: c.whatsapp ? "+" + c.whatsapp : "", email: c.email || "" }};
          // contact cards: the «soon» card becomes a link
          document.querySelectorAll("[data-support]").forEach(function (card) {{
            var k = card.getAttribute("data-support");
            if (!href[k]) return;
            var a = document.createElement("a");
            a.className = "c-card"; a.href = href[k];
            if (k === "whatsapp") {{ a.target = "_blank"; a.rel = "noopener noreferrer"; }}
            a.appendChild(card.querySelector(".c-ico")); a.appendChild(card.querySelector(".c-title"));
            var v = document.createElement("span"); v.className = "c-value"; v.dir = "ltr"; v.textContent = shown[k];
            a.appendChild(v); card.replaceWith(a);
          }});
          // floating button
          var any = false;
          fab.querySelectorAll(".fab-link").forEach(function (l) {{
            var k = l.getAttribute("data-kind");
            if (!href[k]) return;
            l.href = href[k]; l.hidden = false; any = true;
            if (k === "email") l.querySelector("small").textContent = c.email;
          }});
          if (!any) return;
          fab.hidden = false;
          var btn = fab.querySelector(".fab-btn"), card = document.getElementById("support-card");
          function setOpen(o) {{
            card.hidden = !o; btn.setAttribute("aria-expanded", String(o));
            btn.setAttribute("aria-label", btn.getAttribute(o ? "data-close" : "data-open"));
            fab.classList.toggle("is-open", o);
          }}
          btn.addEventListener("click", function () {{ setOpen(card.hidden); }});
          document.addEventListener("keydown", function (ev) {{ if (ev.key === "Escape" && !card.hidden) {{ setOpen(false); btn.focus(); }} }});
          document.addEventListener("pointerdown", function (ev) {{ if (!card.hidden && !fab.contains(ev.target)) setOpen(false); }});
          // tuck the button away while a «انضمي إلينا» button row passes under it
          if ("IntersectionObserver" in window) {{
            var io, rows = document.querySelectorAll(".actions"), hits = new Set();
            var watch = function () {{
              if (io) io.disconnect();
              hits.clear(); fab.classList.remove("is-tucked");
              io = new IntersectionObserver(function (es) {{
                es.forEach(function (x) {{ if (x.isIntersecting) hits.add(x.target); else hits.delete(x.target); }});
                fab.classList.toggle("is-tucked", hits.size > 0 && card.hidden);
              }}, {{ rootMargin: "-" + Math.max(0, innerHeight - 96) + "px 0px 0px 0px" }});
              rows.forEach(function (r) {{ io.observe(r); }});
            }};
            watch(); addEventListener("resize", watch);
          }}
        }})
        .catch(function () {{}});
    }})();
  </script>
  <script>
    // AF-025: phone menu. Without this script the section links stay in the header.
    (function () {{
      var d = document.getElementById("menu-panel"), b = document.querySelector(".burger");
      if (!d || !document.documentElement.classList.contains("has-panel")) return;
      b.addEventListener("click", function () {{ d.showModal(); b.setAttribute("aria-expanded", "true"); }});
      d.querySelector(".pm-close").addEventListener("click", function () {{ d.close(); }});
      d.addEventListener("close", function () {{ b.setAttribute("aria-expanded", "false"); }});
      // a tap outside the panel lands on the dialog itself (its backdrop); a chosen link closes it
      d.addEventListener("click", function (ev) {{ if (ev.target === d || ev.target.closest("a")) d.close(); }});
      // keep Tab inside the open panel
      d.addEventListener("keydown", function (ev) {{
        if (ev.key !== "Tab") return;
        var f = d.querySelectorAll("a[href], button"), first = f[0], last = f[f.length - 1];
        if (ev.shiftKey && document.activeElement === first) {{ ev.preventDefault(); last.focus(); }}
        else if (!ev.shiftKey && document.activeElement === last) {{ ev.preventDefault(); first.focus(); }}
      }});
      matchMedia("(min-width: 861px)").addEventListener("change", function (m) {{ if (m.matches && d.open) d.close(); }});
    }})();
  </script>
</body>
</html>
"""


def main() -> None:
    files = {"ar": "content.json", "en": "content.en.json", "fr": "content.fr.json"}
    data = {lang: load(name) for lang, name in files.items()}
    ref = shape(data["ar"])
    bad = [files[lang] for lang, c in data.items() if shape(c) != ref]
    if bad:
        sys.exit(f"keys differ from content.json: {', '.join(bad)}")
    home = load("home.json")["home"]
    if home not in HOME_CHOICES:
        sys.exit(f'home.json: "home" must be one of {", ".join(HOME_CHOICES)}, not {home!r}')
    site = HERE / "site"
    backups = {"ar": site / "preview" / "home-v1.html", "en": site / "preview" / "home-v1-en.html"}
    outputs = {"ar": site / "index.html", "en": site / "en.html"}
    (site / "preview").mkdir(exist_ok=True)
    for lang, c in data.items():
        html = render(c, lang)
        kept = render(c, lang, backup=True)
        if lang not in outputs:
            print(f"checked {files[lang]} (not published)")
            continue
        backups[lang].write_text(kept, encoding="utf-8", newline="\n")
        print(f"wrote {backups[lang].relative_to(HERE)}")
        if home == "v1":
            outputs[lang].write_text(html, encoding="utf-8", newline="\n")
            print(f"wrote {outputs[lang].relative_to(HERE)} (the home page)")
    # The designs at /1, /2, /3, and the home page when one of them is chosen.
    runpy.run_path(str(HERE / "previews" / "build.py"), run_name="__main__")


main()
