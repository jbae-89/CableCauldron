#!/usr/bin/env python3
"""Writes cablecauldron/plugin.json from cablecauldron-src/data/awg.json, so the dialog's per-gauge defaults
and the plugin's own (src/catalog.rs) come from one table. Run after changing either:

    python3 tools/gen_manifest.py
"""
import json
import os
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
awg = json.loads((ROOT / "cablecauldron-src/data/awg.json").read_text())
sizes = awg["sizes"]
stranded = awg["stranded_scale"]
VERSION = "0.34.0"
DEFAULT_AWG = "22"

TYPES = [("c1", "1 conductor"), ("c2", "2 conductor"), ("c3", "3 conductor"), ("c4", "4 conductor"), ("c5", "5 conductor"),
         ("p1", "1 pair"), ("p2", "2 pair"), ("p3", "3 pair"), ("p4", "4 pair")]
PAIRS = [t for t, _ in TYPES if t.startswith("p")]
FLAT_OK = ["c2", "c3", "c4", "c5", "p2", "p3", "p4"]
SCHEMES = [("tia568", "TIA-568 data pairs", "Blue, orange, green, brown pairs with white partners; blue jacket"),
           ("nec", "US AC (NEC)", "Black, white, red, blue; green ground; NM-B jacket color by gauge"),
           ("iec", "IEC / EU", "Brown, black, gray, blue; green-yellow ground; black jacket"),
           ("dc", "DC / low voltage", "Red positive, black negative, then white, green, yellow; black jacket")]


def size(a):
    return next(s for s in sizes if s["awg"] == a)


def eq(field, value):
    return {"field": field, "eq": value}


def by_awg(key, scale=1.0, also=None):
    """Conditional defaults: the table's value for each gauge."""
    rules = []
    for s in sizes:
        when = eq("awg", s["awg"])
        if also:
            when = {"all": [when, also]}
        rules.append({"when": when, "value": round(s[key] * scale, 3)})
    return rules


def number(title, default, unit="mm", minimum=0.0, maximum=None, description=None, **extra):
    p = {"type": "number", "title": title, "default": default, "minimum": minimum, "unit": unit}
    if maximum is not None:
        p["maximum"] = maximum
    if description:
        p["description"] = description
    p.update(extra)
    return p


awg_choice = {
    "type": "string", "title": "Gauge", "default": DEFAULT_AWG,
    "oneOf": [{"const": s["awg"], "title": f'{s["awg"]} AWG ({s["conductor"]:.2f} mm)'} for s in sizes],
}
scheme_choice = {"type": "string", "title": "Color scheme", "default": "nec",
                 "description": "One choice colors the jacket, each conductor's insulation and the copper.",
                 "oneOf": [{"const": k, "title": t, "description": d} for k, t, d in SCHEMES]}

jacket_on = eq("jacket", True)
# The color picker: a jacket's, or a single wire's own when it has none.
colorable = {"any": [jacket_on, eq("cable_type", "c1")]}
# Twist rows: round cables with more than one conductor (a single pair has no layout row).
twistable = {"any": [eq("cable_type", "p1"), {"all": [eq("layout", "round"), {"not": eq("cable_type", "c1")}]}]}
d0 = size(DEFAULT_AWG)


def strip_field(layer, end):
    return number(f"{layer}: stripped at end {end}", 0,
                  description=f"{layer} taken off the cable's end {end}, mm (0: none)")


# The jacket color picker: the scheme's own, common colors (src/catalog.rs COLORS, same
# order), or custom. Each has a swatch (tools/gen_icons.py draws them).
COLORS = [("black", "Black", "#1c1c1c"), ("white", "White", "#f2f2f2"), ("gray", "Gray", "#8c8c8c"),
          ("red", "Red", "#c62828"), ("orange", "Orange", "#ef7d1a"), ("yellow", "Yellow", "#f2c40f"),
          ("green", "Green", "#2e9a3c"), ("blue", "Blue", "#2f63c4"), ("purple", "Purple", "#7b3fb0"),
          ("brown", "Brown", "#6d4022"), ("pink", "Pink", "#e86aa0"), ("green-yellow", "Green-yellow", "#9cc43a"), ("tan", "Tan", "#c9a86b"),
          ("clear", "Clear / natural", "#e8e2cf")]
COLOR_CHOICES = [("scheme", "Scheme's color")] + [(k, t) for k, t, _ in COLORS] + [("custom", "Custom (#rrggbb below)")]
(ROOT / "tools/colors.json").write_text(json.dumps(COLORS) + "\n")

# The cable as one object, by layer: the cable, its conductors, their insulation, its jacket.
# Each layer's size is its outside diameter: from the gauge (the dialog hook fills them in and
# keeps them in step) unless Sizes is Custom. Strips are per layer and per end.
CABLE_FIELDS = {
    "cable_type": {"type": "string", "title": "Cable", "default": "p1",
                   "oneOf": [{"const": k, "title": t, "x-solidcraft-icon": f"icons/{k}.svg"} for k, t in TYPES]},
    "layout": {"type": "string", "title": "Layout", "default": "round",
               "x-solidcraft-visible-when": {"field": "cable_type", "in": FLAT_OK},
               "oneOf": [{"const": "round", "title": "Round"},
                         {"const": "flat", "title": "Flat", "x-solidcraft-when": {"field": "cable_type", "in": FLAT_OK}}]},
    "name": {"type": "string", "title": "Name", "default": "Cable", "maxLength": 60,
             "description": "Body names start with it: Cable 1 jacket, Cable 1 conductor 1…"},
    "colors": dict(scheme_choice, **{"x-solidcraft-defaults": [{"when": {"field": "cable_type", "in": PAIRS}, "value": "tia568"}]}),
    "sizes": {"type": "string", "title": "Sizes", "default": "gauge",
              "oneOf": [{"const": "gauge", "title": "From the gauge", "description": "Each layer's diameter from the gauge's table (shown below)"},
                        {"const": "custom", "title": "Custom", "description": "Type each layer's outside diameter"}]},
    "conductor": {"type": "string", "title": "Conductor", "default": "solid",
                  "oneOf": [{"const": "solid", "title": "Solid"},
                            {"const": "stranded", "title": "Stranded",
                             "description": "Stranded copper: the stranded size, drawn as one round conductor (or each strand: Draw each strand)"}]},
    "draw_strands": {"type": "boolean", "title": "Draw each strand", "default": False,
                     "description": "Seven strands, each its own body: realistic where stripped, but much slower to build",
                     "x-solidcraft-visible-when": eq("conductor", "stranded")},
    "awg": dict(awg_choice, title="Conductor: gauge"),
    "conductor_diameter": number("Conductor: diameter", round(d0["conductor"], 3), minimum=0.05, maximum=50,
                                 description="The bare copper (from the gauge unless Sizes is Custom)"),
    "insulation_diameter": number("Insulation: outside diameter", round(d0["conductor"] + 2 * d0["insulation"], 3), minimum=0.1, maximum=60,
                                  description="Each insulated conductor (from the gauge unless Sizes is Custom)"),
    "strip_a_insulation": strip_field("Insulation", "A"),
    "strip_b_insulation": strip_field("Insulation", "B"),
    "jacket": {"type": "boolean", "title": "Jacket", "default": True,
               "description": "An overall jacket round the insulated conductors",
               "x-solidcraft-defaults": [{"when": eq("cable_type", "c1"), "value": False}]},
    "jacket_diameter": number("Jacket: outside diameter", 0, minimum=0, maximum=200,
                              description="A flat cable: its thickness (from the gauge unless Sizes is Custom)",
                              **{"x-solidcraft-visible-when": jacket_on}),
    "jacket_color": {"type": "string", "title": "Color", "default": "scheme",
                     "description": "The jacket's color (a single wire with no jacket: its own): the scheme's, a common one, or Custom",
                     "oneOf": [{"const": k, "title": t, "x-solidcraft-swatch": f"icons/swatch-{k}.png"} for k, t in COLOR_CHOICES],
                     "x-solidcraft-visible-when": colorable},
    "jacket_color_hex": {"type": "string", "title": "Custom color", "default": "", "maxLength": 7,
                     "description": "#rrggbb",
                     "x-solidcraft-visible-when": {"all": [colorable, eq("jacket_color", "custom")]}},
    "strip_a_jacket": dict(strip_field("Jacket", "A"), **{"x-solidcraft-visible-when": jacket_on}),
    "strip_b_jacket": dict(strip_field("Jacket", "B"), **{"x-solidcraft-visible-when": jacket_on}),
    "lead_a": number("Straight lead at end A", 0, minimum=0, maximum=100000,
                     description="How far the cable runs straight out of end A before it may bend (fixed when you drag the route). 0: auto, the strip + 1 mm and at least 2x the cable's size; at least the stripped length"),
    "lead_b": number("Straight lead at end B", 0, minimum=0, maximum=100000,
                     description="How far the cable runs straight into end B. 0: auto"),
    "min_bend": number("Minimum bend", 2, unit="x size", minimum=0.6, maximum=50,
                       description="The tightest bend a planned route gets, as a multiple of the jacket's size (a flat cable's thickness)"),
    "twist": {"type": "boolean", "title": "Twist", "default": False,
              "description": "Twist the conductors along the path. Slow (about 20 s a pair, against 1-2 s untwisted) and hidden under a jacket except where it's stripped. SolidCraft's sweep twists at most 4 turns in all.",
              "x-solidcraft-visible-when": twistable},
    "lay_length": number("Lay length", d0["lay"], minimum=1, maximum=100000,
                         description="One full turn every this many mm",
                         **{"x-solidcraft-visible-when": eq("twist", True), "x-solidcraft-defaults": by_awg("lay")}),
    "roll": number("Roll", 0, unit="deg", minimum=-360, maximum=360,
                   description="Turns the cable about its path: which way a flat cable lies",
                   **{"x-solidcraft-visible-when": eq("layout", "flat")}),
}

# SolidCraft 0.50 dialog sections: the cable, then each layer, then its shape. Under a layer's
# heading its fields drop the layer's name.
# Stranded conductors aren't offered for now: solid copper only (the code still reads them).
for key in ("conductor", "draw_strands"):
    CABLE_FIELDS.pop(key)
for key, heading in {"cable_type": "Cable", "awg": "Conductor", "insulation_diameter": "Insulation",
                     "jacket": "Jacket", "lead_a": "Ends", "min_bend": "Shape"}.items():
    CABLE_FIELDS[key]["x-solidcraft-section"] = heading
for key, title in {"awg": "Gauge", "conductor_diameter": "Diameter", "insulation_diameter": "Outside diameter",
                   "strip_a_insulation": "Stripped at end A", "strip_b_insulation": "Stripped at end B",
                   "jacket": "Jacket", "jacket_diameter": "Outside diameter", "jacket_color": "Color",
                   "jacket_color_hex": "Custom color", "strip_a_jacket": "Stripped at end A",
                   "strip_b_jacket": "Stripped at end B",
                   "lead_a": "Straight lead at end A", "lead_b": "Straight lead at end B"}.items():
    CABLE_FIELDS[key]["title"] = title

route = {
    "name": "route",
    "effect": "edit",
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/route.svg",
        "x-solidcraft-field-order": "declared",
        "required": ["path"],
        "properties": {
            "path": {"type": "array", "title": "Path",
                     "description": "Sketch curves (2D or 3D) or the edges of one body, in any order. End A is the free end of the first end piece you pick.",
                     "minItems": 1, "maxItems": 1000,
                     "x-solidcraft-selection": {"version": 1, "accept": ["sketch_curve", "edge"]}},
            "follow": {"type": "boolean", "title": "Follow connected curves", "default": True,
                       "description": "Carry on past the picked curves along the sketch's connected curves, up to a branch or a free end"},
            "reverse": {"type": "boolean", "title": "Swap ends A and B", "default": False,
                        "description": "Run the cable from the other end (strip lengths follow the ends)"},
            "component": {"type": "boolean", "title": "Own component", "default": True,
                          "description": "Put the cable (its route, layers, strips and breakouts) in a component of its own, named after it"},
            **CABLE_FIELDS,
        },
    },
}

WAYPOINTS = {"type": "array", "title": "Run along",
             "description": "Where the cable runs: a flat face (a floor, wall or plate) it keeps to; an edge it goes over, a hole it goes through, a point it passes",
             "maxItems": 20,
             "x-solidcraft-selection": {"version": 1, "accept": ["sketch_point", "sketch_curve", "edge", "face"]}}

# How a conductor is terminated at its contact (Terminate, and Insert Wire's ends).
TERMINATION = {"type": "string", "title": "Termination", "default": "solder",
               "oneOf": [{"const": "spade", "title": "Spade lug",
                          "description": "A fork lug crimped on, lying flat on the face, its fork round the point picked (a hole's center: the stud)"},
                         {"const": "solder", "title": "Solder",
                          "description": "Bent square into the contact, through it and out of the far side, with a solder joint"},
                         {"const": "crimp", "title": "Crimp ferrule",
                          "description": "A bootlace ferrule crimped on, square to the face (pushed into a hole picked by its edge, as a terminal block's clamp)"}]}
# Finishing an end where it is (Insert Wire, Terminate): on the face the end was picked on.
FINISH = {"type": "string", "title": "Termination", "default": "solder",
          "oneOf": [{"const": "solder", "title": "Solder", "description": "Each conductor's bare end soldered to the face"},
                    {"const": "crimp", "title": "Crimp ferrule", "description": "A bootlace ferrule crimped on each conductor's bare end, standing on the face"},
                    {"const": "spade", "title": "Spade lug", "description": "A fork lug lying flat on the face, its fork round the point picked; the wire comes in from the side with the most room"}]}
TYPE_COUNT = {"c1": 1, "c2": 2, "c3": 3, "c4": 4, "c5": 5, "p1": 2, "p2": 4, "p3": 6, "p4": 8}


def end_terminations(end):
    """Insert Wire's fields for finishing one end where it's picked (under Ends)."""
    on = eq(f"{end}_terminate", True)
    return {
        f"{end}_terminate": {"type": "boolean", "title": f"Terminate end {end.upper()}", "default": False,
                             "description": f"Finish end {end.upper()} where it's picked under Ends: stripped, each conductor soldered or in a ferrule"},
        f"{end}_style": dict(FINISH, title=f"End {end.upper()}: termination", **{"x-solidcraft-visible-when": on}),
    }


insert = {
    "name": "insert",
    "effect": "edit",
    "dialog_hook": True,
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/insert.svg",
        "x-solidcraft-field-order": "declared",
        "properties": {
            "ends": {"type": "array", "title": "Ends",
                     "description": "Its two ends: faces (leaves square to them), hole or pin edges, sketch points. A multi-core cable broken out: one end, then a terminal per conductor (or one per conductor at both ends). None: 50 mm from the origin.",
                     "maxItems": 16,
                     "x-solidcraft-selection": {"version": 1, "accept": ["sketch_point", "sketch_curve", "edge", "face"]}},
            "waypoints": WAYPOINTS,
            "length": number("Length", 50, minimum=1, maximum=100000, description="With no ends picked: how long the wire is (shown only then)"),
            "component": {"type": "boolean", "title": "Own component", "default": True,
                          "description": "Put the cable (its route, layers, strips and breakouts) in a component of its own, named after it"},
            **CABLE_FIELDS,
            **end_terminations("a"),
            **end_terminations("b"),
        },
    },
}

breakout = {
    "name": "breakout",
    "effect": "edit",
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/breakout.svg",
        "x-solidcraft-field-order": "declared",
        "required": ["cable"],
        "properties": dict(
            {
                "cable": {"type": "array", "title": "Cable", "description": "Any body of the cable",
                          "minItems": 1, "maxItems": 1, "x-solidcraft-selection": {"version": 1, "accept": ["body"]}},
                "end": {"type": "string", "title": "End", "default": "b",
                        "oneOf": [{"const": "a", "title": "End A (where the route starts)"}, {"const": "b", "title": "End B (where it ends)"}]},
                "jacket": number("Jacket stripped back", 30, description="The conductors leave the jacket here"),
                "insulation": number("Bare copper", 6, description="Insulation stripped at each conductor's terminal"),
            },
            **{f"conductor_{k}": {"type": "array", "title": f"Conductor {k} to",
                                  "description": "Its terminal: a face, a hole or pin edge, a sketch point. Empty: it carries on along the main route.",
                                  "maxItems": 1, "x-solidcraft-selection": {"version": 1, "accept": ["sketch_point", "sketch_curve", "edge", "face"]}}
               for k in range(1, 9)},
        ),
    },
}

terminate = {
    "name": "terminate",
    "effect": "edit",
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/terminate.svg",
        "x-solidcraft-field-order": "declared",
        "properties": {
            "cable": {"type": "array", "title": "Cable", "description": "Empty: the cable selected, the one clicked in the Cables panel, or the only one",
                      "maxItems": 1, "x-solidcraft-selection": {"version": 1, "accept": ["body"]}},
            "end": {"type": "string", "title": "End", "default": "both",
                    "oneOf": [{"const": "both", "title": "Both ends"}, {"const": "a", "title": "End A (where the route starts)"}, {"const": "b", "title": "End B (where it ends)"}]},
            "style": FINISH,
        },
    },
}

# Dress: the last step (Insert, Bunch, then Dress): what holds the wires together where two or
# more run side by side.
DRESS_STYLES = [("jacket", "Jacket: one outer jacket", "Over the run they all share: they become one cable there, each wire keeping its own insulation"),
                ("thread", "Threading: twine wrapped round", "Twine wound round wherever two or more run together; each leaves when it diverges"),
                ("tape", "Tape: 1/2 in electrical tape", "A band of tape about every Spacing, wherever two or more run together"),
                ("ties", "Ties: cable ties", "A cable tie about every Spacing, wherever two or more run together"),
                ("sleeve", "Sleeve: spiral wrap", "Helical cable wrap wherever two or more run together")]
dress_entry = {
    "name": "dress",
    "effect": "edit",
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/route.svg",
        "x-solidcraft-field-order": "declared",
        "required": ["cables"],
        "properties": {
            "cables": {"type": "array", "title": "Wires", "description": "The wires to dress (bunch them first): pick any of their bodies, or drag a box round them",
                       "minItems": 2, "maxItems": 100, "x-solidcraft-selection": {"version": 1, "accept": ["body"]}},
            "style": {"type": "string", "title": "Dress with", "default": "ties",
                      "oneOf": [{"const": k, "title": t, "description": d} for k, t, d in DRESS_STYLES]},
            "color": {"type": "string", "title": "Color", "default": "default",
                      "description": "The usual color for it (black jacket, tape and wrap; natural ties; tan twine), or another",
                      "oneOf": [{"const": "default", "title": "Usual", "x-solidcraft-swatch": "icons/swatch-scheme.png"}]
                               + [{"const": k, "title": t, "x-solidcraft-swatch": f"icons/swatch-{k}.png"} for k, t, _ in COLORS]},
            "spacing": {"type": "number", "title": "Spacing", "default": 50, "minimum": 10, "maximum": 500,
                        "unit": "mm",
                        "description": "From one band of tape or tie to the next (mm)",
                        "x-solidcraft-visible-when": {"any": [eq("style", "tape"), eq("style", "ties")]}},
        },
    },
}

bunch_entry = {
    "name": "bunch",
    "effect": "edit",
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/route.svg",
        "x-solidcraft-field-order": "declared",
        "required": ["cables"],
        "properties": {
            "cables": {"type": "array", "title": "Cables", "description": "The cables to dress into one run: down off their terminals to the surface, side by side in their terminals' order, each into its terminal with the same bends (pick any of their bodies, or drag a box round them)",
                       "minItems": 2, "maxItems": 100, "x-solidcraft-selection": {"version": 1, "accept": ["body"]}},
        },
    },
}

# The cable's own dialog: one object, every property. The hook fills it in from the cable picked
# (or the Cables panel opens it filled in).
def END_FINISH_CHOICE(end):
    return {"type": "string", "title": f"End {end}", "default": "none",
            "description": f"How end {end} is finished on the face it was picked on",
            "oneOf": [{"const": "none", "title": "Not terminated"}, {"const": "solder", "title": "Solder"},
                      {"const": "crimp", "title": "Crimp ferrule"}, {"const": "spade", "title": "Spade lug"}]}


cable = {
    "name": "cable",
    "effect": "edit",
    "dialog_hook": True,
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/cable.svg",
        "x-solidcraft-field-order": "declared",
        "required": ["cable"],
        "properties": {
            "cable": {"type": "array", "title": "Cable", "description": "Any body of the cable: its settings load into this dialog",
                      "minItems": 1, "maxItems": 1, "x-solidcraft-selection": {"version": 1, "accept": ["body"]}},
            "editing": {"type": "string", "title": "Editing", "default": "", "maxLength": 80,
                        "description": "The cable these settings were loaded from (filled in when you pick it)"},
            "end_a": END_FINISH_CHOICE("A"),
            "end_b": END_FINISH_CHOICE("B"),
            "length": number("Length", 0, minimum=0, maximum=1000000, description="End to end, from its route (shown only)"),
            **{k: v for k, v in CABLE_FIELDS.items() if k != "name"},
            "waypoints": dict(WAYPOINTS, title="Run along", description="New places for it to lie on, in order (they replace its old ones; plans the route again). Empty: keep its own."),
            "replan": {"type": "boolean", "title": "Plan again", "default": False,
                       "description": "Plan it again between its ends and places (drops hand edits). Off: a changed cable follows its route sketch as it is now"},
            "clear_waypoints": {"type": "boolean", "title": "Clear its places", "default": False,
                                "description": "Plan it again straight between its ends"},
        },
    },
}

# The docked Cables panel: its actions (a row clicked, a form field changed, Refresh) and its
# ribbon button all run this one entry.
panel_entry = {"name": "panel", "effect": "edit", "input_schema": {"type": "object", "properties": {}}}
# Its Apply and Discard buttons: changes in its form are noted, then applied together.
apply_entry = {"name": "apply", "effect": "edit", "input_schema": {"type": "object", "properties": {}}}
# Its Edit... button: opens the Cable dialog (whose dropdowns work: the panel's don't send) on
# the panel's cable.
edit_button_entry = {"name": "edit-cable", "effect": "edit", "input_schema": {"type": "object", "properties": {}}}
discard_entry = {"name": "discard", "effect": "edit", "input_schema": {"type": "object", "properties": {}}}

# The scheme names as the plugin shows them (src/colors.rs Scheme::title).


# Numbers are typed (text fields): a dragged number field sends a change every frame, more runs
# than SolidCraft queues ("Reading or updating a plugin package..."). See object::NUMBER_FIELDS.
def form_field(key, label, kind, choices=()):
    return {"key": key, "label": label, "kind": kind, "choices": list(choices), "on_change": "panel"}


# The Cables panel: Apply / Discard / Refresh, the clicked cable and what's noted for it, then
# tabs: the list, and the cable's properties a few at a time (SolidCraft's panel forms don't
# scroll, so each page is short).
def edit_form(*fields):
    return {"widget": {"form": {"bind": "/edit", "fields": list(fields)}}}


PANEL = {"ui_version": 1, "panels": [{
    "id": "cables", "title": "Cables", "zones": ["right", "left", "bottom"],
    "layout": {"root": 0, "nodes": [
        # 0
        {"widget": {"group": [1, 2, 3, 4]}},
        # 1: Edit... opens the Cable dialog on the cable (its dropdowns work; a panel's don't)
        {"widget": {"toolbar": [{"label": "Edit...", "icon": None, "entry": "edit-cable"},
                                {"label": "Refresh", "icon": None, "entry": "panel"}]}},
        # 2: which cable, its length, a note (why a click wasn't taken)
        edit_form(
            {"key": "cable", "label": "Cable", "kind": "text", "choices": [], "on_change": None},
            {"key": "length", "label": "Length", "kind": "length", "choices": [], "on_change": None},
            {"key": "pending", "label": "Note", "kind": "text", "choices": [], "on_change": None},
        ),
        # 3: the list. Its first column is blank: a row takes a click there (SolidCraft 0.51's
        # cell text takes a click on itself). A double click opens Edit...
        {"widget": {"table": {"bind": "/cables", "row_id": "id", "columns": [
            {"key": "pick", "label": "Pick", "unit": None},
            {"key": "name", "label": "Cable", "unit": None},
            {"key": "type", "label": "Type", "unit": None},
            {"key": "gauge", "label": "Gauge", "unit": None},
            {"key": "length", "label": "Length", "unit": "length"},
            {"key": "ends", "label": "Ends", "unit": None}],
            "select": "single", "on_select": "panel", "on_edit": "edit-cable"}}},
        # 4
        {"widget": {"text": "Pick a cable (click its row in the Pick column, or select it in the model), then Edit... to change it."}},
    ]},
}], "workspaces": []}

samples = {
    "name": "samples",
    "effect": "edit",
    "job": True,
    "input_schema": {
        "type": "object",
        "x-solidcraft-icon": "icons/cablecauldron.svg",
        "x-solidcraft-field-order": "declared",
        "properties": {
            "colors": {"type": "string", "title": "Color scheme", "default": "auto",
                       "oneOf": [{"const": "auto", "title": "Each type's usual (TIA-568 pairs, NEC conductors)"}]
                       + [{"const": k, "title": t} for k, t, _ in SCHEMES]},
            "awg": dict(awg_choice, default="20"),
            "length": number("Length", 80, minimum=20, maximum=2000),
            "strip": {"type": "boolean", "title": "Strip end A", "default": True},
        },
    },
}

# Dialog sections (SolidCraft 0.50), foldable, for the long dialogs.
def section(entry, key, heading):
    entry["input_schema"]["properties"][key]["x-solidcraft-section"] = heading


for e in (insert, cable, route):
    e["input_schema"]["x-solidcraft-sections"] = "collapsible"
# The dialogs in the order a cable is made: what it is, where it goes, how each end finishes,
# then everything with a sensible default under Details. Fields keep their names (scripts and
# the panel use them); only their order, headings and titles change. Each dialog gets its own
# copies (the cable fields are shared).
import copy

custom_sizes = eq("sizes", "custom")
LAYOUT = [
    ("Cable", ["cable_type", "awg", "colors", "jacket_color", "jacket_color_hex", "name"]),
    ("Where", ["ends", "waypoints", "length"]),
    ("End A", ["a_terminate", "a_style", "strip_a_jacket", "strip_a_insulation"]),
    ("End B", ["b_terminate", "b_style", "strip_b_jacket", "strip_b_insulation"]),
    ("Details", ["layout", "sizes", "conductor_diameter", "insulation_diameter", "jacket",
                 "jacket_diameter", "twist", "lay_length", "roll", "min_bend", "lead_a", "lead_b", "component"]),
]
TITLES = {
    "jacket_color": "Color", "jacket_color_hex": "Custom color",
    "strip_a_jacket": "Jacket stripped", "strip_b_jacket": "Jacket stripped",
    "strip_a_insulation": "Insulation stripped", "strip_b_insulation": "Insulation stripped",
    "a_terminate": "Terminate", "b_terminate": "Terminate", "a_style": "Termination", "b_style": "Termination",
    "conductor_diameter": "Conductor diameter", "insulation_diameter": "Insulation outside diameter",
    "jacket_diameter": "Jacket outside diameter", "jacket": "Jacket", "conductor": "Solid or stranded",
}
# Sizes come from the gauge unless Sizes is Custom: the diameters show only then.
HIDDEN_UNLESS = {"conductor_diameter": custom_sizes, "insulation_diameter": custom_sizes,
                 "jacket_diameter": {"all": [eq("jacket", True), custom_sizes]}}


def arrange(entry):
    props = entry["input_schema"]["properties"]
    placed = {k for _, keys in LAYOUT for k in keys}
    out = {}
    # The dialog's own fields first (which cable, the path...), as they were.
    for k, v in props.items():
        if k not in placed:
            out[k] = copy.deepcopy(v)
    for heading, keys in LAYOUT:
        first = True
        for k in keys:
            if k not in props:
                continue
            v = copy.deepcopy(props[k])
            v.pop("x-solidcraft-section", None)
            if first:
                v["x-solidcraft-section"] = heading
                first = False
            if k in TITLES:
                v["title"] = TITLES[k]
            if k in HIDDEN_UNLESS:
                v["x-solidcraft-visible-when"] = HIDDEN_UNLESS[k]
            out[k] = v
    entry["input_schema"]["properties"] = out


section(insert, "ends", "Ends and route")
section(insert, "a_terminate", "Terminations")
section(route, "path", "Path")
section(cable, "cable", "Editing")
section(cable, "waypoints", "Route")
for e in (insert, cable, route):
    arrange(e)
for e in (breakout,):
    section(e, "cable", "Cable")
    section(e, "conductor_1", "Conductors")

# A setting another makes moot isn't shown: a terminated end's strips and straight lead are set
# by its termination (Insert Wire: Terminate checked; Cable: End A/B not "Not terminated").
def hide_when(field, cond):
    old = field.get("x-solidcraft-visible-when")
    field["x-solidcraft-visible-when"] = {"all": [old, cond]} if old else cond


for e in ("a", "b"):
    for key in (f"strip_{e}_jacket", f"strip_{e}_insulation", f"lead_{e}"):
        if key in insert["input_schema"]["properties"]:
            hide_when(insert["input_schema"]["properties"][key], eq(f"{e}_terminate", False))
        if key in cable["input_schema"]["properties"]:
            hide_when(cable["input_schema"]["properties"][key], eq(f"end_{e}", "none"))

# Tests only (CC_TEST=1 builds; not in the plugin users install): Insert's settings, the route
# planned and reported, nothing built.
TEST_BUILD = os.environ.get("CC_TEST") == "1"
if TEST_BUILD:
    dress_entry["input_schema"]["properties"]["debug_paths"] = {"type": "boolean", "title": "Return paths only (tests)", "default": False}
plan_entry = {"name": "plan", "effect": "edit", "job": True, "input_schema": json.loads(json.dumps(insert["input_schema"]))}
plan_entry["input_schema"].pop("x-solidcraft-icon", None)
for f in plan_entry["input_schema"]["properties"].values():
    f.pop("x-solidcraft-visible-when", None)
plan_entry["input_schema"]["properties"]["bundle"] = {"type": "number", "title": "As a trunk this wide (tests)", "default": 0, "minimum": 0}
plan_entry["input_schema"]["properties"]["map_at"] = {"type": "string", "title": "Map the grid round this point, x,y,z (tests)", "default": ""}
plan_entry["input_schema"]["properties"]["tune"] = {"type": "string", "title": "Cost weights name=value,... (tests)", "default": ""}
plan_entry["input_schema"]["properties"]["attract"] = {"type": "string", "title": "Lie beside these cables (tests)", "default": ""}
plan_entry["input_schema"]["properties"]["ignore"] = {"type": "string", "title": "Ignore these cables (tests)", "default": ""}
plan_entry["input_schema"]["properties"]["attract_cost"] = {"type": "number", "title": "Beside cost (tests)", "default": 0.02}

# A ribbon slot's name is its button's label.
for e, label in ((insert, "Insert Wire"),
                 (route, "Route Cable"), (samples, "Sample Cables"), (panel_entry, "Cables Panel"), (bunch_entry, "Bunch"), (dress_entry, "Dress"),
                 ):
    e["slots"] = [{"kind": "ribbon", "name": label}]
# Long work runs as a job: up to 10 minutes instead of a command's 30 s (no live preview, which
# would build the whole cable again on every change in the dialog).
for e in (insert, route, samples, bunch_entry, dress_entry, cable):
    e["job"] = True
insert["dialog_hook"] = True
route["dialog_hook"] = True
# The panel's declarations, for the component's ui-provider.describe (which must match).
(ROOT / "cablecauldron-src/data/panel.json").write_text(json.dumps(PANEL, indent=1) + "\n")
# The Cable dialog's fields: the panel's Edit... fills in only these.
(ROOT / "cablecauldron-src/data/cable_fields.json").write_text(json.dumps(sorted(cable["input_schema"]["properties"])) + "\n")
# A new cable's dialog defaults: the plugin tells a field still at its default (not changed by
# the user) from one they changed, to fill it in from the last cable.
# Each field's possible defaults: its own, then any conditional ones.
NEW_CABLE_DEFAULTS = {k: [v["default"]] + [d["value"] for d in v.get("x-solidcraft-defaults", [])]
                      for k, v in insert["input_schema"]["properties"].items() if "default" in v and k not in ("length",)}
(ROOT / "cablecauldron-src/data/new_cable_defaults.json").write_text(json.dumps(NEW_CABLE_DEFAULTS, indent=1) + "\n")

manifest = {
    "id": "cablecauldron",
    "name": "CableCauldron",
    "version": VERSION,
    "description": "CableCauldron: jacketed cables (1-5 conductors or 1-4 pairs, round or flat) as objects you insert, lay on faces and edges, edit from a Cables panel, strip, terminate or break out.",
    # user-storage: the Cables panel's noted edits and the last cable's settings, kept outside
    # the design (no undo steps); design: which design they're for.
    "capabilities": ["commands@0.2", "storage@0.1", "forms@0.1", "dialog@0.1", "ui@0.1", "user-storage@0.1", "design@0.1"],
    "runtime": {
        "module": "cablecauldron.wasm",
        "data_format": 1,
        "commands": sorted([
            "appearance.assign", "browser.visibility", "component.activate", "component.create", "component.list", "construct.plane.along_path", "document.inspect", "inspect.classify_points", "inspect.measure",
            "material.assign", "material.create", "material.list", "model.edges", "model.faces", "model.mesh",
            "sketch.circle.center", "sketch.create", "sketch.finish", "sketch.inspect", "sketch.options",
            "sketch.arc3d", "sketch.constraint.fix", "sketch.spline3d.control_point", "sketch.line3d", "select.set", "sketch.slot.center_to_center", "sketch.slot.arc_center", "solid.combine", "solid.remove",
            "solid.box", "solid.coil", "solid.cone", "solid.extrude", "solid.split_body", "solid.sweep", "sketch.rectangle.center", "storage.get", "storage.set", "timeline.delete", "timeline.group",
        ]),
        "entries": [insert, route, samples, panel_entry, bunch_entry, dress_entry, cable, edit_button_entry] + ([plan_entry] if TEST_BUILD else []),
        # One ribbon menu (SolidCraft 0.50) for the less used commands; the rest keep buttons.
        "ribbon_groups": [{"label": "CableCauldron", "icon": "icons/cablecauldron.svg",
                           "entries": ["panel", "edit-cable", "cable", "route", "samples"]}],
        "ui": PANEL,
        "limits": {"fuel": 4000000000000, "memory_mib": 4096, "deadline_ms": 30000},
    },
}

# What SolidCraft accepts (checked against 0.49, still so in 0.50) (crates/craft-plugin/src/lib.rs, crates/ui-egui/src/plugin_menu.rs
# at v0.49.1). An unknown runtime or entry key refuses the install; an unknown key on a field
# leaves the dialog's Run button off without saying why.
RUNTIME_KEYS = {"module", "entries", "ribbon_groups", "listeners", "commands", "limits", "permissions", "data_format", "ui"}
ENTRY_KEYS = {"name", "kind", "extensions", "label", "needs_plugin_data", "file_first", "effect", "input_schema", "dialog_hook", "slots", "job"}
FIELD_ANNOTATIONS = {"type", "title", "description", "default", "unit", "x-unit", "units", "examples", "$comment", "deprecated",
                     "x-solidcraft-visible-when", "x-solidcraft-enabled-when", "x-solidcraft-defaults", "x-solidcraft-grant",
                     "x-solidcraft-section", "x-solidcraft-unit-from", "x-solidcraft-help"}
FIELD_ALLOWED = {("number", False): {"minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf"},
                 ("integer", False): {"minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum"},
                 ("boolean", False): set(), ("string", True): {"enum", "oneOf", "minLength", "maxLength", "format"},
                 ("string", False): {"minLength", "maxLength", "format"}}
SELECTION_KEYS = {"type", "title", "description", "minItems", "maxItems", "items", "$comment", "deprecated",
                  "x-solidcraft-selection", "x-solidcraft-visible-when", "x-solidcraft-enabled-when", "x-solidcraft-section"}
ROOT_SCHEMA_KEYS = {"type", "properties", "required", "x-solidcraft-icon", "x-solidcraft-field-order", "x-solidcraft-sections"}


def valid_id(s):
    return 1 <= len(s) <= 64 and re.fullmatch(r"[a-z0-9-]+", s) and not s.startswith("-") and not s.endswith("-")


def check(m):
    problems = []
    if not valid_id(m["id"]):
        problems.append(f"id {m['id']!r}")
    if not valid_id(m["runtime"]["module"].removesuffix(".wasm")):
        problems.append("runtime.module")
    if len(m["description"]) > 240 or not 1 <= len(m["name"]) <= 80:
        problems.append("name or description length")
    rt = m["runtime"]
    problems += [f"runtime.{k}" for k in rt if k not in RUNTIME_KEYS]
    for e in rt["entries"]:
        if not valid_id(e["name"]):
            problems.append(f"entry name {e['name']!r} (lowercase letters, digits and dashes)")
        problems += [f"{e['name']}.{k}" for k in e if k not in ENTRY_KEYS]
        schema = e["input_schema"]
        problems += [f"{e['name']}.input_schema.{k}" for k in schema if k not in ROOT_SCHEMA_KEYS]
        for key, f in schema["properties"].items():
            if f["type"] == "array":
                bad = set(f) - SELECTION_KEYS
            else:
                choice = "enum" in f or "oneOf" in f
                bad = set(f) - FIELD_ANNOTATIONS - FIELD_ALLOWED[(f["type"], choice)]
            problems += [f"{e['name']}.{key}.{k}" for k in sorted(bad)]
    if problems:
        raise SystemExit("not accepted by SolidCraft 0.49: " + ", ".join(problems))


check(manifest)
# (CC_OUT: another package folder, for a test build beside the real one.)
out = Path(os.environ["CC_OUT"]) / "plugin.json" if os.environ.get("CC_OUT") else ROOT / "cablecauldron/plugin.json"
# Compact: SolidCraft refuses a manifest over 64 KiB.
text = json.dumps(manifest, separators=(",", ":"), ensure_ascii=False) + "\n"
if len(text.encode()) > 64 * 1024:
    raise SystemExit(f"plugin.json is {len(text.encode())} bytes: over SolidCraft's 64 KiB")
out.write_text(text)
print(f"{out}: {len(text.encode())} bytes")
