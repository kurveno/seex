# README figures

Sources for the figures shown in `README.md` and `README.en.md`:

| figure | what it shows | files |
| --- | --- | --- |
| `workflow` | LCSC part numbers → SeEx / npnp → KiCad, Altium, Cadence | `imgs/workflow.svg`, `imgs/workflow-zh.svg` |
| `family` | the npnp / seex family tree (nlbn, npnp, seex) | `imgs/family.svg`, `imgs/family-zh.svg` |
| `versions` | supported EDA versions | `imgs/versions.svg`, `imgs/versions-zh.svg` |
| `grumble` | three-panel comic on reskins and clones | `imgs/grumble.svg`, `imgs/grumble-zh.svg` |
| `contributing` | who can help and the “real, living humans only” PR rule | `imgs/contributing.svg`, `imgs/contributing-zh.svg` |

Each figure is plain HTML/CSS (`src/*.html` for English, `src/zh/*.html` for
Chinese, 1600px wide) drawn with the brand colours `#163b52` (navy) and
`#f26b38` (orange). English text uses **Iosevka NF**, Chinese text uses
**MiSans**; emoji are hand-drawn inline SVG icons (`emoji_svg.py`, which was
used to convert emoji characters in the HTML to those icons).

## Rebuilding

```bash
pip install pymupdf
python figures/render.py
```

`render.py` prints each page with headless Chrome to a PDF and converts it to
SVG with PyMuPDF (`text_as_path=True`), so every glyph is a vector path and the
figure stays sharp at any zoom. The results are written to `imgs/`.

Set `CHROME=/path/to/chrome` if Chrome is not in the default location.
