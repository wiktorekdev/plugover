#!/usr/bin/env python3
"""Draws docs/img/readme-comparison-light.webp and readme-comparison-dark.webp, the comparison at the top of the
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
HEAD_H, ROW_H, EDGE = 82, 80, 12
TEXT, HEAD = 32, 36
ICON, GAP = 36, 14
COLUMN_INSET = 40

# Plugover uses purple icons. The other columns use green for positive entries and grey for limitations.
THEMES = {
    "light": {
        "ink": "#24292f", "yes": "#137447", "muted": "#656d76",
        "brand_accent": "#7836cb", "frame": "#8c959f",
    },
    "dark": {
        "ink": "#f0f6fc", "yes": "#56d364", "muted": "#9198a1",
        "brand_accent": "#b586ff", "frame": "#8b949e",
    },
}

LUCIDE = {
    "yes": '<circle cx="12" cy="12" r="10"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
    "no": '<circle cx="12" cy="12" r="10"/><path d="M8 12h8"/>',
    "tag": '<path d="M12 2H5a3 3 0 0 0-3 3v7l9 9a2 2 0 0 0 3 0l7-7a2 2 0 0 0 0-3z"/><circle cx="7.5" cy="7.5" r="1"/>',
    "lock": '<rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
    "code": '<path d="m18 16 4-4-4-4M6 8l-4 4 4 4m8.5-12-5 16"/>',
    "download": '<path d="M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4"/>',
    "terminal": '<path d="m4 6 6 6-6 6m9 0h7"/>',
}

ROWS = [
    ("Price", ("yes", "yes", "Free"), ("tag", "muted", "Paid for 2+ devices"), ("yes", "yes", "Free")),
    ("Open source", ("code", "yes", "GPL-3.0"), ("no", "muted", "Proprietary"), ("code", "yes", "Yes")),
    ("Encryption", ("lock", "yes", "Always on"), ("lock", "muted", "SSL with licence"), ("no", "muted", "None built in")),
    ("Stream integration", ("yes", "yes", "Built in"), ("no", "muted", "Not built in"), ("no", "muted", "Not built in")),
    ("Installation", ("download", "yes", "Same installer"), ("download", "muted", "Separate downloads"), ("terminal", "muted", "Manual setup")),
]
H = HEAD_H + ROW_H * len(ROWS) + 2 * EDGE


def icon(name: str, x: float, cy: float, colour: str) -> str:
    s = ICON / 24
    return (
        f'<g transform="translate({x},{cy - ICON / 2}) scale({s})" fill="none" stroke="{colour}" '
        f'stroke-width="{2.5 / s:.3f}" stroke-linecap="round" stroke-linejoin="round">{LUCIDE[name]}</g>'
    )


def text(x: float, cy: float, value: str, colour: str, weight: int, size: int = TEXT) -> str:
    return (
        f'<text x="{x}" y="{cy}" dominant-baseline="central" font-family="Geist" '
        f'font-weight="{weight}" font-size="{size}" fill="{colour}">{value}</text>'
    )


def logo(theme: str, x: float, cy: float, height: float) -> str:
    svg = (ROOT / f"docs/img/plugover-logo-{theme}.svg").read_text()
    view = re.search(r'viewBox="([^"]+)"', svg).group(1).split()
    scale = height / float(view[3])
    inner = re.sub(r"^<svg[^>]*>|</svg>\s*$", "", svg.strip())
    t = THEMES[theme]
    inner = inner.replace('fill="#8B3DFF"', f'fill="{t["brand_accent"]}"')
    return f'<g transform="translate({x},{cy - height / 2}) scale({scale})">{inner}</g>'


def virtualhere_mark(x: float, cy: float, colour: str) -> str:
    # The symbol from the official website logo, cropped above its stacked wordmark:
    # https://www.virtualhere.com/sites/default/files/VirtualHere-LOGO-WHITE_2.png
    png = base64.b64encode((ROOT / "docs/img/virtualhere-logo.png").read_bytes()).decode()
    top = cy - 20
    return (
        f'<mask id="virtualhere" maskUnits="userSpaceOnUse" x="{x}" y="{top}" width="44" height="40">'
        f'<image href="data:image/png;base64,{png}" x="{x}" y="{top}" width="44" height="40"/>'
        '</mask>'
        f'<rect x="{x}" y="{top}" width="44" height="40" fill="{colour}" mask="url(#virtualhere)"/>'
    )


def draw(theme: str) -> str:
    t = THEMES[theme]
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">']
    head_cy = EDGE + HEAD_H / 2
    first_column = LABEL_W + COLUMN_INSET
    out.append(
        f'<rect x="{first_column - 30}" y="4" width="{COL_W - 20}" height="{H - 8}" rx="22" '
        f'fill="{t["ink"]}" fill-opacity=".035" stroke="{t["frame"]}" '
        'stroke-opacity=".55" stroke-width="2"/>'
    )
    out.append(text(0, head_cy, "Feature", t["ink"], 650))
    out.append(logo(theme, first_column, head_cy, 42))
    out.append(virtualhere_mark(first_column + COL_W, head_cy, t["ink"]))
    out.append(text(first_column + COL_W + 54, head_cy, "VirtualHere", t["ink"], 650, HEAD))
    out.append(text(first_column + 2 * COL_W, head_cy, "Plain USB/IP", t["ink"], 650, HEAD))
    for i, (label, *cells) in enumerate(ROWS):
        cy = EDGE + HEAD_H + ROW_H * i + ROW_H / 2
        out.append(text(0, cy, label, t["ink"], 550))
        for column, (kind, tone, value) in enumerate(cells):
            x = first_column + COL_W * column
            icon_colour = t["brand_accent"] if column == 0 else t[tone]
            weight = 650 if column == 0 else 500
            out.append(icon(kind, x, cy, icon_colour))
            out.append(text(x + ICON + GAP, cy, value, t["ink"], weight))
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
        subprocess.run(["magick", f"{tmp}/{theme}.png", "-quality", "92", ROOT / f"docs/img/readme-comparison-{theme}.webp"], check=True)
