# Home, privacy and terms pages (AF-014, AF-025)

Static pages served by Caddy at `/` (visitors only), `/about`, `/en` (English home page, AF-025), `/privacy` and `/terms`. The app itself is untouched.

| File | What |
|------|------|
| `content.json` | Every text of the Arabic home page (facts from the initiative's guide, AF-025). Edit this to change the content. A `null` value shows «قريبًا» (harvest numbers, contact email/WhatsApp, meeting day and time). |
| `content.en.json`, `content.fr.json` | English (published at `/en`) and French (kept in step, not published while French is off). Same keys as `content.json`; the build stops if they differ. |
| `build.py` | Renders the content files into `site/index.html` and `site/en.html`: `python deploy/afifa/landing/build.py` |
| `site/index.html`, `site/en.html` | Generated home pages (committed, do not edit by hand) |
| `site/privacy.html`, `site/terms.html` | Privacy policy and terms, Arabic with an English section; edit directly |
| `site/landing/` | CSS, fonts and logo, served under `/landing/` (cached one day). `home.css` styles the home pages (bump `CSS_VERSION` in `build.py` after changing it); `site.css` styles privacy and terms (bump `?v=` in those pages). |

Publish: `deploy/afifa/deploy.sh <host> config` copies `site/` to `/opt/afifa/landing`, which is mounted read-only in `afifa-web` as `/srv-landing`.

Routing (`../Caddyfile`): `GET /` without an `app` query key serves the landing page. Its first script sends signed-in users (`localStorage["miqraa_token"]`) to `/?app=1`, which Caddy hands to the app; the app's router sees `/` and opens the dashboard.

Fonts: IBM Plex Sans Arabic and Amiri (the app's own fonts, from `@fontsource`), SIL Open Font License 1.1.

## Design previews (AF-028)

Three proposed home pages for the owner to choose from, at `/1`, `/2`, `/3` (English at `/1/en`, `/2/en`, `/3/en`). They are previews: marked `noindex` (meta tag and `X-Robots-Tag`), not linked from the site, and the home page at `/` is untouched. They read the same `content*.json` files as the home page, so the facts stay the same.

| File | What |
|------|------|
| `previews/build.py` | Renders the three designs: `python deploy/afifa/landing/previews/build.py`. Writes `site/preview/N.html` (Arabic) and `site/preview/N-en.html`; French is rendered and checked but not written. Never touches `site/index.html` or `site/en.html`. |
| `previews/common.py` | Shared parts: head, phone menu, support button (AF-026), contact entries, the `film()` block (poster image + muted, looped clip that loads only when it comes on screen). Bump `V` after changing a file under `site/landing/p/` that designs 2 or 3 load, and `V1` after changing one that only design 1 loads (`d1.css`, `d1.js`), so the other two pages stay byte-identical. |
| `previews/d1.py`, `d2.py`, `d3.py` | The three designs: 1 «المجلس» (video hero, illustrated majlis), 2 «الرحلة» (scroll story, drawn in SVG), 3 «سكينة» (still page, photographs, index rail). |
| `previews/extra*.json` | The few strings only the previews need (design names, film labels, the `where` block of design 1). Same keys in the three languages. |
| `site/landing/p/` | Their CSS and JS (`d1.css` …, `common.js`, `d1.js`, `d2.js`, `d3.js`), fonts and media. |

Fonts (`site/landing/p/fonts/`, from `@fontsource`, all SIL Open Font License 1.1): Baloo Bhaijaan 2 (design 1), Kufam and Alexandria (design 2), Aref Ruqaa and Markazi Text (design 3).

Media (`site/landing/p/media/`): stills and short clips generated for this project with Higgsfield (GPT Image stills, image-to-video clips), then encoded with ffmpeg to H.264 MP4 without an audio track, plus WebP posters. The characters are illustrations, not real people; no lettering was generated (book covers carry ornament only). Text over the media is real HTML. WebM copies were tried and came out larger than the MP4 files, so only MP4 is shipped. The whole folder is about 5.1 MB; a page loads only its own clips, and each clip only when it scrolls into view.

Design 1 notes: the row «الأميرة تحدد المكان» (`where()` in `d1.py`, `d1.js`, the `.jr` rules in `d1.css`) shows where a circle meets. The places are the founder's list of 2026-12-14 and live in the `where` block of `extra*.json` until they are added to `content*.json`: online, the amira's residence, and on the university campus the students' lounge, the prayer room, the garden and the library. Add no other place without the founder. The markup is an ordered list of the six places with the four campus places in a nested list, and that is what shows without JavaScript, with `prefers-reduced-motion`, in a window too short for the stage, or in a browser without container query units. Otherwise the row is pinned for about three and a half screens of scrolling (a little over three on a phone): one transparent cut-out of the circle (`where-circle-*.webp`) stays in the middle while the empty-place pictures (`where-res`, `-lounge`, `-musalla`, `-garden`, `-library`) pass behind it. The first stop (changed 2026-12-14 at the owner's request, so that it reads as an online meeting) is a desk scene seen over a student's shoulder, with an empty laptop screen (`where-desk-*.webp`, a square picture). The video call on that screen is not part of the picture: it is HTML laid over the screen in percentages of the picture (`.jr-desk`, `.jr-screen`), made of the four students' tiles (`where-s1` … `s4`) and icon shapes without text, so it sits on the screen in the plain row, on the stage and on a phone alike. On scrolling, the view moves in on the screen, the four tiles travel to the four seats and fade into the circle, and the desk fades to show the residence, which waits under it in place; the four campus places then slide in as before. If the desk picture is replaced, measure its screen again and update the `.jr-screen` rectangle in `d1.css`; `SEAT` in `d1.js` says where each of the four sits in the circle picture. `d1.js` works everything out from the scroll position (transform and opacity only) and loads the pictures when the row is within three screens. A place waiting beside the frame has only its picture hidden, so a screen reader finds the six names at any scroll position. A small change of height alone (under 160 px, which covers a phone's address bar) does not switch between the stage and the plain row; a new width or a larger change of height decides again. The 18 `where-*` files are about 1.85 MB together; a phone downloads about 1.2 MB of them.

Design 2 notes: `d2.js` pins each scene and sets `--p` (0 to 1) on it from the scroll position; the drawing parts are moved by CSS from that one number (transform and opacity only). Without JavaScript, with `prefers-reduced-motion`, or when a scene's text does not fit the screen, the page is an ordinary static page with every drawing in its finished state.

When the owner picks one: move that design's generator and assets into the home page build (or point `/` at it) and delete the other two, their fonts and media, and the two `@preview` handles in `../Caddyfile`.
