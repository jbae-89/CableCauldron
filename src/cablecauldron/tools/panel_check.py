"""Make a cable, then change each setting from the Cables panel (as SolidCraft sends it), Apply,
and check the cable took it. Runs on the real engine (headless).

    python3 tools/panel_check.py [--pkg PACKAGE_DIR]
"""
import json, os, subprocess, sys, tempfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
pkg = sys.argv[sys.argv.index("--pkg") + 1] if "--pkg" in sys.argv else os.path.join(root, "cablecauldron")
cli = os.environ.get("SOLIDCRAFT_CLI", "solidcraft-cli")
env = dict(os.environ, XDG_DATA_HOME=os.environ.get("CC_DATA", os.path.join(root, ".hosttest-data")))

# (field, value as the panel sends it, where the cable's record shows it, what it should be)
CHECKS = [
    ("colors", {"text": "iec"}, "spec.scheme", "iec"),
    ("colors", {"text": "DC"}, "spec.scheme", "dc"),
    ("awg", {"text": "20"}, "spec.awg", "20"),
    ("jacket_color", {"text": "blue"}, "spec.jacket_color", "#2f63c4"),
    ("jacket_color", {"text": "#123456"}, "spec.jacket_color", "#123456"),
    ("strip_a_jacket", {"text": "12"}, "strip.lengths.a_jacket", 12.0),
    ("strip_b_jacket", {"text": "15"}, "strip.lengths.b_jacket", 15.0),
    ("strip_b_insulation", {"text": "4"}, "strip.lengths.b_insulation", 4.0),
    ("lead_a", {"text": "20"}, "spec.leads.0", 20.0),
    ("min_bend", {"text": "3"}, "spec.min_bend", 3.0),
    ("jacket", {"flag": False}, "spec.jacket", False),
    ("cable_type", {"text": "2"}, "spec.cable_type.Conductors", 2),
    ("flat", {"flag": True}, "spec.shape", "flat"),
    ("insulation_diameter", {"text": "1.6"}, "spec.insulation_wall", None),
]


def get(d, path):
    for k in path.split("."):
        d = d[int(k)] if isinstance(d, list) else d.get(k) if isinstance(d, dict) else None
    return d


def run(steps):
    with tempfile.TemporaryDirectory() as t:
        sp, op = os.path.join(t, "s.json"), os.path.join(t, "o.json")
        json.dump(steps, open(sp, "w"))
        subprocess.run([cli, "run", sp, "--results", "--quiet", "--json-out", op, "--allow-errors"], capture_output=True, text=True, env=env)
        return json.load(open(op))


approval = run([{"command": "plugin.inspect", "params": {"path": pkg}}])[0]["approval"]
pr = lambda entry, params=None, ev=None: {"command": "plugin.run", "params": dict({"path": pkg, "approval": approval, "entry": entry, "params": params or {}}, **({"ui_event": ev} if ev else {}))}
ev = lambda path, value=None, row=None, kind="change": {"panel": "cables", "event": kind, "path": path, "row": row, "value": value}
# Two cables: the one edited isn't the last in the timeline (as in a real design).
steps = [pr("insert", {"cable_type": "c3", "awg": "18", "length": 120}), pr("insert", {"cable_type": "c1", "awg": "20", "length": 60}),
         pr("panel", {}, ev("/cables", None, "Cable 1", "select"))]
marks = []
for field, value, where, want in CHECKS:
    # A setting with choices: clicked in the Settings table, then its option (as the app sends them).
    change = [pr("panel", {}, ev(f"/edit/{field}", value))]
    steps += change + [pr("apply"), {"command": "storage.get", "params": {"plugin": "cablecauldron"}}]
    marks.append((len(steps) - 1, field, where, want))
out = run(steps)
res = out["results"] if isinstance(out, dict) else out
err = out.get("error") if isinstance(out, dict) else None
bad = 0
prev = None
for idx, field, where, want in marks:
    if idx >= len(res):
        print(f"FAIL {field}: not reached ({err})")
        bad += 1
        continue
    rec = next(c for c in res[idx]["document"]["cables"] if c["tag"] == "Cable 1")
    got = get(rec, where)
    ok = got == want if want is not None else got != get(prev, where) if prev else True
    print(("ok  " if ok else "FAIL") + f" {field}: {where} = {got!r}" + ("" if ok else f" (wanted {want!r})"))
    bad += not ok
    prev = rec
if err:
    print("stopped:", json.dumps(err)[:400])
sys.exit(1 if bad or err else 0)
