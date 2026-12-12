# Landing, privacy and terms pages (AF-014)

Static pages served by Caddy at `/` (visitors only), `/about`, `/privacy` and `/terms`. The app itself is untouched.

| File | What |
|------|------|
| `content.json` | Every text of the landing page. Edit this to change the content. |
| `build.py` | Renders `content.json` into `site/index.html`: `python deploy/afifa/landing/build.py` |
| `site/index.html` | Generated landing page (committed, do not edit by hand) |
| `site/privacy.html`, `site/terms.html` | Privacy policy and terms, Arabic with an English section; edit directly |
| `site/landing/` | CSS, fonts and logo, served under `/landing/` (cached one day; bump `?v=` in the HTML after changing `site.css`) |

Publish: `deploy/afifa/deploy.sh <host> config` copies `site/` to `/opt/afifa/landing`, which is mounted read-only in `afifa-web` as `/srv-landing`.

Routing (`../Caddyfile`): `GET /` without an `app` query key serves the landing page. Its first script sends signed-in users (`localStorage["miqraa_token"]`) to `/?app=1`, which Caddy hands to the app; the app's router sees `/` and opens the dashboard.

Fonts: IBM Plex Sans Arabic and Amiri (the app's own fonts, from `@fontsource`), SIL Open Font License 1.1.
