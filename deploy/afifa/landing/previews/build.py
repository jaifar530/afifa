#!/usr/bin/env python3
"""AF-028: renders the three home-page previews.

    python deploy/afifa/landing/previews/build.py

Reads the same content files as the live home page (../content.json, .en, .fr)
plus extra.json / extra.en.json / extra.fr.json (strings only the previews need)
and writes, for each design 1..3:

    ../site/preview/N.html      Arabic,  served at /N
    ../site/preview/N-en.html   English, served at /N/en

French is rendered in memory as a check and not written (French is off).
The build stops if the three content files, or the three extra files, differ in keys.
It never touches ../site/index.html or ../site/en.html.
"""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from common import HERE, LANDING, SITE  # noqa: E402
import d1  # noqa: E402
import d2  # noqa: E402
import d3  # noqa: E402


def load(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def shape(v):
    """The key structure of a file, with list lengths."""
    if isinstance(v, dict):
        return {k: shape(x) for k, x in v.items() if k != "_note"}
    if isinstance(v, list):
        return [shape(x) for x in v]
    return "null" if v is None else "value"


def main() -> None:
    files = {"ar": ("content.json", "extra.json"), "en": ("content.en.json", "extra.en.json"), "fr": ("content.fr.json", "extra.fr.json")}
    data = {lang: (load(LANDING / c), load(HERE / x)) for lang, (c, x) in files.items()}
    for i, what in ((0, "content"), (1, "extra")):
        ref = shape(data["ar"][i])
        bad = [files[lang][i] for lang, d in data.items() if shape(d[i]) != ref]
        if bad:
            sys.exit(f"keys differ from the Arabic {what} file: {', '.join(bad)}")
    out = SITE / "preview"
    out.mkdir(exist_ok=True)
    for n, mod in ((1, d1), (2, d2), (3, d3)):
        for lang, (C, X) in data.items():
            html = mod.render(C, X, lang)
            if lang == "fr":
                print(f"checked design {n} in French (not published)")
                continue
            target = out / (f"{n}.html" if lang == "ar" else f"{n}-en.html")
            target.write_text(html, encoding="utf-8", newline="\n")
            print(f"wrote {target.relative_to(LANDING)}")


main()
