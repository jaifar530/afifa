"""AF-028 design 2, «الرحلة» (the scroll story): one academic year told by scrolling, from before
dawn to daylight. Each chapter is a tall section whose stage sticks while its drawn parts assemble
with scroll position (d2.js sets --p on the chapter; d2.css maps it to transforms).

Content stays in DOM order. Without script, or with reduced motion, every chapter is a plain,
complete section (the pinned staging is an enhancement that d2.js switches on).
Structure only; texts come from the content files."""
from common import (ARCH, SECTIONS, burger, contact_items, e, font_face, head, menu_panel, numf, other, preview_bar,
                    scripts, star, support_fab, url)

FACES = "".join([
    font_face("Kufam", "kufam-arabic-wght-normal.woff2", "400 900", "arabic"),
    font_face("Kufam", "kufam-latin-wght-normal.woff2", "400 900", "latin"),
    font_face("Alexandria", "alexandria-arabic-wght-normal.woff2", "300 700", "arabic"),
    font_face("Alexandria", "alexandria-latin-wght-normal.woff2", "300 700", "latin"),
])

# Runs before the first paint: switch the pinned staging on (so the layout does not jump), and
# switch it off again if d2.js never arrives.
EARLY = """<script>
    (function () {
      var d = document.documentElement;
      if (matchMedia("(prefers-reduced-motion: reduce)").matches || !window.CSS || !CSS.supports("position", "sticky")) return;
      d.classList.add("pin");
      setTimeout(function () { if (!window.__d2) d.classList.remove("pin"); }, 5000);
    })();
  </script>"""


def k(s: float, en: float) -> str:
    """Inline custom properties: this part moves while the chapter's progress goes from s to en."""
    return f'style="--s:{s};--e:{en}"'


def beat(a: float, b: float, inner: str, id_: str = "", cls: str = "") -> str:
    """A block of text shown while the chapter's progress is between a and b (pinned mode)."""
    i = f' id="{id_}"' if id_ else ""
    c = f" {cls}" if cls else ""
    return f'<div class="beat{c}"{i} data-a="{a}" data-b="{b}">\n{inner}\n          </div>'


LANTERN = """<svg viewBox="0 0 200 420" aria-hidden="true">
              <path class="chain" d="M100 0V96"/>
              <circle cx="100" cy="104" r="8"/>
              <path d="M100 112c-18 6-40 20-40 58h80c0-38-22-52-40-58Z"/>
              <rect x="54" y="170" width="92" height="11" rx="3"/>
              <path d="M58 181h84l10 151H48Z"/>
              <g class="flame">
                <path d="M61 318v-82c0-22 11-32 11-38 0 6 11 16 11 38v82Z"/>
                <path d="M89 318v-82c0-22 11-32 11-38 0 6 11 16 11 38v82Z"/>
                <path d="M117 318v-82c0-22 11-32 11-38 0 6 11 16 11 38v82Z"/>
              </g>
              <rect x="44" y="332" width="112" height="12" rx="3"/>
              <path d="M56 344l-6 18h100l-6-18"/>
              <circle cx="100" cy="372" r="5"/>
            </svg>"""

# One page of the open book, drawn for the right-hand side (the spine is its left edge).
PAGE = """<svg viewBox="0 0 150 190" aria-hidden="true" preserveAspectRatio="none">
                <path class="sheet" d="M0 30C40 10 92 6 150 16v156C92 162 40 166 0 186Z"/>
                <g class="lines">
                  <path pathLength="1" d="M14 48c36-14 78-17 122-10"/>
                  <path pathLength="1" d="M14 66c36-14 78-17 122-10"/>
                  <path pathLength="1" d="M14 84c36-14 78-17 122-10"/>
                  <path pathLength="1" d="M14 102c36-14 78-17 122-10"/>
                  <path pathLength="1" d="M14 120c36-14 78-17 122-10"/>
                  <path pathLength="1" d="M14 138c36-14 78-17 122-10"/>
                  <path pathLength="1" d="M14 156c36-14 78-17 122-10"/>
                </g>
              </svg>"""

COVER = """<svg viewBox="0 0 320 120" aria-hidden="true"><path d="M4 8c58 4 112 22 156 62C204 30 258 12 316 8v52c-58 4-112 18-156 58C116 78 62 64 4 60Z"/></svg>"""

MUSHAF = """<svg viewBox="0 0 200 150" aria-hidden="true">
                <rect class="cover" x="4" y="4" width="192" height="142" rx="8"/>
                <rect class="tool" x="18" y="18" width="164" height="114" rx="3"/>
                <g class="tool" transform="translate(100 75)"><rect x="-26" y="-26" width="52" height="52"/><rect x="-26" y="-26" width="52" height="52" transform="rotate(45)"/><circle r="11"/></g>
                <path class="tool" d="M18 38h20V18M162 18v20h20M182 112h-20v20M38 132v-20H18"/>
              </svg>"""

STEPS = """<svg viewBox="0 0 400 400" aria-hidden="true" preserveAspectRatio="none">
              <path class="rise" d="M10 340h90v-80h90v-80h90v-80h110v300H10Z"/>
              <path class="tread" pathLength="1" d="M10 340h90v-80h90v-80h90v-80h110"/>
            </svg>"""

SCHOOL = """<svg viewBox="0 0 300 300" aria-hidden="true">
              <path d="M150 34c-26 10-46 26-46 54h92c0-28-20-44-46-54Z"/>
              <path d="M150 34V14"/>
              <circle cx="150" cy="10" r="4"/>
              <path d="M40 88h220v190H40Z"/>
              <path d="M124 278v-78c0-22 14-34 26-42 12 8 26 20 26 42v78"/>
              <path d="M62 190v-44c0-12 8-19 14-23 6 4 14 11 14 23v44ZM210 190v-44c0-12 8-19 14-23 6 4 14 11 14 23v44Z"/>
              <path d="M20 278h260"/>
            </svg>"""

PIN = """<svg viewBox="0 0 60 80" aria-hidden="true"><path d="M30 76S6 50 6 30a24 24 0 0 1 48 0c0 20-24 46-24 46Z"/><circle cx="30" cy="30" r="9"/></svg>"""

PHONE = f"""<svg viewBox="0 0 180 320" aria-hidden="true">
              <rect class="body" x="6" y="6" width="168" height="308" rx="26"/>
              <path d="M74 24h32"/>
              <path class="in" d="M52 210v-70c0-30 22-46 38-60 16 14 38 30 38 60v70Z"/>
              <path class="wave" d="M58 250v20M74 240v40M90 232v56M106 240v40M122 250v20"/>
            </svg>"""

# A door leaf: the right half of the arch (the hinge is its right edge).
LEAF = """<svg viewBox="0 0 106 292" aria-hidden="true" preserveAspectRatio="none">
              <path class="leaf" d="M0 0c56 44 106 78 106 142v150H0Z"/>
              <path class="lat" d="M0 60l106 110M0 130l106 110M0 200l88 92M106 130L0 240M106 200L0 292M84 96L0 170M40 30L0 70"/>
            </svg>"""


def render(C: dict, X: dict, lang: str) -> str:
    rtl = lang == "ar"
    num = numf(lang)
    ui, h, hl, ab, sv, hv, ct, fq, cta, ft = (
        C[k_] for k_ in ("ui", "hero", "highlights", "about", "services", "harvest", "contact", "faq", "cta", "footer")
    )
    soon = f'<span class="soon">{e(ui["soon"])}</span>'
    o = other(lang)

    def val(x):
        return e(x) if x is not None else soon

    menu = "\n".join(f'          <li><a href="#{s}">{e(ui["menu"][s])}</a></li>' for s in SECTIONS)
    stops = "\n".join(
        f'      <li><a href="#{s}"><span>{e(ui["menu"][s])}</span></a></li>' for s in SECTIONS
    )
    foot_menu = "\n".join(f'        <a href="#{s}">{e(ui["menu"][s])}</a>' for s in SECTIONS)
    facts = "\n".join(f"              <li>{star()}<span>{e(x)}</span></li>" for x in h["facts"])
    fo, tm = ab["founder"], ab["team"]

    # goals: each star flies to its line
    fly = [(-34, -18, -80), (30, -26, 70), (-26, 22, -50), (36, 16, 95)]
    goals = "\n".join(
        f'              <li class="k" style="--s:{0.08 + i * 0.2:.2f};--e:{0.24 + i * 0.2:.2f};--dx:{fly[i][0]};--dy:{fly[i][1]};--rot:{fly[i][2]}deg">'
        f'<span class="g-star" aria-hidden="true">{star()}<b>{num(i + 1)}</b></span><p>{e(x)}</p></li>'
        for i, x in enumerate(ab["goals"]["items"])
    )

    # ranks: the content lists them from the leader down; the climb shows them from the student up
    ranks = tm["ranks"]
    n = len(ranks)
    spans = [(0.12, 0.30), (0.30, 0.48), (0.48, 0.66), (0.66, 0.82)]
    rank_beats = "\n          ".join(
        beat(*spans[n - 1 - i], f"""            <p class="rank-label">{e(r["label"])}</p>
            <h3 class="rank-name">{e(r["name"])}</h3>
            <p>{e(r["text"])}</p>""", cls="rank")
        for i, r in enumerate(ranks)
    )
    treads = "\n".join(
        f'            <span class="tread-name t{n - i} k" {k(spans[n - 1 - i][0] - 0.03, spans[n - 1 - i][0] + 0.03)}>{e(r["name"])}</span>'
        for i, r in enumerate(ranks)
    )

    def rows(items):
        return "\n".join(f'              <div><dt>{e(it["title"])}</dt><dd>{val(it["text"])}</dd></div>' for it in items)

    les = sv["lessons"]["items"]
    lesson_spans = [(0.30, 0.48), (0.48, 0.66), (0.66, 0.80)]
    lesson_beats = "\n          ".join(
        beat(*lesson_spans[i], f"""            <p class="over">{e(sv["lessons"]["title"])}</p>
            <h3>{e(it["title"])}</h3>
            <p class="big">{val(it["text"])}</p>""", id_="lessons" if i == 0 else "")
        for i, it in enumerate(les)
    )
    activities = "\n".join(f"              <li>{star()}<span>{e(x)}</span></li>" for x in sv["activities"]["items"])
    tiles = "\n".join(
        f'          <li><p class="tile-num">{e(num(it["value"])) if it["value"] is not None else soon}</p>'
        f'<p class="tile-label">{e(it["label"])}</p></li>'
        for it in hv["items"]
    )
    news = "\n".join(f'          <li><h3>{e(it["title"])}</h3><p>{e(it["text"])}</p>{soon}</li>' for it in hl["items"])
    faq = "\n".join(
        f"""        <details>
          <summary>{e(it["q"])}</summary>
          <p>{e(it["a"])}</p>
        </details>"""
        for it in fq["items"]
    )
    brief = ab["brief"]

    return f"""{head(2, lang, C, X, "d2.css", ["kufam-arabic-wght-normal.woff2", "alexandria-arabic-wght-normal.woff2"] if rtl else ["kufam-latin-wght-normal.woff2", "alexandria-latin-wght-normal.woff2"], "#0B1B4A", FACES)}
<body>
  {EARLY}
  <a class="skip" href="#main">{e(ui["skip"])}</a>
  <div class="sky" aria-hidden="true"><i class="sky-dawn"></i><i class="sky-day"></i><i class="sky-stars"></i><i class="sky-sun"></i></div>
  <header class="hdr">
    <a class="brand" href="#home" aria-label="{e(ui["home_label"])}">
      <span class="brand-logo"><img src="/landing/logo-240.webp" width="40" height="40" alt=""></span>
      <span class="brand-name">{e(ui["brand"])}</span>
    </a>
    <nav class="menu" aria-label="{e(ui["nav_label"])}">
      <ul>
{menu}
      </ul>
    </nav>
    <div class="hdr-acts">
      <a class="lang" href="{url(2, o)}" hreflang="{o}" lang="{o}" aria-label="{e(ui["other_lang_label"])}">{e(ui["other_lang"])}</a>
      <a class="hdr-login" href="/login">{e(ui["login"])}</a>
      <a class="btn btn-sm" href="/register">{e(ui["register"])}</a>
      {burger(C)}
    </div>
  </header>
  <nav class="stops" aria-label="{e(X["d2"]["stops_label"])}">
    <ol>
{stops}
    </ol>
  </nav>
{menu_panel(2, lang, C)}

  <main id="main">
    <section class="scene dark s-home" id="home" data-sky="0" style="--len:1.7" aria-labelledby="t-home">
      <div class="stage">
        <div class="art art-home">
          <svg class="part arch-outer" viewBox="0 0 240 304" aria-hidden="true"><path d="{ARCH}"/></svg>
          <div class="part arch-plate">
            <svg viewBox="0 0 240 304" aria-hidden="true"><path d="{ARCH}"/></svg>
            <img src="/landing/logo-480.webp" width="480" height="482" alt="">
          </div>
          <span class="part tw tw-1">{star()}</span><span class="part tw tw-2">{star()}</span><span class="part tw tw-3">{star()}</span><span class="part tw tw-4">{star()}</span>
        </div>
        <div class="copy">
          {beat(0, 1, f'''            <p class="kicker">{e(h["kicker"])}</p>
            <h1 id="t-home">{e(h["title"])}</h1>
            <p class="subtitle">{e(h["subtitle"])}</p>
            <p class="slogan">{e(h["slogan"])}</p>
            <div class="actions">
              <a class="btn" href="/register">{e(h["primary"])}</a>
              <a class="btn btn-ghost" href="/login">{e(h["secondary"])}</a>
            </div>
            <ul class="facts" aria-label="{e(h["facts_label"])}">
{facts}
            </ul>''')}
        </div>
        <p class="cue"><span>{e(X["d2"]["cue"])}</span><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v15M6 13l6 6 6-6"/></svg></p>
      </div>
    </section>

    <section class="scene dark s-about" id="about" data-sky="0.1" style="--len:3.6" aria-labelledby="t-about">
      <div class="stage">
        <div class="art art-lantern">
          <span class="part glow k" {k(0.16, 0.42)}></span>
          <span class="part lantern k" {k(0, 0.18)}>
            <span class="lit k" {k(0.18, 0.36)}>{LANTERN}</span>
          </span>
          <span class="part sp sp-1 k" {k(0.3, 0.44)}>{star()}</span><span class="part sp sp-2 k" {k(0.36, 0.5)}>{star()}</span><span class="part sp sp-3 k" {k(0.42, 0.56)}>{star()}</span>
        </div>
        <div class="copy">
          {beat(0, 0.36, f'''            <h2 id="t-about">{e(ab["title"])}</h2>
            <h3>{e(ab["brief_title"])}</h3>
            <p>{e(brief[0])}</p>''', id_="about-brief")}
          {beat(0.36, 0.64, f'''            <p class="big">{e(brief[1])}</p>''')}
          {beat(0.64, 1, f'''            <p class="over">{e(fo["label"])}</p>
            <h3 class="name">{e(fo["name"])}</h3>
            <p class="role">{e(fo["role"])}</p>
            <p class="small">{e(fo["title"])}</p>''', id_="founder")}
        </div>
      </div>
    </section>

    <section class="scene dark s-book" data-sky="0.25" style="--len:3.2" aria-label="{e(ab["vision"]["title"])} / {e(ab["mission"]["title"])}">
      <div class="stage">
        <div class="art art-book">
          <span class="part cover k" {k(0, 0.14)}>{COVER}</span>
          <span class="part page page-1 k" {k(0.04, 0.24)}><span class="draw k" {k(0.12, 0.46)}>{PAGE}</span></span>
          <span class="part page page-2 k" {k(0.04, 0.24)}><span class="draw k" {k(0.54, 0.88)}>{PAGE}</span></span>
        </div>
        <div class="copy">
          {beat(0, 0.52, f'''            <h3 class="title">{e(ab["vision"]["title"])}</h3>
            <p class="big">{e(ab["vision"]["text"])}</p>''', id_="vision")}
          {beat(0.52, 1, f'''            <h3 class="title">{e(ab["mission"]["title"])}</h3>
            <p class="big">{e(ab["mission"]["text"])}</p>''', id_="mission")}
        </div>
      </div>
    </section>

    <section class="scene dark s-goals" id="goals" data-sky="0.38" style="--len:3.2" aria-labelledby="t-goals">
      <div class="stage">
        <span class="wheel" aria-hidden="true">{star()}</span>
        <div class="copy wide">
          <div class="beat" data-a="0" data-b="1">
            <h3 class="title" id="t-goals">{e(ab["goals"]["title"])}</h3>
            <ol class="goals">
{goals}
            </ol>
          </div>
        </div>
      </div>
    </section>

    <section class="scene dark s-team" id="team" data-sky="0.5" style="--len:5.2" aria-labelledby="t-team">
      <div class="stage">
        <div class="art art-steps">
          <span class="part steps k" {k(0.02, 0.14)}>{STEPS}</span>
{treads}
          <span class="part climber" aria-hidden="true">{star()}</span>
        </div>
        <div class="copy">
          {beat(0, 0.12, f'''            <h3 class="title" id="t-team">{e(tm["title"])}</h3>
            <p class="big">{e(tm["intro"])}</p>''')}
          {rank_beats}
          {beat(0.82, 0.97, f'''            <h3>{e(tm["rule_title"])}</h3>
            <p>{e(tm["rule"])}</p>''')}
        </div>
      </div>
    </section>

    <section class="scene light s-stand" id="services" data-sky="1" style="--len:5.4" aria-labelledby="t-services">
      <div class="stage">
        <div class="art art-stand">
          <span class="part leaf-a k" {k(0, 0.16)}></span>
          <span class="part leaf-b k" {k(0, 0.16)}></span>
          <span class="part mushaf k" {k(0.14, 0.3)}><span class="shut k" {k(0.34, 0.42)}>{MUSHAF}</span></span>
          <span class="part open k" {k(0.36, 0.48)}>
            <span class="page page-1"><span class="draw half k" {k(0.5, 0.66)}>{PAGE}</span></span>
            <span class="page page-2">{PAGE}</span>
            <span class="band k" {k(0.5, 0.6)}></span>
          </span>
          <span class="part orb orb-1 k" {k(0.8, 0.86)}>{star()}</span><span class="part orb orb-2 k" {k(0.83, 0.89)}>{star()}</span><span class="part orb orb-3 k" {k(0.86, 0.92)}>{star()}</span><span class="part orb orb-4 k" {k(0.89, 0.95)}>{star()}</span>
        </div>
        <div class="copy">
          {beat(0, 0.14, f'''            <h2 id="t-services">{e(sv["title"])}</h2>
            <p class="big">{e(sv["intro"])}</p>''')}
          {beat(0.14, 0.30, f'''            <p class="over">{e(sv["audience"]["title"])}</p>
            <h3>{e(sv["audience"]["lead"])}</h3>
            <p>{e(sv["audience"]["text"])}</p>''', id_="audience")}
          {lesson_beats}
          {beat(0.80, 1, f'''            <h3>{e(sv["activities"]["title"])}</h3>
            <ul class="acts">
{activities}
            </ul>''', id_="activities")}
        </div>
      </div>
    </section>

    <section class="scene light s-place" data-sky="1" style="--len:3.2" aria-label="{e(sv["place"]["title"])}">
      <div class="stage">
        <div class="art art-place">
          <span class="part school k" {k(0.5, 0.64)}>{SCHOOL}</span>
          <span class="part pin-drop k" {k(0.04, 0.2)}><span class="k" {k(0.5, 0.6)}>{PIN}</span></span>
          <span class="part phone k" {k(0.5, 0.66)}>{PHONE}</span>
        </div>
        <div class="copy">
          {beat(0, 0.5, f'''            <h3 class="title">{e(sv["place"]["title"])}</h3>
            <dl class="rows">
{rows(sv["place"]["items"])}
            </dl>''', id_="place")}
          {beat(0.5, 1, f'''            <h3 class="title">{e(sv["platform"]["title"])}</h3>
            <p class="big">{e(sv["platform"]["text"])}</p>
            <a class="btn" href="/login">{e(sv["platform"]["button"])}</a>''', id_="platform")}
        </div>
      </div>
    </section>

    <section class="flow light" id="harvest" data-sky="1" aria-labelledby="t-harvest">
      <div class="wrap">
        <h2 id="t-harvest">{e(hv["title"])}</h2>
        <p class="sec-intro">{e(hv["intro"])}</p>
        <ul class="tiles">
{tiles}
        </ul>
        <h3 class="title sub" id="t-hl">{e(hl["title"])}</h3>
        <p class="sec-intro">{e(hl["intro"])}</p>
        <ul class="news" aria-labelledby="t-hl">
{news}
        </ul>
      </div>
    </section>

    <section class="flow light" id="contact" data-sky="1" aria-labelledby="t-contact">
      <div class="wrap">
        <h2 id="t-contact">{e(ct["title"])}</h2>
        <p class="sec-intro">{e(ct["intro"])}</p>
        <ul class="c-grid">
{contact_items(C)}
        </ul>
      </div>
    </section>

    <section class="flow light" id="faq" data-sky="1" aria-labelledby="t-faq">
      <div class="wrap narrow">
        <h2 id="t-faq">{e(fq["title"])}</h2>
{faq}
      </div>
    </section>

    <section class="scene light s-join" data-sky="1" style="--len:2" aria-labelledby="t-cta">
      <div class="stage">
        <div class="art art-door">
          <span class="part door-light k" {k(0.1, 0.8)}></span>
          <span class="part door-logo k" {k(0.3, 0.8)}><img src="/landing/logo-480.webp" width="480" height="482" alt="" loading="lazy"></span>
          <span class="part door-clip">
            <span class="part leaf leaf-1 k" {k(0.08, 0.8)}>{LEAF}</span>
            <span class="part leaf leaf-2 k" {k(0.08, 0.8)}>{LEAF}</span>
          </span>
          <svg width="0" height="0" class="defs" aria-hidden="true" focusable="false"><defs><clipPath id="door-clip" clipPathUnits="objectBoundingBox"><path transform="scale(0.0041667 0.0032895)" d="{ARCH}"/></clipPath></defs></svg>
          <svg class="part door-frame" viewBox="0 0 240 304" aria-hidden="true"><path d="{ARCH}"/></svg>
        </div>
        <div class="copy">
          <div class="beat" data-a="0" data-b="2">
            <h2 id="t-cta">{e(cta["title"])}</h2>
            <p class="big">{e(cta["text"])}</p>
            <div class="actions">
              <a class="btn" href="/register">{e(cta["button"])}</a>
              <a class="btn btn-ghost" href="/login">{e(cta["secondary"])}</a>
            </div>
          </div>
        </div>
      </div>
    </section>
  </main>

  <footer class="foot" data-sky="1">
    <div class="wrap foot-in">
      <div class="foot-brand">
        <span class="foot-logo"><img src="/landing/logo-240.webp" width="56" height="56" alt="" loading="lazy"></span>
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
{support_fab(C)}
{preview_bar(2, lang, X)}
{scripts("common.js", "d2.js")}
</body>
</html>
"""
