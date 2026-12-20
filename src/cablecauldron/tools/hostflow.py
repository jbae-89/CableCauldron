"""Run a flow of CableCauldron entries and SolidCraft commands on the real (headless) engine.

    python3 tools/hostflow.py FLOW.json [--in DESIGN.sc] [--save OUT.sc] [--pkg PACKAGE_DIR]

FLOW is a list of steps run in one session, each either a SolidCraft command
{"command": ..., "params": ...} or a plugin call [entry, params] / [entry, params, ui_event]
(ui_event as SolidCraft sends a panel event: {"panel", "event", "path", "row", "value"}).
Prints each step's reply. Plugin user storage (last cable, panel state) is kept in
.hosttest-data, not in your own SolidCraft data. SOLIDCRAFT_CLI picks the solidcraft-cli.
"""
import argparse, json, os, subprocess, sys, tempfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ap = argparse.ArgumentParser()
ap.add_argument("flow"); ap.add_argument("--in", dest="src"); ap.add_argument("--save")
ap.add_argument("--pkg", default=os.path.join(root, "cablecauldron"))
ap.add_argument("--width", type=int, default=600)
a = ap.parse_args()
cli = os.environ.get("SOLIDCRAFT_CLI", "solidcraft-cli")
env = dict(os.environ, XDG_DATA_HOME=os.environ.get("CC_DATA", os.path.join(root, ".hosttest-data")))
pkg = os.path.abspath(a.pkg)


def run(steps, src=None, save=None):
    with tempfile.TemporaryDirectory() as d:
        sp, op = os.path.join(d, "s.json"), os.path.join(d, "o.json")
        json.dump(steps, open(sp, "w"))
        cmd = [cli, "run", sp, "--results", "--quiet", "--timings", "--json-out", op, "--allow-errors"]
        cmd += ["--in", src] if src else []
        cmd += ["--save", save] if save else []
        r = subprocess.run(cmd, capture_output=True, text=True, env=env)
        out = json.load(open(op)) if os.path.exists(op) and os.path.getsize(op) else None
        return out, r.stderr.strip()


inspected = run([{"command": "plugin.inspect", "params": {"path": pkg}}])[0]
approval = (inspected["results"] if isinstance(inspected, dict) else inspected)[0]["approval"]
steps = []
for s in json.load(open(a.flow)):
    if isinstance(s, list):
        p = {"path": pkg, "approval": approval, "entry": s[0], "params": s[1] if len(s) > 1 else {}}
        if len(s) > 2:
            p["ui_event"] = s[2]
        steps.append({"command": "plugin.run", "params": p})
    else:
        steps.append(s)
out, err = run(steps, a.src, a.save)
if os.environ.get("SOLIDCRAFT_PROFILE") and err:
    print(err)
if isinstance(out, dict):
    if out.get("error"):
        print("FAILED:", json.dumps(out["error"])[:2000])
    times = {t["index"]: t["ms"] for t in out.get("timings", [])}
    out = out.get("results", [])
else:
    times = {}
for i, r in enumerate(out or []):
    if isinstance(r, dict):
        # Plugin log lines that aren't the command trace (TRACE=1: those too).
        for m in r.get("messages", []):
            if os.environ.get("TRACE") or not m.get("message", "").startswith("run "):
                print("   log:", m.get("message", "")[:300])
        r = {k: v for k, v in r.items() if k != "messages"}
    ms = f"[{times[i] / 1000:.1f} s] " if i in times else ""
    print(i, ms + json.dumps(r)[: a.width])
sys.exit(1 if err else 0)
