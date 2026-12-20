#!/usr/bin/env python3
"""Make the route test set for the pdu chassis: every pair of ends the set knows, each with a
different mix of the settings a user can pick (cable type, gauge, colors, jacket color, flat or
round, twist, bend, terminations at each end, a face to run along), so that every choice is made
somewhere and the common ones in several places; and the bunch cases, in single wires and in
jacketed pairs. Each case says what it expects to be built (see route_matrix.py's checks).

    python3 tools/gen_cases.py [tools/routes-v2-pair.json] > tools/routes-v2-full.json

The ends come from the first file's cases (picks on the design's faces, as SolidCraft takes them).
"""
import copy, itertools, json, sys

src = json.load(open(sys.argv[1] if len(sys.argv) > 1 else "tools/routes-v2-pair.json"))
singles = [c for c in src["cases"] if "then" not in c and not c["name"].startswith(("spade-", "jumper-"))]
spades = [c for c in src["cases"] if c["name"].startswith(("spade-", "jumper-"))]
bunches = [c for c in src["cases"] if "then" in c]

# What a user can pick, each list cycled at its own pace so the mixes differ case to case.
TYPES = ["p1", "c1", "c2", "c3", "p2", "c4", "c5"]
AWGS = ["22", "18", "14", "24", "12", "20", "16"]
SCHEMES = ["nec", "tia568", "iec", "dc"]
JACKETS = ["scheme", "red", "black", "white", "blue", "gray"]
ENDS = [("none", "none"), ("solder", "crimp"), ("crimp", "crimp"), ("solder", "solder"), ("crimp", "none"), ("none", "solder")]


def is_tn(pick):
    return pick.get("body", "").startswith("tn.")


cases = []
n = 0
for rep in range(2):
    for c in singles:
        k = n
        n += 1
        t = TYPES[k % len(TYPES)]
        params = {
            "cable_type": t,
            "awg": AWGS[(k // 2) % len(AWGS)] if t not in ("c1",) or rep == 0 else "18",
            "colors": SCHEMES[(k // 3) % len(SCHEMES)],
            "jacket_color": JACKETS[(k // 5) % len(JACKETS)],
        }
        ea, eb = ENDS[(k + rep) % len(ENDS)]
        for e, style in (("a", ea), ("b", eb)):
            params[f"{e}_terminate"] = style != "none"
            if style != "none":
                params[f"{e}_style"] = style
        # Flat cables (two conductors or more, unpaired); twisted pairs; a wider bend; a bare
        # single wire; strips and straight leads set by hand on an end left unterminated.
        if t in ("c2", "c3", "c4", "c5") and k % 3 == 0:
            params["layout"] = "flat"
        if t.startswith("p") and k % 2 == 0:
            params["twist"] = True
        if k % 4 == 1:
            params["min_bend"] = 4
        if t == "c1" and k % 2 == 1:
            params["jacket"] = True
        if ea == "none" and k % 2 == 0:
            params.update({"strip_a_jacket": 12, "strip_a_insulation": 5, "lead_a": 20})
        cases.append({"name": f"{c['name']}-{t}-{params['awg']}-{ea[:2]}{eb[:2]}", "a": c["a"], "b": c["b"], "params": params, "rules": c.get("rules", {})})

# Run along a face picked (the chassis floor), from blocks to the supply and between blocks.
FLOOR = {"type": "face", "body": "chassis_bottom", "point": [10.0, 55.0, 3.0]}
for c in singles:
    if c["name"] in ("R-block-to-R-tn", "P-block-to-Y-block", "W-socket-to-Y-tn"):
        for t in ("c1", "p1"):
            cases.append({"name": f"{c['name']}-{t}-along-floor", "a": c["a"], "b": c["b"], "params": {"cable_type": t, "awg": "18" if t == "c1" else "22", "waypoints": [FLOOR], "a_terminate": True, "a_style": "crimp", "b_terminate": True, "b_style": "crimp"}, "rules": dict(c.get("rules", {}), rise=40.0)})

# Spade lugs on the supply's screws, in single wires and jacketed cables.
for i, c in enumerate(spades):
    for t, awg in (("c1", "18"), ("p1", "22") if i % 2 == 0 else ("c2", "16")):
        p = copy.deepcopy(c.get("params", {}))
        p.update({"cable_type": t, "awg": c.get("params", {}).get("awg", awg), "a_terminate": True, "b_terminate": True})
        cases.append({"name": f"{c['name']}-{t}", "a": c["a"], "b": c["b"], "params": p, "rules": c.get("rules", {})})

# Bunch: the set's own (single 18 AWG wires) and the same in jacketed 22 AWG pairs.
for c in bunches:
    # (Every wire of a bunch the same: single 18 AWG wires, crimped, as the set's own were.)
    c1 = copy.deepcopy(c)
    c1.setdefault("params", {}).update({"cable_type": "c1", "awg": "18", "a_terminate": True, "b_terminate": True})
    for step in c1["then"]:
        if step[0] == "insert":
            step[1].update({"cable_type": "c1", "awg": "18"})
    cases.append(c1)
    c2 = copy.deepcopy(c)
    c2["name"] = c["name"] + "-pairs"
    c2.setdefault("params", {}).update({"cable_type": "p1", "awg": "22", "a_terminate": True, "b_terminate": True})
    for step in c2["then"]:
        if step[0] == "insert":
            step[1].update({"cable_type": "p1", "awg": "22"})
    cases.append(c2)

# Dress: the same sets bunched, then dressed (each set another style, so every one is made).
STYLES = ["jacket", "ties", "tape", "thread", "sleeve"]
for k, c in enumerate([x for x in cases if "then" in x and any(st[0] == "bunch" for st in x["then"])]):
    c3 = copy.deepcopy(c)
    style = STYLES[k % len(STYLES)]
    c3["name"] = c["name"] + "-" + style
    c3["then"] = c3["then"] + [["dress", dict(st[1], style=style)] for st in c3["then"] if st[0] == "bunch"]
    cases.append(c3)

out = {"defaults": {"cable_type": "p1", "awg": "22", "a_terminate": False, "b_terminate": False}, "cases": cases}
json.dump(out, sys.stdout, indent=1)
print(f"{len(cases)} cases", file=sys.stderr)
