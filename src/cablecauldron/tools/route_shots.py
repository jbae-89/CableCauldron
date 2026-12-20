#!/usr/bin/env python3
"""Pictures of each route_matrix case: a top view and a 3-D view framed on its routes, and one
contact sheet of them all (so a change to the router can be judged by eye, not only by numbers).

    python3 tools/route_shots.py OUT_DIR [--only NAME,...]

OUT_DIR is a route_matrix --out directory (its NAME.sc and NAME.log). Writes OUT_DIR/shots/.
SOLIDCRAFT_CLI picks the solidcraft-cli; PIL makes the sheet.
"""
import argparse, concurrent.futures as cf, json, math, os, subprocess

ap = argparse.ArgumentParser()
ap.add_argument("out"); ap.add_argument("--only", default=""); ap.add_argument("--design", default="", help="plan-only runs: the design they were planned in (the routes are drawn into it)"); ap.add_argument("--jobs", type=int, default=6)
a = ap.parse_args()
cli = os.environ.get("SOLIDCRAFT_CLI", "solidcraft-cli")
shots = os.path.join(a.out, "shots")
os.makedirs(shots, exist_ok=True)
names = sorted({f[:-3] for f in os.listdir(a.out) if f.endswith(".sc")} | {f[:-12] for f in os.listdir(a.out) if f.endswith(".pieces.json")})
if a.only:
    names = [n for n in names if n in a.only.split(",")]


COLORS = ["#ff2a2a", "#22c8ff", "#ffe600", "#3cff4a", "#ff7ad9", "#ffffff"]


def routes(name):
    out = {}
    for l in open(os.path.join(a.out, name + ".log")):
        if l.startswith("route: "):
            tag, pts = l[7:].split(" [", 1)
            out[tag] = json.loads("[" + pts)
    return out


def drawn(name):
    """A plan-only case (no design saved): its planned pieces drawn into the design it was
    planned in, as 3D lines and arcs, for the picture."""
    pieces = os.path.join(a.out, name + ".pieces.json")
    if not a.design or not os.path.exists(pieces):
        return None
    steps = [{"command": "sketch.create", "params": {"plane": "XY", "name": "planned route"}},
             {"command": "sketch.options", "params": {"sketch_3d": True}}]
    for p in json.load(open(pieces)):
        if "line" in p:
            steps.append({"command": "sketch.line3d", "params": {"points": p["line"]}})
        else:
            s_, m, e = p["arc"]
            steps.append({"command": "sketch.arc3d", "params": {"start": s_, "through": m, "end": e}})
    steps.append({"command": "sketch.finish", "params": {}})
    script = os.path.join(shots, name + ".draw.json")
    json.dump(steps, open(script, "w"))
    out = os.path.join(shots, name + ".planned.sc")
    subprocess.run([cli, "run", script, "--in", a.design, "--save", out, "--quiet", "--allow-errors"], capture_output=True,
                   env=dict(os.environ, XDG_DATA_HOME=os.path.join(a.out, "xdg-shots")))
    return out if os.path.exists(out) else None


def shoot(name):
    rs = routes(name)
    pts = [p for r in rs.values() for p in r]
    if not pts:
        return []
    lo = [min(p[k] for p in pts) for k in range(3)]
    hi = [max(p[k] for p in pts) for k in range(3)]
    c = [(lo[k] + hi[k]) / 2 for k in range(3)]
    span = max(hi[0] - lo[0], hi[1] - lo[1], 40.0)
    design = os.path.join(a.out, name + ".sc")
    if not os.path.exists(design):
        design = drawn(name)
        if not design:
            return []
    made = []
    # Each cable bright, in its own color: its jacket and insulation (the bodies it has).
    names_file = os.path.join(a.out, name + ".bodies.json")
    have = json.load(open(names_file)) if os.path.exists(names_file) else []
    paint = []
    for i, t in enumerate(rs):
        for b in have:
            if b.startswith(t + " ") and (" insulation " in b or b.endswith(" jacket") or " jacket (" in b) and ":" not in b:
                paint += ["--body", f"{b}:color={COLORS[i % len(COLORS)]}"]
    for view, yaw, pitch, f in [("top", -math.pi / 2, 1.55, 1.5), ("iso", -0.9, 0.75, 1.9)]:
        p = os.path.join(shots, f"{name}-{view}.png")
        cam = {"target": c, "yaw": yaw, "pitch": pitch, "distance": span * f + 60}
        subprocess.run([cli, "snapshot", "--in", design, "--out", p, "--camera", json.dumps(cam),
                        "--width", "800", "--height", "560", "--no-grid", "--no-axes", *paint], capture_output=True,
                       env=dict(os.environ, XDG_DATA_HOME=os.path.join(a.out, "xdg-shots")))
        made.append(p)
    return made


with cf.ThreadPoolExecutor(a.jobs) as ex:
    made = list(ex.map(shoot, names))
from PIL import Image, ImageDraw
tiles = [(f"{n} {os.path.basename(p).rsplit('-', 1)[1][:-4]}", p) for n, m in zip(names, made) for p in m]
if tiles:
    W, H, cols = 400, 280, 4
    sheet = Image.new("RGB", (cols * W, -(-len(tiles) // cols) * (H + 18)), "white")
    for i, (label, p) in enumerate(tiles):
        x, y = (i % cols) * W, (i // cols) * (H + 18)
        if os.path.exists(p):
            sheet.paste(Image.open(p).convert("RGB").resize((W, H)), (x, y + 18))
        ImageDraw.Draw(sheet).text((x + 4, y + 3), label, fill="black")
    sheet.save(os.path.join(shots, "sheet.png"))
print(os.path.join(shots, "sheet.png"))
