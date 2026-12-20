#!/usr/bin/env python3
"""Insert a wire for each case on its own copy of a design, in parallel, and report how each
was routed: on the grid (lanes, square turns) or by the fallback planner, its length, its
tightest bend and the time it took.

    python3 tools/route_matrix.py CASES.json --in DESIGN.sc [--jobs 6] [--out DIR] [--only NAME,...]

CASES.json: {"defaults": {insert params}, "cases": [{"name", "a": pick, "b": pick, "params"?: {...},
"then"?: [[entry, params], ...]}]}, picks as SolidCraft takes them ({"type": "face", "body",
"index", "point"}). A case's `then` runs more plugin entries after the insert (e.g. bunch).
SOLIDCRAFT_CLI picks the solidcraft-cli. Each case's saved design and log go in --out.
"""
import argparse, concurrent.futures as cf, json, os, re, subprocess, tempfile, time

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ap = argparse.ArgumentParser()
ap.add_argument("cases"); ap.add_argument("--in", dest="src", required=True)
ap.add_argument("--jobs", type=int, default=6); ap.add_argument("--out", default="route-matrix-out")
ap.add_argument("--only", default=""); ap.add_argument("--profile", action="store_true", help="SolidCraft's own time table in each log"); ap.add_argument("--plan-only", action="store_true", help="routes only: nothing built, nothing checked but the routes"); ap.add_argument("--pkg", default=os.path.join(root, "cablecauldron"))
a = ap.parse_args()
cli = os.environ.get("SOLIDCRAFT_CLI", "solidcraft-cli")
pkg = os.path.abspath(a.pkg)
os.makedirs(a.out, exist_ok=True)
spec = json.load(open(a.cases))
cases = [c for c in spec["cases"] if not a.only or c["name"] in a.only.split(",")]


def run(steps, data, src=None, save=None):
    with tempfile.TemporaryDirectory() as d:
        sp, op = os.path.join(d, "s.json"), os.path.join(d, "o.json")
        json.dump(steps, open(sp, "w"))
        lim = os.path.join(d, "limits.json")
        json.dump({"max_fuel": 4000000000000, "max_memory_mib": 4096}, open(lim, "w"))
        cmd = [cli, "run", sp, "--results", "--quiet", "--json-out", op, "--allow-errors", "--plugin-limits", lim]
        cmd += ["--in", src] if src else []
        cmd += ["--save", save] if save else []
        cmd += ["--profile"] if a.profile and src else []
        r = subprocess.run(cmd, capture_output=True, text=True, env=dict(os.environ, XDG_DATA_HOME=data))
        out = json.load(open(op)) if os.path.exists(op) and os.path.getsize(op) else None
        return out, r.stderr.strip()


approval = run([{"command": "plugin.inspect", "params": {"path": pkg}}], os.path.join(a.out, "xdg-inspect"))[0]
approval = (approval["results"] if isinstance(approval, dict) else approval)[0]["approval"]


def case(c):
    name = c["name"]
    data = os.path.join(a.out, f"xdg-{name}")
    params = dict(spec.get("defaults", {}), **c.get("params", {}), ends=[c["a"], c["b"]])
    steps = [{"command": "plugin.run", "params": {"path": pkg, "approval": approval, "entry": "plan" if a.plan_only else "insert", "params": params}}]
    for entry, p in c.get("then", []):
        steps.append({"command": "plugin.run", "params": {"path": pkg, "approval": approval, "entry": entry, "params": p}})
    # What was built, to check against what was asked (saved first: a check that fails keeps it).
    made = expected(c)
    if a.plan_only:
        steps = steps[:1]
    nsteps = len(steps)
    steps += [] if a.plan_only else [{"command": "file.save_as", "params": {"path": os.path.abspath(os.path.join(a.out, f"{name}.sc"))}},
              {"command": "inspect.measure", "params": {"names_only": True}},
              {"command": "appearance.list", "params": {}}]
    steps += [] if a.plan_only else [{"command": "inspect.measure", "params": {"bodies": [f"{tag} conductor {i + 1}" for i in range(m["n"])]}} for tag, m in made.items() if not tag.startswith("_")]
    t = time.time()
    out, err = run(steps, data, a.src, None)
    secs = time.time() - t
    res = out.get("results", []) if isinstance(out, dict) else (out or [])
    error = out.get("error") if isinstance(out, dict) else None
    checks = [] if a.plan_only else check(made, res[nsteps:], error, nsteps)
    # (For the pictures: which bodies each cable has.)
    if not a.plan_only and len(res) > nsteps + 1:
        r1 = res[nsteps + 1]
        r1 = r1.get("result", r1) if isinstance(r1, dict) else {}
        json.dump([b["name"] for b in r1.get("bodies", []) if b.get("name", "").startswith("Cable ")], open(os.path.join(a.out, f"{name}.bodies.json"), "w"))
    res = res[:nsteps]
    if error and error.get("step", 0) > nsteps:
        error = None  # (a check's own step: reported by the checks)
    logs = [m["message"] for r in res if isinstance(r, dict) for m in r.get("messages", [])]
    open(os.path.join(a.out, f"{name}.log"), "w").write("\n".join(logs) + ("\nERROR " + json.dumps(error) if error else "") + "\n" + (err if a.profile else err[-4000:]))
    routes = {}
    bends = {}
    dress = {}
    for l in logs:
        if l.startswith("bend: "):
            tag, r = l[6:].rsplit(" ", 1)
            bends[tag] = float(r)
        # (plan-only) Each end's straight, first bend and how far it goes out past its face;
        # how much is held by a part and its longest stretch in the air.
        m = re.match(r"approach: (.+) ([ab]) straight (\S+) bend (\S+) over (\S+)", l)
        if m:
            dress.setdefault(m[1], {})[m[2]] = {"straight": float(m[3]), "bend": float(m[4]), "over": float(m[5])}
        m = re.match(r"support: (.+) share (\S+) air (\S+)", l)
        if m:
            dress.setdefault(m[1], {})["support"] = {"share": float(m[2]), "air": float(m[3])}
        if l.startswith("route: "):
            tag, pts = l[7:].split(" [", 1)
            corners = json.loads("[" + pts)
            # Between its corners every 2 mm (arcs as chords).
            dense = []
            for i in range(len(corners) - 1):
                p0, p1 = corners[i], corners[i + 1]
                n = max(1, int(sum((p1[k] - p0[k]) ** 2 for k in range(3)) ** 0.5 / 2.0))
                dense += [[p0[k] + (p1[k] - p0[k]) * j / n for k in range(3)] for j in range(n)]
            routes[tag] = dense + corners[-1:]
    grid = [l for l in logs if l.startswith("grid:")]
    on_grid = any("passes through []" in l for l in grid)
    direct = any(l.startswith("direct:") for l in logs)
    first = res[0].get("result", {}) if res and isinstance(res[0], dict) else {}
    bend = [l for l in grid if "tightest bend" in l]
    if a.plan_only and first.get("pieces"):
        json.dump(first["pieces"], open(os.path.join(a.out, f"{name}.pieces.json"), "w"))
    return {"name": name, "checks": checks, "rules": rules(routes, c.get("rules", {}), bends, dress, any(e in ("bunch", "assemble", "dress") for e, _ in c.get("then", []))), "ok": error is None and bool(first), "planner": "direct" if direct else "grid" if on_grid else ("fallback" if first else "-"),
            "length": first.get("length_mm"), "bend": bend[-1].split("bend ")[-1] if bend else "", "secs": round(secs),
            "error": (error or {}).get("error", "")[:160] if error else "", "notes": first.get("notes") or first.get("note") or ""}


# What each setting should give, kept here apart from the plugin (so a mistake there shows).
COLORS = {"black": "#1f1f1f", "white": "#f2f2ee", "red": "#c62828", "blue": "#1e5bb8", "orange": "#ef7d1a", "green": "#2e8b3e",
           "brown": "#6d4022", "gray": "#8a8d91", "slate": "#6b7b8c", "yellow": "#f2c230", "green-yellow": "#9cc43a",
           "white-blue": "#d9e4f6", "white-orange": "#f9e2cc", "white-green": "#d8ecd9", "white-brown": "#eadfd5"}
PAIRS = {"tia568": [["white-blue", "blue"], ["white-orange", "orange"], ["white-green", "green"], ["white-brown", "brown"]],
         "nec": [["black", "white"], ["red", "white"], ["blue", "white"], ["orange", "white"]],
         "iec": [["brown", "blue"], ["black", "gray"], ["gray", "blue"], ["black", "brown"]],
         "dc": [["red", "black"], ["white", "green"], ["yellow", "blue"], ["orange", "brown"]]}
SINGLES = {("nec", 1): ["black"], ("nec", 2): ["black", "white"], ("nec", 3): ["black", "white", "green"], ("nec", 4): ["black", "red", "white", "green"],
           ("nec", 5): ["black", "red", "blue", "white", "green"], ("iec", 1): ["brown"], ("iec", 2): ["brown", "blue"], ("iec", 3): ["brown", "blue", "green-yellow"],
           ("iec", 4): ["brown", "black", "gray", "green-yellow"], ("iec", 5): ["brown", "black", "gray", "blue", "green-yellow"]}
JACKET_OF_SCHEME = {"tia568": "#3a73c9", "iec": "#2b2b2b", "dc": "#232323"}
NAMED = {k: h for k, _, h in json.load(open(os.path.join(root, "tools", "colors.json")))}


def awg_mm(awg):
    return 0.127 * 92 ** ((36 - int(awg)) / 39)


def expected(c):
    """Each cable the case makes (Cable 1, 2, ...): what it should be built as."""
    asks = [dict(spec.get("defaults", {}), **c.get("params", {}))] + [p for e, p in c.get("then", []) if e == "insert"]
    out = {}
    for i, p in enumerate(asks):
        t = p.get("cable_type", "p1")
        n = int(t[1:]) * (2 if t[0] == "p" else 1)
        scheme = p.get("colors") or ("tia568" if t[0] == "p" else "nec")
        if t[0] == "p":
            ins = [x for pr in PAIRS[scheme][:n // 2] for x in pr]
        else:
            ins = SINGLES.get((scheme, n)) or {"tia568": ["blue", "orange", "green", "brown", "slate"], "dc": ["red", "black", "white", "green", "yellow"]}[scheme][:n]
        awg = p.get("awg", "22")
        jc = p.get("jacket_color", "scheme")
        jhex = NAMED.get(jc) if jc != "scheme" else JACKET_OF_SCHEME.get(scheme) or {"12": "#f2c230", "10": "#e8812c", "8": "#232323", "6": "#232323"}.get(awg, "#efefea")
        ends = {e: (p.get(f"{e}_style", "solder") if p.get(f"{e}_terminate") else None) for e in "ab"}
        out[f"Cable {i + 1}"] = {"n": n, "ins": ins, "jacket": p.get("jacket", t != "c1"), "jacket_hex": jhex, "d": awg_mm(awg), "ends": ends}
    # Dressed: what it was dressed with, over them.
    for e, q in c.get("then", []):
        if e == "dress":
            out["_dress"] = {"jacket": "Jacket", "thread": "Threading", "tape": "Tape", "ties": "Ties", "sleeve": "Spiral wrap"}[q.get("style", "ties")]
    return out


def check(made, res, error, nsteps):
    """What was built against what was asked: each problem as a line."""
    bad = []
    if error and error.get("step", 0) <= nsteps:
        return ["not built"]
    r = [x.get("result", x) if isinstance(x, dict) else x for x in res]
    if len(r) < 3:
        return [f"check step failed: {json.dumps(error)[:200]}"]
    import re
    # (A body cut in two keeps its name with " (1)" on: taken as the same.)
    raw = {b["name"] for b in r[1].get("bodies", [])}
    plain = {re.sub(r" \(\d+\)$", "", x): x for x in raw}
    names = set(plain) | raw
    looks = {re.sub(r" \(\d+\)$", "", k): v for k, v in r[2].get("bodies", {}).items()}
    looks.update(r[2].get("bodies", {}))
    plain_of = lambda x: re.sub(r" \(\d+\)$", "", x)
    if made.get("_dress") and not any(x.startswith(made["_dress"] + " over ") for x in raw):
        bad.append(f"dressed: no {made['_dress'].lower()}")
    made = {t: m for t, m in made.items() if not t.startswith("_")}
    for k, (tag, m) in enumerate(made.items()):
        own = sorted(x for x in raw if x.startswith(tag + " "))
        for i, col in enumerate(m["ins"]):
            body = f"{tag} insulation {i + 1} {col}"
            if body not in names:
                bad.append(f"{tag}: no `{body}` (has {[x for x in own if ' insulation ' in x][:6]})")
            elif looks.get(body, {}).get("color", "").lower() != COLORS[col]:
                bad.append(f"{tag}: {body} is {looks.get(body, {}).get('color')}, not {COLORS[col]}")
        jk = f"{tag} jacket"
        if m["jacket"] != (jk in names):
            bad.append(f"{tag}: jacket {'missing' if m['jacket'] else 'not asked for'}")
        elif m["jacket"] and looks.get(jk, {}).get("color", "").lower() != (m["jacket_hex"] or "").lower():
            bad.append(f"{tag}: jacket is {looks.get(jk, {}).get('color')}, not {m['jacket_hex']}")
        for e, style in m["ends"].items():
            E = e.upper()
            word = {"crimp": "ferrule", "spade": "spade", "solder": "solder"}.get(style)
            if word and not any(f" {word} " in x + " " for x in own if f"end {E}" in x or True):
                bad.append(f"{tag}: end {E} {style}: no {word} bodies")
        want = sum(1 for s in m["ends"].values() if s == "crimp") * m["n"]
        got = sum(1 for x in own if re.search(r" ferrule \d+$", plain_of(x)))
        if want and got != want:
            bad.append(f"{tag}: {got} ferrules, not {want}")
        want = sum(1 for s in m["ends"].values() if s == "spade") * m["n"]
        got = sum(1 for x in own if re.search(r" spade \d+$", plain_of(x)))
        if want and got != want:
            bad.append(f"{tag}: {got} spades, not {want}")
        if 3 + k < len(r):
            for b in r[3 + k].get("bodies", []):
                if b.get("area_mm2"):
                    d = 4 * b.get("volume_mm3", 0) / b["area_mm2"]
                    if abs(d - m["d"]) > 0.12 * m["d"] + 0.05:
                        bad.append(f"{b['name']}: {d:.3f} mm across, not {m['d']:.3f} (its gauge)")
        else:
            bad.append(f"{tag}: conductors not all there ({json.dumps(error)[:160] if error else ''})")
    return bad


def rules(routes, want, bends=None, dress=None, bunched=False):
    """How each route keeps the rules: low (how far it climbs above its higher end), no loops
    (it never comes back near where it was), no doubling back (along each axis), not far round
    (its length against the square distance between its ends), and for a bunch, how much of
    each runs beside another of the bunch."""
    import math
    out = {}
    for tag, p in routes.items():
        if len(p) < 2:
            continue
        L = sum(math.dist(p[i], p[i + 1]) for i in range(len(p) - 1))
        man = sum(abs(p[-1][k] - p[0][k]) for k in range(3)) or 1.0
        rise = max(q[2] for q in p) - max(p[0][2], p[-1][2])
        # Doubling back: moves across (x, y: over 3 mm, merged) that change sign. (Up and down
        # aren't counted: down to the floor and up again is how it should go round; how high it
        # climbs is the rise.)
        backs = 0
        for k in range(2):
            signs, acc = [], 0.0
            for i in range(len(p) - 1):
                acc += p[i + 1][k] - p[i][k]
                if abs(acc) > 3.0:
                    sg = 1 if acc > 0 else -1
                    if not signs or signs[-1] != sg:
                        signs.append(sg)
                    acc = 0.0
            backs += max(0, len(signs) - 2)
        # A loop: it comes back within 6 mm of where it was 40 mm (along it) before.
        arc = [0.0]
        for i in range(len(p) - 1):
            arc.append(arc[-1] + math.dist(p[i], p[i + 1]))
        loop = any(math.dist(p[i], p[j]) < 6.0 for i in range(len(p)) for j in range(i + 1, len(p)) if arc[j] - arc[i] > 40.0)
        out[tag] = {"len": round(L), "detour": round(L / man, 2), "rise": round(rise, 1), "backs": backs, "loop": loop}
    # Bunched: the share of each route within 10 mm of another one's.
    tags = list(out)
    if len(tags) > 1:
        for t in tags:
            pts = routes[t]
            near = sum(1 for q in pts if any(min(math.dist(q, r) for r in routes[u]) < 10.0 for u in tags if u != t))
            out[t]["together"] = round(near / len(pts), 2)
    # Each route's ends: the straight out of the end and how far the route goes on out past it
    # in its first 80 mm (from the route as logged: corners to the millimeter).
    def ends_of(p):
        out_ = {}
        for name, q in (("a", p), ("b", p[::-1])):
            if len(q) < 3:
                continue
            o = [q[1][k] - q[0][k] for k in range(3)]
            n = math.sqrt(sum(x * x for x in o)) or 1.0
            o = [x / n for x in o]
            # The straight: as far as the points stay on the line out of the end.
            st = 0.0
            for r in q[1:]:
                d = [r[k] - q[0][k] for k in range(3)]
                along = sum(d[k] * o[k] for k in range(3))
                off = math.sqrt(max(0.0, sum(x * x for x in d) - along * along))
                if off > 0.6:
                    break
                st = along
            # How far out past the end it goes in its first 80 mm, and how far it comes back from
            # there (a turn round over its terminal, rather than coming down to it from above).
            acc, over, back = 0.0, 0.0, 0.0
            for i in range(len(q) - 1):
                acc += math.dist(q[i], q[i + 1])
                h = sum((q[i + 1][k] - q[0][k]) * o[k] for k in range(3))
                over = max(over, h)
                back = max(back, over - h)
                if acc > 80.0:
                    break
            out_[name] = {"straight": st, "over": over, "back": back}
        return out_
    geo = {t: ends_of(p) for t, p in routes.items() if len(p) > 2}
    for t, m in out.items():
        d = (dress or {}).get(t, {})
        m["ends"] = {e: dict(geo.get(t, {}).get(e) or {}, **(d.get(e) or {})) or None for e in "ab"}
        m["support"] = d.get("support")
    # A bunch: every wire into the same row of terminals with the same bends (the same straight
    # out of its terminal and the same height over it).
    if bunched and len(out) > 1:
        for e in "ab":
            vals = [geo[t][e] for t in out if e in geo.get(t, {})]
            if len(vals) > 1:
                for key in ("straight", "over"):
                    spread = max(v[key] for v in vals) - min(v[key] for v in vals)
                    if spread > 2.0:
                        for t in out:
                            out[t].setdefault("uneven", []).append(f"{e} {key} varies {spread:.1f} mm")
    for t, m in out.items():
        bad = []
        R = (bends or {}).get(t, 0.0)
        for e, v in (m.get("ends") or {}).items():
            # Turned round over its terminal no further out than its straight (about 6 mm at
            # most) and a bend. (Coming down to it from above, over a part, isn't turning round.)
            if v and v.get("back", 0.0) > R and v.get("over", 0.0) > 6.0 + R + 1.5 and v.get("over", 0.0) > want.get("over", 0.0):
                bad.append(f"sticks out {v['over']:.0f} mm at {e}")
        sup = m.get("support")
        if sup and sup["air"] > want.get("air", 50.0):
            bad.append(f"dangles {sup['air']:.0f} mm")
        bad += m.get("uneven", [])
        # (A thick cable needs room to turn: two bends and a little over what it can't pass.)
        if m["rise"] > max(want.get("rise", 20.0), 2.5 * (bends or {}).get(t, 0.0) + 5.0):
            bad.append("high")
        if m["loop"]:
            bad.append("loop")
        if m["backs"] > want.get("backs", 0):
            bad.append("doubles back")
        if m["detour"] > want.get("detour", 1.6):
            bad.append("far round")
        if "together" in m and m["together"] < want.get("together", 0.6):
            bad.append("not together")
        m["bad"] = bad + m.get("bad", [])
    return out


with cf.ThreadPoolExecutor(a.jobs) as ex:
    rows = list(ex.map(case, cases))
json.dump(rows, open(os.path.join(a.out, "summary.json"), "w"), indent=1)
for r in rows:
    print(f"{r['name']:<28} {'ok ' if r['ok'] else 'FAIL'} {r['planner']:<8} {str(r['length'] or ''):>9} mm  bend {r['bend']:<14} {r['secs']:>4}s {r['error']} {json.dumps(r['notes'])[:200] if r['notes'] else ''}")
print("rules (len mm, detour = length / square distance, rise mm above the higher end, doubling back, loop, together, a:/b: straight/out past the face mm, held = share on a surface, air = longest unsupported mm):")
for r in rows:
    for t, m in r["rules"].items():
        print(f"  {r['name']:<28} {t:<9} len {m['len']:>4} detour {m['detour']:<5} rise {m['rise']:>6} backs {m['backs']} loop {'Y' if m['loop'] else '-'}"
              + (f" together {m['together']}" if 'together' in m else "")
              + "".join(f" {e}:{v['straight']:.0f}/{v['over']:.0f}" for e, v in (m.get('ends') or {}).items() if v)
              + (f" held {m['support']['share']:.2f} air {m['support']['air']:.0f}" if m.get('support') else "")
              + (f"   BREAKS: {', '.join(m['bad'])}" if m['bad'] else ""))
print("built as asked (type, gauge, colors, jacket, terminations):")
for r in rows:
    for x in r["checks"]:
        print(f"  {r['name']:<28} WRONG: {x}")
wrong = sum(1 for r in rows if r["checks"])
broken = sum(1 for r in rows for m in r["rules"].values() if m["bad"])
print(f"{sum(r['ok'] for r in rows)}/{len(rows)} made, {wrong} not as asked, {sum(r['planner'] == 'grid' for r in rows)} on the grid, {broken} routes break a rule")
