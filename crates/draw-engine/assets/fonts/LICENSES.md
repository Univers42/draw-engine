# The faces an exported SVG carries

These are the same bytes, byte for byte, as the ones the web app serves from
`apps/web/static/fonts/`. For six families (Virgil, Cascadia, Excalifont, Nunito, Lilita
One, Comic Shanns) those are themselves byte-identical to what Excalidraw ships at the
commit this project is held to (`scripts/oracle-sha.txt`,
`packages/excalidraw/fonts/<Family>/<file>`). Two more, Oswald and League Gothic, are not
Excalidraw's: "The two condensed faces" below says where their bytes come from. Every file
here is in `assets/fonts/`
because the SVG exporter embeds them, and it embeds them from Rust: BUNNY.md §2 does not
allow the host to name a font, and a host that fetched the file would have to be told which
one to fetch.

They are here twice on purpose and it is a duplication worth naming rather than hiding: the
app needs them to *draw* with, and an exported file needs them to *be* the drawing after it
leaves. One copy would mean the engine reaching into `apps/web` at build time, which is not
a thing the submodule can do.

`crates/draw-engine/src/export/font_face.rs` holds the table that names these files, and a
test that the table and this directory agree is `ci_svg_fonts_bytes.rs`.

## Licences

Unchanged, and the full texts are next to the files: `OFL-1.1.txt` (Virgil, Excalifont,
Nunito, Lilita One), `ComicShanns-MIT.txt`, `Cascadia-LICENSE.txt` (SIL OFL 1.1, the
upstream release file for the version this is), `LeagueGothic-OFL.txt` and
`Oswald-OFL.txt` (SIL OFL 1.1, each project's own licence file). Every one of them permits
redistribution with the licence attached, and every file is shipped **unmodified**, which
is what the OFL Reserved Font Name clauses in "Lilita One", "Cascadia Code" and "League
Gothic" require.

The reasoning behind each row — read out of the OpenType `name` tables with fontTools, and
where a file did not say enough, out of the upstream project's own licence — is in
`apps/web/static/fonts/LICENSES.md`. It is not repeated here because it is one argument, and
two copies of an argument is how they come to disagree.

## The two condensed faces

Oswald (family 60) and League Gothic (61) are not in Excalidraw's tree, which holds no
condensed face. They were added on 2026-12-29, and their ids are taken from the top of the
range a board may store so the oracle's next id never meets them (`src/text/font.rs`).

The files are the ones Google Fonts served on 2026-12-29 for `family=League+Gothic` and
`family=Oswald:wght@200..700` (CSS API v2), byte for byte: the Latin and the Latin Extended
shard of each, kept under Google's own file names with the family in front.

| File under `assets/fonts/` | From | Bytes | CRC-32 | SHA-256 |
| --- | --- | --- | --- | --- |
| `Oswald/Oswald-TK3iWkUHHAIjg752GT8G.woff2` (Latin) | `https://fonts.gstatic.com/s/oswald/v57/TK3iWkUHHAIjg752GT8G.woff2` | 28,488 | `462dd470` | `bd73278ee0c50041b91b4c03d1229e35b501637f46b6409e7da2d3a758446ea5` |
| `Oswald/Oswald-TK3iWkUHHAIjg752Fz8Ghe4.woff2` (Latin Ext) | `https://fonts.gstatic.com/s/oswald/v57/TK3iWkUHHAIjg752Fz8Ghe4.woff2` | 23,952 | `56bcae31` | `7989ccc7770f5aeffa67e088bcd3b294d42fae2f8b0eca3c3c51b953d1f735cc` |
| `LeagueGothic/LeagueGothic-Regular-qFdR35CBi4tvBz81xy7WG7ep-BQAY7Krj7feObpH_9ahg9U.woff2` (Latin) | `https://fonts.gstatic.com/s/leaguegothic/v13/qFdR35CBi4tvBz81xy7WG7ep-BQAY7Krj7feObpH_9ahg9U.woff2` | 10,436 | `5fddb224` | `44dceee4d918f5928d05ad0711d17e1edd421ce7fd7bed91d05642d8d693a8b1` |
| `LeagueGothic/LeagueGothic-Regular-qFdR35CBi4tvBz81xy7WG7ep-BQAY7Krj7feObpH_9avg9UKQw.woff2` (Latin Ext) | `https://fonts.gstatic.com/s/leaguegothic/v13/qFdR35CBi4tvBz81xy7WG7ep-BQAY7Krj7feObpH_9avg9UKQw.woff2` | 6,792 | `c487b7bf` | `5ea3287205fe2f2c4ef2f5e7039b021172673441cb98e1497e755238ae87fa2b` |

What each file says of itself, read from its OpenType tables with fontTools, and what its
project's own licence file says:

- **Oswald.** `name` ID 0 "Copyright 2016 The Oswald Project Authors
  (https://github.com/googlefonts/OswaldFont)", ID 5 "Version
  4.103;gftools[0.9.33.dev8+g029e19f]", ID 14 `https://scripts.sil.org/OFL`, no ID 13;
  `head.modified` 2023-07-20; `fsType` 0; one variable face per file, `wght` 200 to 700;
  `unitsPerEm` 1000, `hhea` 1193 / -289. Its project's `OFL.txt`
  (`github.com/googlefonts/OswaldFont` at `89795261`, its head on 2026-12-29) is the SIL
  OFL 1.1 under that same copyright line, and reserves no font name. It is here, byte for
  byte, as `Oswald-OFL.txt`.
- **League Gothic.** `name` ID 0 "Copyright 2020 The League Gothic Project Authors
  (https://github.com/theleagueof/league-gothic)", ID 5 "Version 2.001", ID 14
  `https://scripts.sil.org/OFL`, no ID 13; `head.modified` 2021-12-03; `fsType` 0; static,
  one weight; `unitsPerEm` 2000, `hhea` 1935 / -465. Its project's `OFL.md`
  (`github.com/theleagueof/league-gothic` at `f3cd0a18`, its head on 2026-12-29) is the SIL
  OFL 1.1 under three notices: "Copyright (c) 2020, Caleb Maclennan", "Copyright (c)
  2010-2012, Micah Rich, with Reserved Font Name: "League Gothic"" and "Copyright (c) 2010,
  Caroline Hadilaksono". It is here, byte for byte, as `LeagueGothic-OFL.txt`.

Both are shipped unmodified and under their own names, in the app and inside every SVG that
uses them. "League Gothic" is a Reserved Font Name: the name is used only for the font as it
is served, and the two shards are Google Fonts' own split of the upstream font by script,
the same kind of file as the Nunito and Lilita One shards. Nothing here changes a byte of
them, and a build that did would have to stop using the name.

An SVG that uses one of them carries both of its shards whole: about 23 kB of text for
League Gothic and 70 kB for Oswald.

## Not here

- **Helvetica (2).** A system font in Excalidraw too: `fonts/Helvetica/index.ts` registers
  `LOCAL_FONT_PROTOCOL`, which `fontFacesStylesGenerator` skips
  (`Fonts.ts@1118751f:301-304`). Nobody inlines it, least of all us.
- **Liberation Sans (9).** The file Excalidraw ships is Liberation 1.05, whose own ID 13
  points at the 1.x EULA (GPL v2 with a font exception), and that project's OFL covers 2.00
  and later only. Shipping 1.05 under the OFL would misstate its licence, and shipping 2.x
  would not be the oracle's bytes. `LICENSES.md:30` has the whole argument. **This is the
  one place our output is smaller than the oracle's** — the oracle inlines this family and
  we do not — and it is a licensing decision, not an oversight.
- **Xiaolai, Segoe UI Emoji.** CJK and emoji fallbacks, out of scope, 13MB and a system
  font respectively.

## Why a whole shard and not a subset

The oracle subsets each face to the codepoints the scene actually uses before inlining it
(`subset/subset-main.ts`, reached from `ExcalidrawFontFace.ts@1118751f:67`), which is why its
own committed snapshot carries ~1.5KB per declaration. We do not, and cannot without
harfbuzz — a WASM subsetter is a new dependency of a size this crate may not take
(BUNNY.md §3.2). So a declaration here is the whole shard, ~33% larger in base64 than the
raw bytes: one Virgil text costs 75KB of SVG where the oracle's costs about 2KB.

That is a size cost, not a behaviour one. The same glyphs are drawn at the same sizes, the
file is still self-contained, and `ponytail:` in `font_face.rs` names the upgrade path.
