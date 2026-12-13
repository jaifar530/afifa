# Bundled fonts: sources and checksums

All fonts in `backend/assets/fonts/` are static TTF files (no variable fonts) under the
SIL Open Font License 1.1. Each was taken from the font's own upstream release, the licence file
was confirmed there and is committed next to this file as `<Family>-OFL.txt`, byte for byte.
They are loaded by `backend/src/fonts.rs`, and only these files are loaded (no system fonts).

Recorded 2026-12-13 (AF-018 phase 1). To check a file: `sha256sum backend/assets/fonts/*.ttf`.

| Family | Upstream | Release or tag | Path in the release |
|---|---|---|---|
| Amiri | https://github.com/aliftype/amiri | release `1.001`, asset `Amiri-1.001.zip` (sha256 `cae999a9fc5638cb69cf0812e8bca1437ef1ebbf094f8b3c5b3f0a3ea2ef8c3a`) | `Amiri-1.001/Amiri-Regular.ttf`, `Amiri-1.001/Amiri-Bold.ttf`, `Amiri-1.001/OFL.txt` |
| Amiri Quran | https://github.com/aliftype/amiri | same release `1.001` | `Amiri-1.001/AmiriQuran.ttf`, `Amiri-1.001/OFL.txt` (one licence file covers Amiri and Amiri Quran) |
| IBM Plex Sans Arabic | https://github.com/IBM/plex | release `@ibm/plex-sans-arabic@1.1.0`, asset `ibm-plex-sans-arabic.zip` (sha256 `f03915581aea37d82792c188b08064023a73494d679b8e19f85f5971db714013`) | `ibm-plex-sans-arabic/fonts/complete/ttf/IBMPlexSansArabic-Regular.ttf`, `…-SemiBold.ttf`, `ibm-plex-sans-arabic/LICENSE.txt` |
| Noto Naskh Arabic | https://github.com/notofonts/arabic | release `NotoNaskhArabic-v2.021`, asset `NotoNaskhArabic-v2.021.zip` (sha256 `6c050ab9bd087d69b733c505a7576e60c528c2f33cd7b91005a5bd7da4514032`) | `NotoNaskhArabic/full/ttf/NotoNaskhArabic-Regular.ttf`, `…-Bold.ttf`, `OFL.txt` (identical to `OFL.txt` at commit `f1ba474be91d6a5d2cfcc4374bb03cc5f1011088`) |
| Cairo | https://github.com/Gue3bara/Cairo | tag `v3.116`, commit `7030db78cca3a7a7d94f9071b3f35dad7447ae71` | `fonts/ttf/Cairo-Regular.ttf`, `fonts/ttf/Cairo-Bold.ttf`, `OFL.txt` |
| Aref Ruqaa | https://github.com/aliftype/aref-ruqaa | release `v1.008`, asset `ArefRuqaa-1.008.zip` (sha256 `27e8b0b0d2c2f658fb4e115c959b919bc279ced18d2426e039f0beb21489afe9`) | `ArefRuqaa-1.008/ArefRuqaa-Regular.ttf`, `…-Bold.ttf`, `ArefRuqaa-1.008/OFL.txt` |

## Files

| File | Font version | Bytes | sha256 |
|---|---|---|---|
| `Amiri-Regular.ttf` | 1.001 | 431128 | `72b2702e947f423f5e553224d4bb6f5e32bfbda230a42cad2830b052de24245f` |
| `Amiri-Bold.ttf` | 1.001 | 413500 | `f6d598013a0a0a00dc732d8a22e5848d52384fbcd3771bfdde0e9f85f94d90d8` |
| `AmiriQuran.ttf` | 1.001 | 133376 | `a406aa685f307d96327deecaae6d69322d28e30cd7ec8929badbee19a7e6c585` |
| `IBMPlexSansArabic-Regular.ttf` | 1.005 | 236708 | `8e0f1046c736bf939d4939ee3ae0116acf61cbcd6592deae7656761627080981` |
| `IBMPlexSansArabic-SemiBold.ttf` | 1.005 | 245544 | `1d4ab8b6ebadbb9d85f2ecdcb7cb0bb672420a8ff3388ab4f69d7b98056562aa` |
| `NotoNaskhArabic-Regular.ttf` | 2.021 | 291980 | `c9a039ce48a477243c1eb7d561b13de115cfd651d8a83fa42e2f4d63c2e11b00` |
| `NotoNaskhArabic-Bold.ttf` | 2.021 | 325232 | `d328b92b6bb762fd61d6438dddb7b00dd0663115afb292a358101808efe117b2` |
| `Cairo-Regular.ttf` | 3.116 | 123768 | `8c409331460d61e2153feace411c7f9b31ccfa7d2c6a759f60d2322d1a8c58ef` |
| `Cairo-Bold.ttf` | 3.116 | 126660 | `4ed48bb7dd17bdee1345a786cc8515f24d0a2afeb548d220685aa9f190a3ddaf` |
| `ArefRuqaa-Regular.ttf` | 1.008 | 121572 | `6269e3c6825184b65a4f749351f5799f6b5f2a72241707e816dcbb35929af2cc` |
| `ArefRuqaa-Bold.ttf` | 1.008 | 132804 | `bf1515aa22cf183c4b880bd07f8f323c4546141dcbfe10758d9f4d826b4bda85` |

| Licence file | sha256 |
|---|---|
| `Amiri-OFL.txt` | `72de68e5954f4fdd24702292ef5a32f003ca960ec9330dc86e5eefb5dffb9b22` |
| `AmiriQuran-OFL.txt` | `72de68e5954f4fdd24702292ef5a32f003ca960ec9330dc86e5eefb5dffb9b22` |
| `IBMPlexSansArabic-OFL.txt` | `7e6b2818edbd8f6a01ae80641cc8f16a51080d08fb4e532be3a0b6f74adb07da` |
| `NotoNaskhArabic-OFL.txt` | `a7a5a25eb188bf1cd96982030d53e23c33485c69b1044a562254226857ee13af` |
| `Cairo-OFL.txt` | `17b90cece30db64934b7299fd76b033a3774c8a990e78badc74c59a5be8e0727` |
| `ArefRuqaa-OFL.txt` | `69b3d4bf3fea19353922796785e7321f84bba39860eaf14969d67ffb2fc327a0` |

## Why these builds

- **Amiri 1.001, not the latest 1.003.** The share card has used `Amiri-Bold.ttf` since 2026-08; that
  file is byte-identical to the 1.001 release. Regular and Amiri Quran are taken from the same
  release so the family is one version and the share card renders exactly as before.
- **IBM Plex Sans Arabic** files were already in the repository; they are byte-identical to the
  IBM release `@ibm/plex-sans-arabic@1.1.0` (and to `1.0.0`). The google/fonts copies differ
  (version 1.101) and were not used.
- **Noto Naskh Arabic:** google/fonts ships only the variable font. The release's `full/ttf` static
  build is used because the `unhinted/ttf` build has no Latin letters, digits or `-`, which a mixed
  Arabic/Latin certificate line needs. The PDF draws outlines, so hinting plays no part.
- **Cairo:** the upstream `master` and google/fonts ship only the variable font
  (`Cairo[slnt,wght].ttf`). Tag `v3.116` (2020) is the last upstream state with static TTF files.
- **Aref Ruqaa:** the latest upstream release (1.008); the google/fonts copy is the older 1.003.
- No family was dropped: every licence was found upstream and every face passed the acceptance
  sample (see `plans/AF-018-phase1-report.md` in the workspace).
