#!/usr/bin/env python3
"""Render the README figures (HTML -> PDF -> SVG).

For each figure in ``figures/src`` (English) and ``figures/src/zh`` (Chinese):

1. headless Chrome prints the HTML page to a PDF (the page size comes from the
   ``@page`` rule in the HTML, so the canvas matches the design);
2. PyMuPDF turns the PDF into an SVG with all text converted to vector paths.

The SVGs are written to ``imgs/<name>.svg`` (English) and
``imgs/<name>-zh.svg`` (Chinese) and are embedded directly by the READMEs.

Requires:
  * Python 3 with ``pymupdf`` (``pip install pymupdf``)
  * Google Chrome (override the path with ``CHROME=/path/to/chrome``)
  * the fonts used by the figures: Iosevka NF (English), MiSans (Chinese)
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import pymupdf

FIGURES = ["workflow", "family", "versions", "grumble", "contributing"]

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent
OUT = REPO / "imgs"

DEFAULT_CHROME = {
    "nt": r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    "posix": "/usr/bin/google-chrome",
}


def find_chrome() -> str:
    env = os.environ.get("CHROME")
    if env:
        return env
    candidates = [
        DEFAULT_CHROME["nt" if os.name == "nt" else "posix"],
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ]
    for candidate in candidates:
        if Path(candidate).exists():
            return candidate
    found = shutil.which("google-chrome") or shutil.which("chrome") or shutil.which("chromium")
    if not found:
        raise SystemExit("Chrome not found; set CHROME=/path/to/chrome")
    return found


def print_pdf(chrome: str, html: Path, pdf: Path) -> None:
    subprocess.run(
        [
            chrome,
            "--headless=new",
            "--disable-gpu",
            "--no-pdf-header-footer",
            f"--print-to-pdf={pdf}",
            html.resolve().as_uri(),
        ],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def pdf_to_svg(pdf: Path, svg: Path) -> int:
    doc = pymupdf.open(pdf)
    page = doc[0]
    text = page.get_svg_image(text_as_path=True)
    svg.write_text(text, encoding="utf-8")
    doc.close()
    return len(text)


def main() -> None:
    chrome = find_chrome()
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmpdir = Path(tmp)
        for name in FIGURES:
            for lang, src in (("en", ROOT / "src" / f"{name}.html"), ("zh", ROOT / "src" / "zh" / f"{name}.html")):
                pdf = tmpdir / f"{name}-{lang}.pdf"
                print_pdf(chrome, src, pdf)
                target = OUT / (f"{name}.svg" if lang == "en" else f"{name}-{lang}.svg")
                size = pdf_to_svg(pdf, target)
                print(f"{target.relative_to(REPO)}  ({size // 1024} KB)")


if __name__ == "__main__":
    sys.exit(main())
