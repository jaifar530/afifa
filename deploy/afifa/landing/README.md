# Home, privacy and terms pages (AF-014, AF-025, AF-028, AF-043)

Static pages served by Caddy at `/` (visitors only), `/about`, `/en` (English home page, AF-025), `/privacy` and `/terms`. The app itself is untouched.

## Which design is the home page (AF-043)

Since 2026-12-15 the home page is design 1 «المجلس» (the owner's choice). The first home page and designs 2 and 3 are kept as backups, each at its own address, so any of them can become the home page again.

| Address | What | Written by |
|---|---|---|
| `/`, `/about` (Arabic), `/en` (English) | The home page: the design named in `home.json` | `site/index.html`, `site/en.html` |
| `/1`, `/2`, `/3` (English at `/N/en`) | The three designs as previews (design 1 is the same design as the home page) | `site/preview/N.html`, `N-en.html` |
| `/home-v1` (English at `/home-v1/en`) | The first home page (AF-025) | `site/preview/home-v1.html`, `home-v1-en.html` |

Only `/` and `/en` are for search engines: they carry the canonical address, the language pair and the social tags. Everything in the other two rows is marked `noindex` (meta tag and `X-Robots-Tag`) and is not linked from the site.

**To change the home page:** set `"home"` in `home.json` to `"1"`, `"2"`, `"3"` or `"v1"` (the first home page), then

    python deploy/afifa/landing/build.py
    git add deploy/afifa/landing && git commit -m "Home page: design ..."
    deploy/afifa/deploy.sh <host> config

`build.py` writes every page (it runs `previews/build.py` at its end). Nothing in `../Caddyfile` changes: `/`, `/about` and `/en` always serve `index.html` and `en.html`; the build decides what those two files hold. With `"v1"` they come out byte for byte as they were before AF-043 (checked on 2026-12-15 against the tag `home-before-af-043`). Designs 2 and 3 were built as the home page once and looked at in a browser, but not checked as closely as design 1: look at the result on a phone before publishing one of them.

What differs between a design as the home page and the same design as a preview is only the head (no `noindex`; canonical, language pair and social tags; the script that sends a signed-in user from `/` to the app; the menu class set before the first paint), the language link (`/` and `/en` instead of `/N` and `/N/en`) and the bar that links the three previews, which the home page does not have. `AS_HOME` in `previews/common.py` switches these.

| File | What |
|------|------|
| `content.json` | Every text of the Arabic home page (facts from the initiative's guide, AF-025). Edit this to change the content. A `null` value shows «قريبًا» (harvest numbers, contact email/WhatsApp, meeting day and time). |
| `content.en.json`, `content.fr.json` | English (published at `/en`) and French (kept in step, not published while French is off). Same keys as `content.json`; the build stops if they differ. |
| `home.json` | Which design is the home page (see above) |
| `build.py` | The one build command: `python deploy/afifa/landing/build.py`. Renders the first home page into `site/preview/home-v1.html` and `home-v1-en.html` (and into `site/index.html` and `site/en.html` when `home.json` says `"v1"`), then runs `previews/build.py`. |
| `site/index.html`, `site/en.html` | Generated home pages (committed, do not edit by hand) |
| `site/privacy.html`, `site/terms.html` | Privacy policy and terms, Arabic with an English section; edit directly |
| `site/landing/` | CSS, fonts and logo, served under `/landing/` (cached one day). `home.css` styles the first home page (bump `CSS_VERSION` in `build.py` after changing it); `site.css` styles privacy and terms (bump `?v=` in those pages). |

Publish: `deploy/afifa/deploy.sh <host> config` copies `site/` to `/opt/afifa/landing`, which is mounted read-only in `afifa-web` as `/srv-landing`.

Routing (`../Caddyfile`): `GET /` without an `app` query key serves the home page. Its first script sends signed-in users (`localStorage["miqraa_token"]`) to `/?app=1`, which Caddy hands to the app; the app's router sees `/` and opens the dashboard. Every design carries that script when it is the home page (Arabic page only, as the first home page had it).

Fonts of the first home page: IBM Plex Sans Arabic and Amiri (the app's own fonts, from `@fontsource`), SIL Open Font License 1.1.

## The three designs (AF-028)

Three home pages made for the owner to choose from, at `/1`, `/2`, `/3` (English at `/1/en`, `/2/en`, `/3/en`). He chose design 1 on 2026-12-15 (AF-043) and asked to keep the others, so all three stay as previews: marked `noindex` (meta tag and `X-Robots-Tag`) and not linked from the site. They read the same `content*.json` files as the first home page, so the facts stay the same.

| File | What |
|------|------|
| `previews/build.py` | Renders the three designs (run by `build.py`, or alone: `python deploy/afifa/landing/previews/build.py`). Writes `site/preview/N.html` (Arabic) and `site/preview/N-en.html`; French is rendered and checked but not written. Also writes `site/index.html` and `site/en.html` when `home.json` names one of the three. |
| `previews/common.py` | Shared parts: head (preview head, and `home_head()` for the home page), phone menu, support button (AF-026), contact entries, the `film()` block (poster image + muted, looped clip that loads only when it comes on screen). Bump `V` after changing a file under `site/landing/p/` that designs 2 or 3 load, and `V1` after changing one that only design 1 loads (`d1.css`, `d1.js`), so the other two pages stay byte-identical. The home page loads the same files with the same version numbers. |
| `previews/d1.py`, `d2.py`, `d3.py` | The three designs: 1 «المجلس» (video hero, illustrated majlis), 2 «الرحلة» (scroll story, drawn in SVG), 3 «سكينة» (still page, photographs, index rail). |
| `previews/extra*.json` | The few strings only the previews need (design names, film labels, the `where` block of design 1). Same keys in the three languages. |
| `site/landing/p/` | Their CSS and JS (`d1.css` …, `common.js`, `d1.js`, `d2.js`, `d3.js`), fonts and media. |

Fonts (`site/landing/p/fonts/`, from `@fontsource`, all SIL Open Font License 1.1): Baloo Bhaijaan 2 (design 1), Kufam and Alexandria (design 2), Aref Ruqaa and Markazi Text (design 3).

Media (`site/landing/p/media/`): stills and short clips generated for this project with Higgsfield (GPT Image stills, image-to-video clips), then encoded with ffmpeg to H.264 MP4 without an audio track, plus WebP posters. The characters are illustrations, not real people; no lettering was generated (book covers carry ornament only). Text over the media is real HTML. WebM copies were tried and came out larger than the MP4 files, so only MP4 is shipped. The whole folder is about 5.1 MB; a page loads only its own clips, and each clip only when it scrolls into view.

Design 1 notes: the row «الأميرة تحدد المكان» (`where()` in `d1.py`, `d1.js`, the `.jr` rules in `d1.css`) shows where a circle meets. The places are the founder's list of 2026-12-14 and live in the `where` block of `extra*.json` until they are added to `content*.json`: online, the amira's residence, and on the university campus the students' lounge, the prayer room, the garden and the library. Add no other place without the founder. The markup is an ordered list of the six places with the four campus places in a nested list, and that is what shows without JavaScript, with `prefers-reduced-motion`, in a window too short for the stage, or in a browser without container query units. Otherwise the row is pinned for about three and a half screens of scrolling (a little over three on a phone): one transparent cut-out of the circle (`where-circle-*.webp`) stays in the middle while the empty-place pictures (`where-res`, `-lounge`, `-musalla`, `-garden`, `-library`) pass behind it. The first stop (changed 2026-12-14 at the owner's request, so that it reads as an online meeting) is a desk scene seen over a student's shoulder, with an empty laptop screen (`where-desk-*.webp`, a square picture). The video call on that screen is not part of the picture: it is HTML laid over the screen in percentages of the picture (`.jr-desk`, `.jr-screen`), made of the four students' tiles (`where-s1` … `s4`) and icon shapes without text, so it sits on the screen in the plain row, on the stage and on a phone alike. On scrolling, the view moves in on the screen, the four tiles travel to the four seats and fade into the circle, and the desk fades to show the residence, which waits under it in place; the four campus places then slide in as before. If the desk picture is replaced, measure its screen again and update the `.jr-screen` rectangle in `d1.css`; `SEAT` in `d1.js` says where each of the four sits in the circle picture. `d1.js` works everything out from the scroll position (transform and opacity only) and loads the pictures when the row is within three screens. A place waiting beside the frame has only its picture hidden, so a screen reader finds the six names at any scroll position. A small change of height alone (under 160 px, which covers a phone's address bar) does not switch between the stage and the plain row; a new width or a larger change of height decides again. The 18 `where-*` files are about 1.85 MB together; a phone downloads about 1.2 MB of them.

Design 1 entrances (added 2026-12-14 at the owner's request): the hero text arrives in order when the page loads (badge, title, subtitle, motto, text, buttons; styles only), then the four facts are said. Below the hero, an element with `data-rv` in `d1.py` comes in once as it scrolls into view; the value names the move (`head`, `rise`, `soft`, `fade`, `card`, `step`, `rule`, `pop`, `film`, `text`, `goal`, `plate`, `line`, `talk`, `cta`; see "entrances" in `d1.css`). The first part of `d1.js` does it with an IntersectionObserver: when it starts it hides what is still below the fold (`.rv-h`), and when about an eighth of an element is on screen it starts the move (`.rv-a`) and takes the class off again when the move is over. Rules that keep it safe: the stylesheet alone hides nothing, so without JavaScript, with `prefers-reduced-motion`, without the observer or if the script does not load, the page is simply there; what is on screen or above it when the script starts is left as it is; what was jumped over is shown without a move; a move holds only its starting state (opacity and transform, plus the stroke of the founder's arch), so nothing changes size or place. Sideways moves follow the reading direction through `--rv-s`. Inside the pinned row only the heading is marked, and only to fade: anything that moves or changes size there would upset the row's own measuring. Do not mark `main`, a `section` or anything else that contains the row, and do not mark an element that has a transform of its own.

Design 2 notes: `d2.js` pins each scene and sets `--p` (0 to 1) on it from the scroll position; the drawing parts are moved by CSS from that one number (transform and opacity only). Without JavaScript, with `prefers-reduced-motion`, or when a scene's text does not fit the screen, the page is an ordinary static page with every drawing in its finished state.

The owner picked design 1 and asked to keep the rest (AF-043), so nothing is deleted. If the backups are ever dropped: remove the unused designs' generators, fonts and media, the `@preview` and `@home_v1` handles in `../Caddyfile`, and `home.json` with the code that reads it.
