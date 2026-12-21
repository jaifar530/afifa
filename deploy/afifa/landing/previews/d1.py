"""AF-028 design 1, «المجلس» (the film): video hero in the initiative's own illustrated style,
facts as speech bubbles, FAQ as a conversation. Structure only; texts come from the content files.
An element marked data-rv comes in once as it scrolls into view (d1.js, d1.css "entrances"); the value names the move."""
from common import (ARCH, P, SECTIONS, V1, burger, contact_items, e, film, font_face, head, icon, menu_panel, numf, other,
                    preview_bar, scripts, star, support_fab, url)

FACES = "".join([
    font_face("Baloo Bhaijaan 2", "baloo-bhaijaan-2-arabic-wght-normal.woff2", "400 800", "arabic"),
    font_face("Baloo Bhaijaan 2", "baloo-bhaijaan-2-latin-wght-normal.woff2", "400 800", "latin"),
])


def where(X: dict) -> str:
    """Where the circles meet: six places in a row. d1.js turns the row into a pinned stage in which the
    same circle of four stays put while the places travel past behind it. The places are the founder's
    list (extra*.json, "where"); the pictures carry no lettering, every name is text.
    The first place is a desk scene with an empty laptop screen; the video call on that screen is drawn
    here (the four students' tiles and plain icon shapes), so the students are the same pictures that
    take their seats in the circle."""
    w, m = X["where"], f"{P}/media"

    def plate(name: str, alt: str) -> str:
        return (
            f'<img class="jr-plate" src="{m}/where-{name}-1600.webp" srcset="{m}/where-{name}-960.webp 960w, '
            f'{m}/where-{name}-1600.webp 1600w" sizes="(max-width: 860px) 220vw, 1400px" width="1600" height="905" '
            f'alt="{e(alt)}" loading="lazy" decoding="async">'
            f'<img class="jr-grp" src="{m}/where-circle-800.webp" width="800" height="437" alt="" loading="lazy" decoding="async">'
        )

    def place(name: str, pic: str, indent: str, cls: str = "") -> str:
        return (
            f'{indent}<li class="jr-place{cls}">\n{indent}  <div class="jr-pic">{pic}</div>\n'
            f'{indent}  <p class="jr-name">{e(name)}</p>\n{indent}</li>'
        )

    mic = (
        '<svg viewBox="0 0 24 24"><path d="M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3Z" fill="currentColor"/>'
        '<path d="M6 11a6 6 0 0 0 12 0M12 17v4" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></svg>'
    )
    cam = '<svg viewBox="0 0 24 24" fill="currentColor"><rect x="3" y="7" width="12" height="10" rx="2.5"/><path d="m16.5 11 4.5-3v8l-4.5-3Z"/></svg>'
    end = '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M2.5 14.2c5.2-5.6 13.8-5.6 19 0l-2.3 2.8-3.9-1.9v-2.5c-2.2-.7-4.4-.7-6.6 0v2.5l-3.9 1.9Z"/></svg>'
    tiles = "".join(
        f'<span class="jr-tile jr-tile-{k}"><img src="{m}/where-s{k}-320.webp" width="320" height="400" alt="" '
        f'loading="lazy" decoding="async"><i class="jr-mic">{mic}</i></span>' for k in (1, 2, 3, 4)
    )
    call = (
        f'<div class="jr-desk"><img class="jr-desk-img" src="{m}/where-desk-1600.webp" srcset="{m}/where-desk-960.webp 960w, '
        f'{m}/where-desk-1600.webp 1600w" sizes="(max-width: 860px) 160vw, 1140px" width="1600" height="1600" '
        f'alt="{e(w["alt_online"])}" loading="lazy" decoding="async">'
        f'<div class="jr-screen" aria-hidden="true"><div class="jr-ui"><span class="jr-bar"><i>{mic}</i><i>{cam}</i>'
        f'<i class="jr-end">{end}</i></span></div><div class="jr-grid">{tiles}</div></div></div>'
    )
    campus = "\n".join(
        place(n, plate(k, a), "                  ")
        for n, k, a in zip(w["campus_places"], ("lounge", "musalla", "garden", "library"), w["alt_campus"])
    )
    stops = "".join(f'<span class="jr-stop"><i></i><b>{e(s)}</b></span>' for s in (w["online"], w["residence"], *w["campus_places"]))
    return f"""      <script>if(window.innerHeight>=560&&!matchMedia("(prefers-reduced-motion: reduce)").matches&&window.CSS&&CSS.supports("width","1cqw"))document.documentElement.classList.add("jr-on");</script>
      <div class="jr" id="where" data-jr>
        <div class="jr-pin">
          <div class="wrap jr-in">
            <div class="jr-head" data-rv="fade">
              <h3 id="t-where">{e(w["title"])}</h3>
              <p>{e(w["lead"])}</p>
            </div>
            <div class="jr-frame">
              <ol class="jr-list" role="list" aria-label="{e(w["list_label"])}">
{place(w["online"], call, "                ", " jr-online")}
{place(w["residence"], plate("res", w["alt_residence"]), "                ")}
                <li class="jr-campus">
                  <p class="jr-campus-title" id="t-campus">{e(w["campus"])}</p>
                  <ol class="jr-sub" role="list" aria-labelledby="t-campus">
{campus}
                  </ol>
                </li>
              </ol>
              <img class="jr-circle" src="{m}/where-circle-1400.webp" srcset="{m}/where-circle-800.webp 800w, {m}/where-circle-1400.webp 1400w" sizes="(max-width: 860px) 92vw, 640px" width="1400" height="764" alt="" loading="lazy" decoding="async">
            </div>
            <div class="jr-path" aria-hidden="true">
              <span class="jr-span">{e(w["campus"])}</span>
              <span class="jr-rail"><i class="jr-fill"></i><i class="jr-mark"></i></span>
              {stops}
            </div>
          </div>
        </div>
      </div>"""


def render(C: dict, X: dict, lang: str) -> str:
    rtl = lang == "ar"
    num = numf(lang)
    ui, h, hl, ab, sv, hv, ct, fq, cta, ft = (
        C[k] for k in ("ui", "hero", "highlights", "about", "services", "harvest", "contact", "faq", "cta", "footer")
    )
    soon = f'<span class="soon">{e(ui["soon"])}</span>'
    o = other(lang)

    def val(x):
        return e(x) if x is not None else soon

    menu = "\n".join(f'          <li><a href="#{s}">{e(ui["menu"][s])}</a></li>' for s in SECTIONS)
    foot_menu = "\n".join(f'        <a href="#{s}">{e(ui["menu"][s])}</a>' for s in SECTIONS)
    says = "\n".join(f'        <li class="bubble say say-{i}">{e(x)}</li>' for i, x in enumerate(h["facts"], 1))
    brief = "\n".join(f"            <p>{e(x)}</p>" for x in ab["brief"])
    fo, tm = ab["founder"], ab["team"]
    goals = "\n".join(
        f'            <li data-rv="goal"><span class="goal-num" aria-hidden="true">{num(i)}</span><p>{e(x)}</p></li>'
        for i, x in enumerate(ab["goals"]["items"], 1)
    )
    ranks = "\n".join(
        f"""            <li class="step step-{i}" data-rv="step">
              <p class="step-name">{e(r["name"])}</p>
              <p class="step-label">{e(r["label"])}</p>
              <p>{e(r["text"])}</p>
            </li>"""
        for i, r in enumerate(tm["ranks"], 1)
    )

    def rows(items):
        return "\n".join(f'              <div><dt>{e(it["title"])}</dt><dd>{val(it["text"])}</dd></div>' for it in items)

    activities = "\n".join(f"              <li>{star()}<span>{e(x)}</span></li>" for x in sv["activities"]["items"])
    tiles = "\n".join(
        f"""          <li data-rv="pop">
            <p class="tile-num">{e(num(it["value"])) if it["value"] is not None else soon}</p>
            <p class="tile-label">{e(it["label"])}</p>
          </li>"""
        for it in hv["items"]
    )
    frames = "\n".join(
        f"""          <li data-rv="card">
            <div class="frame">{icon(it["icon"], "frame-ico")}{soon}</div>
            <h3>{e(it["title"])}</h3>
            <p>{e(it["text"])}</p>
          </li>"""
        for it in hl["items"]
    )
    talk = "\n".join(
        f"""          <div class="qa" data-rv="talk">
            <h3 class="bubble q">{e(it["q"])}</h3>
            <p class="bubble a">{e(it["a"])}</p>
          </div>"""
        for it in fq["items"]
    )

    hero_film = film(X, "majlis", "majlis_alt", 1600, 905, "100vw", 1600, 854, "majlis-720.mp4", "majlis-480.mp4", eager=True, cls="hero-film")
    circle = film(X, "circle", "circle_alt", 1280, 724, "(max-width: 900px) 100vw, 620px", 1280, 854, "circle-720.mp4", "circle-480.mp4")
    remote = film(X, "remote", "remote_alt", 1280, 724, "(max-width: 900px) 100vw, 620px", 1280, 854, "remote-720.mp4", "remote-480.mp4")

    return f"""{head(1, lang, C, X, "d1.css", ["baloo-bhaijaan-2-arabic-wght-normal.woff2" if rtl else "baloo-bhaijaan-2-latin-wght-normal.woff2"], "#F6EEDD", FACES, v=V1)}
<body>
  <a class="skip" href="#main">{e(ui["skip"])}</a>
  <header class="hdr">
    <div class="wrap hdr-in">
      <a class="brand" href="#home" aria-label="{e(ui["home_label"])}">
        <img src="/landing/logo-240.webp" width="48" height="48" alt="">
        <span>{e(ui["brand"])}</span>
      </a>
      <nav class="menu" aria-label="{e(ui["nav_label"])}">
        <ul>
{menu}
        </ul>
      </nav>
      <div class="hdr-acts">
        <a class="lang" href="{url(1, o)}" hreflang="{o}" lang="{o}" aria-label="{e(ui["other_lang_label"])}">{e(ui["other_lang"])}</a>
        <a class="hdr-login" href="/login">{e(ui["login"])}</a>
        <a class="btn btn-sm" href="/register">{e(ui["register"])}</a>
        {burger(C)}
      </div>
    </div>
  </header>
{menu_panel(1, lang, C)}

  <main id="main">
    <section class="hero" id="home" aria-labelledby="t-home">
      {hero_film}
      <div class="hero-shade" aria-hidden="true"></div>
      <ul class="says" aria-label="{e(h["facts_label"])}">
{says}
      </ul>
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
      </div>
    </section>

    <section class="sec about" id="about" aria-labelledby="t-about">
      <div class="wrap">
        <h2 id="t-about" data-rv="head">{e(ab["title"])}</h2>
        <div class="scene">
          <div class="scene-text" id="about-brief" data-rv="text">
            <h3>{e(ab["brief_title"])}</h3>
{brief}
          </div>
          <figure class="scene-film" data-rv="film">
            {circle}
            <figcaption>{e(sv["place"]["items"][1]["text"])}</figcaption>
          </figure>
        </div>

        <article class="plate" id="founder" aria-labelledby="t-founder" data-rv="plate">
          <svg class="plate-arch" viewBox="0 0 240 304" aria-hidden="true"><path d="{ARCH}" pathLength="1"/></svg>
          <div>
            <p class="plate-label">{e(fo["label"])}</p>
            <h3 id="t-founder">{e(fo["name"])}</h3>
            <p class="plate-role">{e(fo["role"])}</p>
            <p class="plate-title">{e(fo["title"])}</p>
          </div>
        </article>

        <div class="vm">
          <article class="vm-vision" id="vision" data-rv="card">
            <h3>{e(ab["vision"]["title"])}</h3>
            <p>{e(ab["vision"]["text"])}</p>
          </article>
          <article class="vm-mission" id="mission" data-rv="card">
            <h3>{e(ab["mission"]["title"])}</h3>
            <p>{e(ab["mission"]["text"])}</p>
          </article>
        </div>

        <div class="goals" id="goals">
          <h3 data-rv="rise">{e(ab["goals"]["title"])}</h3>
          <ol>
{goals}
          </ol>
        </div>

        <div class="team" id="team">
          <h3 data-rv="rise">{e(tm["title"])}</h3>
          <p class="team-intro" data-rv="soft">{e(tm["intro"])}</p>
          <ol class="ladder">
{ranks}
          </ol>
          <p class="rule" data-rv="rule"><strong>{e(tm["rule_title"])}:</strong> {e(tm["rule"])}</p>
        </div>
      </div>
    </section>

    <section class="sec services" id="services" aria-labelledby="t-services">
      <div class="wrap">
        <h2 id="t-services" data-rv="head">{e(sv["title"])}</h2>
        <p class="sec-intro" data-rv="soft">{e(sv["intro"])}</p>
        <div class="scene scene-flip">
          <div class="scene-text" id="platform" data-rv="text">
            <h3>{e(sv["platform"]["title"])}</h3>
            <p>{e(sv["platform"]["text"])}</p>
            <a class="btn" href="/login">{e(sv["platform"]["button"])}</a>
          </div>
          <figure class="scene-film" data-rv="film">
            {remote}
            <figcaption>{e(sv["place"]["items"][0]["text"])}</figcaption>
          </figure>
        </div>
      </div>
{where(X)}
      <div class="wrap">
        <div class="svc">
          <article id="audience" data-rv="line">
            <h3>{e(sv["audience"]["title"])}</h3>
            <p class="svc-lead">{e(sv["audience"]["lead"])}</p>
            <p>{e(sv["audience"]["text"])}</p>
          </article>
          <article id="lessons" data-rv="line">
            <h3>{e(sv["lessons"]["title"])}</h3>
            <dl>
{rows(sv["lessons"]["items"])}
            </dl>
          </article>
          <article id="place" data-rv="line">
            <h3>{e(sv["place"]["title"])}</h3>
            <dl>
{rows(sv["place"]["items"])}
            </dl>
          </article>
          <article id="activities" data-rv="line">
            <h3>{e(sv["activities"]["title"])}</h3>
            <ul class="acts">
{activities}
            </ul>
          </article>
        </div>
      </div>
    </section>

    <section class="sec harvest" id="harvest" aria-labelledby="t-harvest">
      <div class="wrap">
        <h2 id="t-harvest" data-rv="head">{e(hv["title"])}</h2>
        <p class="sec-intro" data-rv="soft">{e(hv["intro"])}</p>
        <ul class="tiles">
{tiles}
        </ul>
      </div>
    </section>

    <section class="sec reel" aria-labelledby="t-hl">
      <div class="wrap">
        <h2 id="t-hl" data-rv="head">{e(hl["title"])}</h2>
        <p class="sec-intro" data-rv="soft">{e(hl["intro"])}</p>
        <ul class="frames">
{frames}
        </ul>
      </div>
    </section>

    <section class="sec contact" id="contact" aria-labelledby="t-contact">
      <div class="wrap">
        <h2 id="t-contact" data-rv="head">{e(ct["title"])}</h2>
        <p class="sec-intro" data-rv="soft">{e(ct["intro"])}</p>
        <ul class="c-grid">
{contact_items(C, li_attr=' data-rv="card"')}
        </ul>
      </div>
    </section>

    <section class="sec faq" id="faq" aria-labelledby="t-faq">
      <div class="wrap narrow">
        <h2 id="t-faq" data-rv="head">{e(fq["title"])}</h2>
        <div class="talk">
{talk}
        </div>
      </div>
    </section>

    <section class="cta" aria-labelledby="t-cta">
      <div class="wrap">
        <div class="bubble cta-bubble" data-rv="cta">
          <h2 id="t-cta">{e(cta["title"])}</h2>
          <p>{e(cta["text"])}</p>
          <div class="actions">
            <a class="btn" href="/register">{e(cta["button"])}</a>
            <a class="btn btn-ghost" href="/login">{e(cta["secondary"])}</a>
          </div>
        </div>
      </div>
    </section>
  </main>

  <footer class="foot">
    <div class="wrap foot-in">
      <div class="foot-brand" data-rv="soft">
        <span class="foot-logo"><img src="/landing/logo-240.webp" width="56" height="56" alt="" loading="lazy"></span>
        <p>{e(ft["about"])}</p>
      </div>
      <nav aria-label="{e(ft["sections_label"])}" data-rv="soft">
{foot_menu}
      </nav>
      <nav aria-label="{e(ft["links_label"])}" data-rv="soft">
        <a href="/privacy">{e(ft["privacy"])}</a>
        <a href="/terms">{e(ft["terms"])}</a>
        <a href="/privacy#analytics" data-consent-open>{e(ft["consent"])}</a>
        <a href="/login">{e(ft["login"])}</a>
        <a href="/register">{e(ft["register"])}</a>
        <a href="https://www.instagram.com/al_afifa.7/" rel="noopener">{e(ft["instagram"])}</a>
      </nav>
      <p class="rights" data-rv="fade">{e(ft["rights"])}</p>
      <p class="note" data-rv="fade">{e(X["film"]["note_drawn"])}</p>
    </div>
  </footer>
{support_fab(C)}
{preview_bar(1, lang, X)}
{scripts("common.js")}
{scripts("d1.js", v=V1)}
</body>
</html>
"""
