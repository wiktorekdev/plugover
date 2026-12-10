#!/usr/bin/env python3
"""Draws docs/img/comparison-light.webp and comparison-dark.webp, the comparison at the top of the
README: one per GitHub theme, on a transparent background at twice the display resolution.
Icons are based on Lucide (ISC licence). Needs fontTools, rsvg-convert and ImageMagick:

  scripts/comparison.py
"""
import base64
import os
import re
import subprocess
import tempfile
from pathlib import Path

from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent

# The README caps the display width at 760 CSS pixels.
W = 1520
LABEL_W = 320
COL_W = (W - LABEL_W) // 3
HEAD_H, ROW_H, EDGE = 104, 80, 12
TEXT, HEAD = 32, 36
ICON, GAP = 36, 16

# Every product uses the same text contrast. The icon color follows the capability.
THEMES = {
    "light": {"ink": "#24292f", "yes": "#137447", "option": "#0969da", "manual": "#805700", "no": "#656d76"},
    "dark": {"ink": "#f0f6fc", "yes": "#56d364", "option": "#79c0ff", "manual": "#e3b341", "no": "#9198a1"},
}

LUCIDE = {
    "yes": '<circle cx="12" cy="12" r="10"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
    "no": '<circle cx="12" cy="12" r="10"/><path d="M8 12h8"/>',
    "tag": '<path d="M12 2H5a3 3 0 0 0-3 3v7l9 9a2 2 0 0 0 3 0l7-7a2 2 0 0 0 0-3z"/><circle cx="7.5" cy="7.5" r="1"/>',
    "lock": '<rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
    "code": '<path d="m18 16 4-4-4-4M6 8l-4 4 4 4m8.5-12-5 16"/>',
    "monitor": '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M12 17v4M8 21h8"/>',
    "terminal": '<path d="m4 6 6 6-6 6m8 0h8"/>',
}

ROWS = [
    ("Price", ("yes", "yes", "Free"), ("tag", "option", "1-device trial"), ("yes", "yes", "Free")),
    ("Open source", ("code", "yes", "MIT"), ("no", "no", "Proprietary"), ("code", "yes", "Yes")),
    ("Encryption", ("lock", "yes", "Always on"), ("lock", "option", "SSL with licence"), ("no", "no", "None built in")),
    ("Stream handoff", ("yes", "yes", "Built in"), ("code", "manual", "Via client API"), ("terminal", "manual", "Via scripts")),
    ("Setup", ("terminal", "option", "Guided setup"), ("monitor", "option", "Graphical client"), ("terminal", "option", "Command line")),
]
H = HEAD_H + ROW_H * len(ROWS) + 2 * EDGE


def icon(name: str, x: float, cy: float, colour: str) -> str:
    s = ICON / 24
    return (
        f'<g transform="translate({x},{cy - ICON / 2}) scale({s})" fill="none" stroke="{colour}" '
        f'stroke-width="{2 / s:.3f}" stroke-linecap="round" stroke-linejoin="round">{LUCIDE[name]}</g>'
    )


def text(x: float, cy: float, value: str, colour: str, weight: int, size: int = TEXT, anchor: str = "start") -> str:
    return (
        f'<text x="{x}" y="{cy}" dominant-baseline="central" text-anchor="{anchor}" font-family="Geist" '
        f'font-weight="{weight}" font-size="{size}" fill="{colour}">{value}</text>'
    )


def logo(theme: str, x: float, cy: float, height: float) -> str:
    svg = (ROOT / f"docs/img/plugover-logo-{theme}.svg").read_text()
    view = re.search(r'viewBox="([^"]+)"', svg).group(1).split()
    vw, vh = float(view[2]), float(view[3])
    scale = height / vh
    inner = re.sub(r"^<svg[^>]*>|</svg>\s*$", "", svg.strip())
    return f'<g transform="translate({x - vw * scale / 2},{cy - height / 2}) scale({scale})">{inner}</g>'


def mark(path: str, x: float, cy: float, height: float, colour: str) -> str:
    """A one-colour PNG logo (white on clear), painted in the given colour through a mask."""
    png = (ROOT / path).read_bytes()
    w, h = int.from_bytes(png[16:20], "big"), int.from_bytes(png[20:24], "big")
    width = w * height / h
    data = base64.b64encode(png).decode()
    left, top = x - width / 2, cy - height / 2
    return (
        f'<mask id="m" maskUnits="userSpaceOnUse" x="{left}" y="{top}" width="{width}" height="{height}">'
        f'<image href="data:image/png;base64,{data}" x="{left}" y="{top}" width="{width}" height="{height}"/></mask>'
        f'<rect x="{left}" y="{top}" width="{width}" height="{height}" fill="{colour}" mask="url(#m)"/>'
    )


def draw(theme: str) -> str:
    t = THEMES[theme]
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">']
    head_cy = EDGE + HEAD_H / 2
    out.append(logo(theme, LABEL_W + COL_W / 2, head_cy, 42))
    out.append(mark("docs/img/virtualhere-logo.png", LABEL_W + COL_W * 1.5, head_cy, 83, t["ink"]))
    out.append(text(LABEL_W + COL_W * 2.5, head_cy, "Plain USB/IP", t["ink"], 650, HEAD, "middle"))
    for i, (label, *cells) in enumerate(ROWS):
        cy = EDGE + HEAD_H + ROW_H * i + ROW_H / 2
        out.append(text(0, cy, label, t["ink"], 550))
        for column, (kind, tone, value) in enumerate(cells):
            x = LABEL_W + COL_W * column + 40
            out.append(icon(kind, x, cy, t[tone]))
            out.append(text(x + ICON + GAP, cy, value, t["ink"], 500))
    out.append("</svg>")
    return "\n".join(out)


# rsvg-convert finds fonts through fontconfig, so Geist goes into a font folder of its own.
with tempfile.TemporaryDirectory() as tmp:
    font = TTFont(ROOT / "docs/theme/fonts/geist.woff2")
    font.flavor = None
    font.save(f"{tmp}/geist.ttf")
    Path(f"{tmp}/fonts.conf").write_text(
        f'<?xml version="1.0"?><fontconfig><dir>{tmp}</dir><cachedir>{tmp}/cache</cachedir>'
        '<include ignore_missing="yes">/etc/fonts/fonts.conf</include></fontconfig>'
    )
    env = {**os.environ, "FONTCONFIG_FILE": f"{tmp}/fonts.conf"}
    for theme in THEMES:
        Path(f"{tmp}/{theme}.svg").write_text(draw(theme))
        subprocess.run(["rsvg-convert", f"{tmp}/{theme}.svg", "-o", f"{tmp}/{theme}.png"], env=env, check=True)
        subprocess.run(["magick", f"{tmp}/{theme}.png", "-quality", "92", ROOT / f"docs/img/comparison-{theme}.webp"], check=True)
