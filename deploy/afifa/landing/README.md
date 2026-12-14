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
