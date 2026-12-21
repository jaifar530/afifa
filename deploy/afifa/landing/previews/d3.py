"""AF-028 design 3, «سكينة» (the still page): white space, still-life photographs, Ruq'ah headings,
an index rail beside the text and one slow clip in an arch window. Structure only."""
from common import (P, SECTIONS, burger, contact_items, e, film, font_face, head, menu_panel, numf, other, preview_bar,
                    scripts, support_fab, url)

FACES = "".join([
    font_face("Aref Ruqaa", "aref-ruqaa-arabic-400-normal.woff2", "400", "arabic"),
    font_face("Aref Ruqaa", "aref-ruqaa-arabic-700-normal.woff2", "700", "arabic"),
    font_face("Aref Ruqaa", "aref-ruqaa-latin-400-normal.woff2", "400", "latin"),
    font_face("Aref Ruqaa", "aref-ruqaa-latin-700-normal.woff2", "700", "latin"),
    font_face("Markazi Text", "markazi-text-arabic-wght-normal.woff2", "400 700", "arabic"),
    font_face("Markazi Text", "markazi-text-latin-wght-normal.woff2", "400 700", "latin"),
])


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

    index = "\n".join(f'        <li><a href="#{s}">{e(ui["menu"][s])}</a></li>' for s in SECTIONS)
    foot_menu = "\n".join(f'        <a href="#{s}">{e(ui["menu"][s])}</a>' for s in SECTIONS)
    # the slogan on its own lines, one phrase each
    parts = [x.strip() for x in h["slogan"].split("…") if x.strip()]
    slogan = "".join(f'<span>{e(x)}{"…" if i < len(parts) - 1 else ""}</span>' for i, x in enumerate(parts))
    facts = "\n".join(f"          <li>{e(x)}</li>" for x in h["facts"])
    brief = "\n".join(f"          <p>{e(x)}</p>" for x in ab["brief"])
    fo, tm = ab["founder"], ab["team"]
    goals = "\n".join(
        f'            <li><span class="n" aria-hidden="true">{num(i)}</span><p>{e(x)}</p></li>'
        for i, x in enumerate(ab["goals"]["items"], 1)
    )
    ranks = "\n".join(
        f"""            <li>
              <p class="rank-name">{e(r["name"])}</p>
              <p class="rank-label">{e(r["label"])}</p>
              <p class="rank-text">{e(r["text"])}</p>
            </li>"""
        for r in tm["ranks"]
    )

    def rows(items):
        return "\n".join(f'              <div><dt>{e(it["title"])}</dt><dd>{val(it["text"])}</dd></div>' for it in items)

    activities = "\n".join(f"              <li>{e(x)}</li>" for x in sv["activities"]["items"])
    tiles = "\n".join(
        f'            <li><p class="tile-num">{e(num(it["value"])) if it["value"] is not None else soon}</p>'
        f'<p class="tile-label">{e(it["label"])}</p></li>'
        for it in hv["items"]
    )
    news = "\n".join(
        f'            <li><h3>{e(it["title"])}</h3><p>{e(it["text"])}</p>{soon}</li>' for it in hl["items"]
    )
    faq = "\n".join(
        f"""          <details>
            <summary>{e(it["q"])}</summary>
            <p>{e(it["a"])}</p>
          </details>"""
        for it in fq["items"]
    )
    window = film(X, "sill", "sill_alt", 768, 1024, "(max-width: 900px) 78vw, 400px", 768, 768, "sill-768.mp4", eager=True, cls="window")

    return f"""{head(3, lang, C, X, "d3.css", ["markazi-text-arabic-wght-normal.woff2", "aref-ruqaa-arabic-700-normal.woff2"] if rtl else ["markazi-text-latin-wght-normal.woff2", "aref-ruqaa-latin-700-normal.woff2"], "#FFFFFF", FACES)}
<body>
  <a class="skip" href="#main">{e(ui["skip"])}</a>
  <svg width="0" height="0" class="defs" aria-hidden="true" focusable="false"><defs><clipPath id="arch" clipPathUnits="objectBoundingBox"><path d="M0 1V.4C0 .22 .22 .13 .5 0c.28 .13 .5 .22 .5 .4V1Z"/></clipPath></defs></svg>
  <header class="bar">
    <a class="brand" href="#home" aria-label="{e(ui["home_label"])}">
      <img src="/landing/logo-240.webp" width="44" height="44" alt="">
      <span>{e(ui["brand"])}</span>
    </a>
    <a class="btn btn-sm" href="/register">{e(ui["register"])}</a>
    {burger(C)}
  </header>
  <aside class="rail">
    <a class="rail-brand" href="#home" aria-label="{e(ui["home_label"])}">
      <img src="/landing/logo-240.webp" width="96" height="96" alt="">
      <span>{e(ui["brand"])}</span>
    </a>
    <nav aria-label="{e(ui["nav_label"])}">
      <p class="rail-title" aria-hidden="true">{e(X["d3"]["index"])}</p>
      <ul class="index">
{index}
      </ul>
    </nav>
    <div class="rail-foot">
      <a class="btn" href="/register">{e(ui["register"])}</a>
      <a href="/login">{e(ui["login"])}</a>
      <a href="{url(3, o)}" hreflang="{o}" lang="{o}" aria-label="{e(ui["other_lang_label"])}">{e(ui["other_lang"])}</a>
    </div>
  </aside>
{menu_panel(3, lang, C)}

  <main id="main">
    <section class="hero" id="home" aria-labelledby="t-home">
      <div class="hero-text">
        <p class="kicker">{e(h["kicker"])}</p>
        <h1 id="t-home">{e(h["title"])}</h1>
        <p class="subtitle">{e(h["subtitle"])}</p>
        <p class="slogan">{slogan}</p>
        <p class="lead">{e(h["text"])}</p>
        <div class="actions">
          <a class="btn" href="/register">{e(h["primary"])}</a>
          <a class="btn btn-ghost" href="/login">{e(h["secondary"])}</a>
        </div>
      </div>
      <div class="hero-window">
        {window}
      </div>
      <ul class="facts" aria-label="{e(h["facts_label"])}">
{facts}
      </ul>
    </section>

    <section class="sec about" id="about" aria-labelledby="t-about">
      <h2 id="t-about">{e(ab["title"])}</h2>
      <div class="col" id="about-brief">
        <h3>{e(ab["brief_title"])}</h3>
{brief}
      </div>

      <article class="founder" id="founder" aria-labelledby="t-founder">
        <p class="founder-label">{e(fo["label"])}</p>
        <h3 id="t-founder">{e(fo["name"])}</h3>
        <p class="founder-role">{e(fo["role"])}</p>
        <p class="founder-title">{e(fo["title"])}</p>
      </article>

      <div class="pair">
        <article id="vision">
          <h3>{e(ab["vision"]["title"])}</h3>
          <p>{e(ab["vision"]["text"])}</p>
        </article>
        <article id="mission">
          <h3>{e(ab["mission"]["title"])}</h3>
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
    </section>

    <section class="sec services" id="services" aria-labelledby="t-services">
      <h2 id="t-services">{e(sv["title"])}</h2>
      <p class="sec-intro">{e(sv["intro"])}</p>
      <div class="defs-grid">
        <article id="audience">
          <h3>{e(sv["audience"]["title"])}</h3>
          <p class="strong">{e(sv["audience"]["lead"])}</p>
          <p>{e(sv["audience"]["text"])}</p>
        </article>
        <article id="lessons">
          <h3>{e(sv["lessons"]["title"])}</h3>
          <dl>
{rows(sv["lessons"]["items"])}
          </dl>
        </article>
        <article id="place">
          <h3>{e(sv["place"]["title"])}</h3>
          <dl>
{rows(sv["place"]["items"])}
          </dl>
        </article>
        <article id="activities">
          <h3>{e(sv["activities"]["title"])}</h3>
          <ul class="plain">
{activities}
          </ul>
        </article>
      </div>
      <div class="desk" id="platform">
        <img src="{P}/media/desk-1600.webp" srcset="{P}/media/desk-854.webp 854w, {P}/media/desk-1600.webp 1600w" sizes="(max-width: 1100px) 100vw, 80vw" width="1600" height="905" loading="lazy" decoding="async" alt="{e(X["film"]["desk_alt"])}">
        <div class="desk-text">
          <h3>{e(sv["platform"]["title"])}</h3>
          <p>{e(sv["platform"]["text"])}</p>
          <a class="btn" href="/login">{e(sv["platform"]["button"])}</a>
        </div>
      </div>
    </section>

    <section class="sec harvest" id="harvest" aria-labelledby="t-harvest">
      <img class="wall" src="{P}/media/wall-1920.webp" srcset="{P}/media/wall-960.webp 960w, {P}/media/wall-1920.webp 1920w" sizes="(max-width: 1100px) 100vw, 80vw" width="1920" height="823" loading="lazy" decoding="async" alt="{e(X["film"]["wall_alt"])}">
      <h2 id="t-harvest">{e(hv["title"])}</h2>
      <p class="sec-intro">{e(hv["intro"])}</p>
      <ul class="tiles">
{tiles}
      </ul>
      <div class="news" role="group" aria-labelledby="t-hl">
        <h3 id="t-hl">{e(hl["title"])}</h3>
        <p class="news-intro">{e(hl["intro"])}</p>
        <ul>
{news}
        </ul>
      </div>
    </section>

    <section class="sec contact" id="contact" aria-labelledby="t-contact">
      <h2 id="t-contact">{e(ct["title"])}</h2>
      <p class="sec-intro">{e(ct["intro"])}</p>
      <ul class="c-list">
{contact_items(C, "c-row")}
      </ul>
    </section>

    <section class="sec faq" id="faq" aria-labelledby="t-faq">
      <h2 id="t-faq">{e(fq["title"])}</h2>
      <div class="col">
{faq}
      </div>
    </section>

    <section class="cta" aria-labelledby="t-cta">
      <h2 id="t-cta">{e(cta["title"])}</h2>
      <p>{e(cta["text"])}</p>
      <div class="actions">
        <a class="btn" href="/register">{e(cta["button"])}</a>
        <a class="btn btn-ghost" href="/login">{e(cta["secondary"])}</a>
      </div>
    </section>

    <footer class="foot">
      <p class="foot-about">{e(ft["about"])}</p>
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
      <p class="note">{e(X["film"]["note_photo"])}</p>
    </footer>
{preview_bar(3, lang, X)}
  </main>
{support_fab(C)}
{scripts("common.js", "d3.js")}
</body>
</html>
"""
