#!/usr/bin/env python3
"""Writes the plugin's icons (cablecauldron/icons/*.svg): a cross-section per cable type for the Cable
dropdown, and one per entry. They follow SolidCraft's icon rules (crates/look/icons/design:
viewBox 0 0 64 64, palette colors only, absolute M L C Q A Z paths, round caps and joins), which
this script checks again before writing.

    python3 tools/gen_icons.py
"""
import math
import re
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "cablecauldron/icons"

# SolidCraft's icon palette, by role (palette.toml `source` values).
INK = "#34465b"
P1, P2, P3 = "#e2e8ef", "#b8c3cf", "#8e9faf"
A1, A2, A3 = "#b9ddf8", "#328bd3", "#236ead"
O1, O2, O3 = "#f1d2af", "#c06f00", "#a45000"
Y1, Y2, Y3 = "#e5d99b", "#a28200", "#826700"
PALETTE = {INK, P1, P2, P3, A1, A2, A3, O1, O2, O3, Y1, Y2, Y3, "#6f879c", "#ffffff"}

COPPER = O3
SINGLES = [A2, O2, Y2, P3, INK]
PAIRS = [(A1, A2), (O1, O2), (Y1, Y2), (P1, P3)]


def f(x):
    return f"{x:.2f}".rstrip("0").rstrip(".")


def circle(cx, cy, r, fill, stroke=None, width=None):
    s = f'<circle cx="{f(cx)}" cy="{f(cy)}" r="{f(r)}" fill="{fill}"'
    if stroke:
        s += f' stroke="{stroke}" stroke-width="{f(width)}" stroke-linecap="round" stroke-linejoin="round"'
    return s + "/>"


def path(d, fill="none", stroke=None, width=None):
    s = f'<path d="{d}" fill="{fill}"'
    if stroke:
        s += f' stroke="{stroke}" stroke-width="{f(width)}" stroke-linecap="round" stroke-linejoin="round"'
    return s + "/>"


def svg(title, body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><title>{title}</title>{"".join(body)}</svg>\n'


def ring(n, r, start):
    return [(32 + r * math.cos(start + 2 * math.pi * j / n), 32 - r * math.sin(start + 2 * math.pi * j / n)) for j in range(n)]


def section(kind, n):
    """Cross-section: jacket, insulated conductors, copper."""
    body = []
    if kind == "c" and n == 1:
        body.append(circle(32, 32, 20, SINGLES[0], INK, 3))
        body.append(circle(32, 32, 9, COPPER))
        return body
    body.append(circle(32, 32, 27, P2, INK, 3))
    if kind == "c":
        ri = {2: 10.5, 3: 10, 4: 9, 5: 8}[n]
        rr = (2 * ri + 1.5) / (2 * math.sin(math.pi / n))
        start = math.pi / n - math.pi / 2 if n % 2 == 0 else math.pi / 2
        for j, (x, y) in enumerate(ring(n, rr, start)):
            body.append(circle(x, y, ri, SINGLES[j], INK, 1.5))
            body.append(circle(x, y, ri * 0.42, COPPER))
    else:
        ri = {1: 10, 2: 8, 3: 7, 4: 6}[n]
        h = ri + 0.8
        rr = {1: 0, 2: h, 3: 10.5, 4: 12.5}[n]
        for k in range(n):
            a = math.pi / 2 + 2 * math.pi * k / n
            cx, cy = 32 + rr * math.cos(a), 32 - rr * math.sin(a)
            tx, ty = -math.sin(a), -math.cos(a)
            for side, col in zip((-1, 1), PAIRS[k]):
                x, y = cx + side * h * tx, cy + side * h * ty
                body.append(circle(x, y, ri, col, INK, 1.5))
                body.append(circle(x, y, ri * 0.42, COPPER))
    return body


def stripped_cable(y, scale_=1.0, x0=6, x1=58):
    """A cable seen from the side, its right end stripped: jacket, insulation, copper."""
    t = 7 * scale_
    j_end, i_end = x0 + (x1 - x0) * 0.55, x0 + (x1 - x0) * 0.8
    return [
        path(f"M {f(x0)} {f(y)} L {f(j_end)} {f(y)}", stroke=INK, width=t + 3),
        path(f"M {f(x0)} {f(y)} L {f(j_end)} {f(y)}", stroke=A2, width=t),
        path(f"M {f(j_end)} {f(y)} L {f(i_end)} {f(y)}", stroke=INK, width=t * 0.6 + 2),
        path(f"M {f(j_end)} {f(y)} L {f(i_end)} {f(y)}", stroke=O1, width=t * 0.6),
        path(f"M {f(i_end)} {f(y)} L {f(x1)} {f(y)}", stroke=COPPER, width=t * 0.3),
    ]


icons = {}
for k, n in [("c", i) for i in range(1, 6)] + [("p", i) for i in range(1, 5)]:
    word = "conductor" if k == "c" else "pair"
    icons[f"{k}{n}"] = svg(f"{n} {word}", section(k, n))

curve = "M 8 50 C 22 50 20 14 34 14 C 46 14 44 36 56 36"
icons["route"] = svg("Route Cable", [
    path(curve, stroke=INK, width=11), path(curve, stroke=A2, width=7),
    circle(8, 50, 4, P2, INK, 2), circle(56, 36, 4, P2, INK, 2),
])
OUTLINE = 2.55  # SolidCraft's geometry outline weight
ACTION = 4.25   # its action / sketch stroke weight


def cable_stroke(d, core, width=ACTION):
    """A wire drawn flat: an ink outline with its color inside."""
    return [path(d, stroke=INK, width=width + 2 * OUTLINE * 0.6), path(d, stroke=core, width=width)]


def cauldron():
    """CableCauldron, flat front view: a pot woven from colored wires on a cable rim, with
    cable handles and legs, bubbling, and three little stripped cables curling up as smoke."""
    pot = "M 14 29 C 5.5 32.5 5 45 11.5 50.5 C 17.5 55.5 46.5 55.5 52.5 50.5 C 59 45 58.5 32.5 50 29 Z"
    body = [
        # Legs: short and sturdy, ink.
        path("M 19 52 L 16 59", stroke=INK, width=ACTION + 0.6), path("M 45 52 L 48 59", stroke=INK, width=ACTION + 0.6),
        path("M 32 55 L 32 60", stroke=INK, width=ACTION + 0.6),
        # Handles: loops of cable either side.
        *cable_stroke("M 12.5 32 C 4.5 31 3.5 41 9 42", P3, 3.2),
        *cable_stroke("M 51.5 32 C 59.5 31 60.5 41 55 42", P3, 3.2),
        # The pot: gray, then woven through with wire bands (kept inside its outline).
        '<defs><clipPath id="pot"><path d="' + pot + '" fill="' + INK + '"/></clipPath></defs>',
        path(pot, fill=P2),
        '<g clip-path="url(#pot)">',
    ]
    for y, color in [(33.5, O2), (39, A2), (44.5, Y2), (50, A3)]:
        body += cable_stroke(f"M 2 {f(y)} Q 32 {f(y + 3.2)} 62 {f(y)}", color, 3.6)
    # Copper ties binding the bands, over one, under the next.
    for x, y0, y1 in [(20, 31.5, 36.5), (32, 37.8, 43.2), (44, 31.5, 36.5), (26, 43.6, 49), (38, 43.6, 49)]:
        body += [path(f"M {f(x)} {f(y0)} L {f(x)} {f(y1)}", stroke=COPPER, width=2.2)]
    body += ['</g>', path(pot, stroke=INK, width=OUTLINE)]
    # The rim: a thick jacketed cable across the top, a highlight along it.
    body += cable_stroke("M 12.5 28 L 51.5 28", P3, 5.2)
    body += [path("M 15.5 26.6 L 48.5 26.6", stroke=P1, width=1.4)]
    # Bubbles at the brim.
    body += [circle(24, 23.2, 2.2, A1, INK, 1.6), circle(41.5, 22.5, 1.6, A1, INK, 1.4)]
    # Smoke: three little cables curling up, each stripped at its tip: jacket, insulation, copper.
    for d, tip_d, cu_d, color in [
        ("M 21 25 Q 16 19 21 14.5 Q 25 11 21.5 8", "M 21.5 8 L 20.4 6", "M 20.4 6 L 19.6 4.2", P1),
        ("M 32 25 Q 37.5 18.5 32 13 Q 27.5 9 31.5 6.5", "M 31.5 6.5 L 33 4.9", "M 33 4.9 L 34.3 3.6", A1),
        ("M 43 25 Q 48 20.5 43.5 16 Q 40 12.5 43.5 10", "M 43.5 10 L 45 8.4", "M 45 8.4 L 46.3 7.2", P1),
    ]:
        body += cable_stroke(d, color, 2.6)
        body += [path(tip_d, stroke=INK, width=2.9), path(tip_d, stroke=O1, width=1.6), path(cu_d, stroke=COPPER, width=1.4)]
    return body


icons["cablecauldron"] = svg("CableCauldron", cauldron())
insert_curve = "M 12 50 C 26 50 38 14 52 14"
icons["insert"] = svg("Insert Wire", [
    path(insert_curve, stroke=INK, width=10), path(insert_curve, stroke=A2, width=6),
    circle(12, 50, 6, P1, INK, 3), circle(52, 14, 6, P1, INK, 3),
])
icons["breakout"] = svg("Breakout", [
    path("M 6 32 L 30 32", stroke=INK, width=13), path("M 6 32 L 30 32", stroke=A2, width=9),
    path("M 30 29 C 40 29 42 14 56 14", stroke=O2, width=4),
    path("M 30 32 L 56 32", stroke=Y2, width=4),
    path("M 30 35 C 40 35 42 50 56 50", stroke=P3, width=4),
    circle(57, 14, 3, COPPER), circle(57, 32, 3, COPPER), circle(57, 50, 3, COPPER),
])
# Terminate: a conductor bent square through a plate, a solder cone on its far side.
icons["terminate"] = svg("Terminate", [
    path("M 40 6 L 40 58", stroke=INK, width=12), path("M 40 6 L 40 58", stroke=P2, width=8),
    path("M 4 20 L 18 20", stroke=INK, width=11), path("M 4 20 L 18 20", stroke=A2, width=7),
    path("M 18 20 L 24 20 Q 28 20 28 24 L 28 30 Q 28 32 30 32 L 50 32", stroke=COPPER, width=3.5),
    path("M 46 25 L 54 30 L 54 34 L 46 39 Z", fill=P1, stroke=INK, width=2),
])
# Edit Cable: a route through a waypoint.
edit_curve = "M 8 52 C 18 52 20 32 32 32 C 44 32 46 12 56 12"
icons["cable"] = svg("Cable", stripped_cable(32, 1.6))


def lint(name, text):
    """SolidCraft's icon checks (lint_icons.py), for one file."""
    bad = []
    root = ET.fromstring(text)
    ns = "{http://www.w3.org/2000/svg}"
    if root.get("viewBox") != "0 0 64 64":
        bad.append("viewBox")
    ok_tags = {"svg", "title", "path", "circle", "defs", "mask", "clipPath", "g"}
    for el in root.iter():
        tag = el.tag.replace(ns, "")
        if tag not in ok_tags:
            bad.append(f"<{tag}>")
        for a in ("transform", "style", "class"):
            if el.get(a):
                bad.append(f"{a} on <{tag}>")
        if tag == "path" and not re.fullmatch(r"[MLCQAZ0-9 .\-]+", el.get("d", "")):
            bad.append("path data")
        for k in ("fill", "stroke"):
            v = el.get(k)
            if v in (None, "none") or v == "currentColor":
                continue
            if v.lower() not in PALETTE:
                bad.append(f"{k}={v}")
        if el.get("stroke") not in (None, "none"):
            if not el.get("stroke-width"):
                bad.append("stroke without width")
            if el.get("stroke-linejoin") != "round" or el.get("stroke-linecap") != "round":
                bad.append("square stroke")
        if tag in ("path", "circle") and el.get("fill") is None and el.get("stroke") is None:
            bad.append(f"<{tag}> without paint")
    if len(text.encode()) > 64 * 1024:
        bad.append("over 64 KiB")
    if bad:
        raise SystemExit(f"{name}: {', '.join(bad)}")


def png(path, size, pixel):
    """A small RGBA PNG, written without any imaging library."""
    import struct
    import zlib
    rows = b"".join(b"\x00" + b"".join(bytes(pixel(x, y)) for x in range(size)) for y in range(size))
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def swatch(path, rgb, kind="fill"):
    """A round swatch: a color with a dark rim; `scheme`: split dark/light; `custom`: a hue wheel."""
    size, c, r = 32, 15.5, 14.0
    rim = (52, 70, 91)
    def pixel(x, y):
        d = math.hypot(x - c, y - c)
        if d > r + 0.5:
            return (0, 0, 0, 0)
        if d > r - 1.6:
            return (*rim, 255)
        if kind == "scheme":
            return (*((40, 40, 40) if x + y < 2 * c else (226, 232, 239)), 255)
        if kind == "custom":
            hue = (math.atan2(y - c, x - c) / (2 * math.pi)) % 1.0
            import colorsys
            rr, gg, bb = colorsys.hsv_to_rgb(hue, 0.75, 0.95)
            return (int(rr * 255), int(gg * 255), int(bb * 255), 255)
        return (*rgb, 255)
    png(path, size, pixel)


OUT.mkdir(parents=True, exist_ok=True)
import json as _json
for key, _title, hexv in _json.loads((ROOT / "tools/colors.json").read_text()):
    swatch(OUT / f"swatch-{key}.png", tuple(int(hexv[i:i + 2], 16) for i in (1, 3, 5)))
swatch(OUT / "swatch-scheme.png", (0, 0, 0), "scheme")
swatch(OUT / "swatch-custom.png", (0, 0, 0), "custom")
for name, text in icons.items():
    lint(name, text)
    (OUT / f"{name}.svg").write_text(text)
print(f"{len(icons)} icons in {OUT.relative_to(ROOT)}")
