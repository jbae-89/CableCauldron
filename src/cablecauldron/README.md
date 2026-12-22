# CableCauldron — a SolidCraft plugin

![CableCauldron](cablecauldron/icons/cablecauldron.svg)

Insert jacketed cables, lay them where they go, terminate or break out the conductors to their
contacts, strip the ends so you can model spade connectors, ferrules and the like, and recolor
any of them from one setting.

## Workflow

The usual order: **Insert Wire** for each wire (or cable), **Bunch** the ones that run the same
way, then **Dress** them (jacket, threading, tape, ties or spiral wrap). See
[Insert, Bunch, Dress](#insert-bunch-dress).

Each cable is one object: its type, its layers (conductor, insulation, jacket), each layer's
outside diameter and how far it's stripped back at each end, its colors and its route.

1. **Insert Wire.** Select up to two ends first (faces, hole or pin edges, sketch points) or
   nothing, then click **Insert Wire**: the selection carries into the dialog. Every property of
   the cable is there, by layer:
   - **Cable**: type, layout, name, color scheme, **Sizes** (from the gauge, or Custom).
   - **Conductor**: solid or stranded, gauge, diameter.
   - **Insulation**: outside diameter; stripped at end A and at end B.
   - **Jacket**: on or off, outside diameter (a flat cable: its thickness), color; stripped at
     end A and at end B.
   - Twist and lay length, roll, minimum bend.
   With Sizes "From the gauge" the diameters are filled in from the gauge and grayed; pick
   Custom to type your own. Optionally pick places for it to **Lay on**, in order: a face (the
   cable lies on it, its side on the face), an edge (it goes over it), a point (its center passes
   through it), a hole (through it). With no ends, it's a wire of **Length** from the origin.
   **Terminations** (its own section): tick **Terminate end A** (or B), pick **Spade lug**,
   **Solder** or **Crimp ferrule**, and pick each conductor's contact. They're picked before the
   route is planned: leave that end out of **Ends** and the cable is placed back from its
   contacts (square out of them, with room for the conductors to fan out and bend to each), and
   planned to arrive there.
   **Straight lead at end A / B** (section Ends): how far the cable runs straight out of each
   end before it may bend. 0 is automatic (the end's strip + 1 mm, at least 2x the cable's size);
   set it to anything down to the stripped length.
   **The next cable starts from the last one's settings** (type, gauge, sizes, colors, strips,
   name, component; not its ends, places or length), in Route Cable too, and in other designs.
   A color scheme, jacket, twist or lay length that follows the type or gauge goes back to the
   new type's own default when you pick another type or gauge.
2. **Edit it as an object**, either way:
   - **Cables Panel** (ribbon) opens the docked **Cables** panel: every cable (type, gauge,
     length, strips, ends) on its **Cables** tab. Click one: its properties fill the other tabs
     (**Cable**, **Layers**, **Jacket**, **Ends**, **Shape**), and it's selected in the design.
     A setting the cable doesn't use (twist on one conductor, roll on a round cable, jacket
     settings without a jacket) shows "not used" and can't be changed. Change any fields: they're only noted (the **Changes** line lists
     them); **nothing in the design changes until you press Apply**, which builds them into the
     cable in one go, and **Discard** drops them. Type numbers in mm (or add `cm` or `in`): the
     panel's number fields are typed, not dragged. Apply with nothing noted builds the cable
     again along its route as it is now. **Refresh** relists the cables.
   - or click **Cable** on the ribbon with a cable selected (clicking it in the panel does that):
     its whole dialog, filled in.
   Only what changed is redone: colors alone are just recolored, strips alone are just stripped
   again, anything else builds the cable again in place (same names and component), its
   terminations and breakouts redone.
3. **Change the route.** Edit the route sketch ("Cable 1 route", in the cable's component) and
   drag its points: the cable follows when you finish the sketch. You can also delete the curve
   (or part of the route) and draw **lines** in its place, end to end with the rest: on
   **Apply**, the sharp corners where pieces meet are rounded at the cable's bend radius and the
   route is drawn again as its usual draggable curve, its ends where they were. **Its ends stay put**: the
   straight lead out of each end is fixed, so the cable keeps leaving its terminal square. Then apply the Cable dialog to redo its strips
   and terminations on the new shape. Or, in the dialog, give it new places to lie on, **Clear
   its places** or **Plan again**: the route is planned afresh between the same ends.
4. **Terminate** (or **Breakout**) the conductors: pick the cable, the end, a **Termination**
   and a contact face (or a hole's edge) per conductor (or do it in Insert Wire, above).
   - **Spade lug**: a fork lug crimped on the bare copper, lying flat on the face, its fork round
     the point picked (pick a hole's edge to center it on the stud's hole). Sized from the gauge:
     the stud (#4, #6, #8, #10, 1/4"), a barrel that fits the copper, a tongue in proportion.
   - **Solder** (a 90 degree through-hole joint): the insulated conductor bends square to the
     face, the insulation stops 1 mm short of it, and the copper goes through the part (thickness
     measured) and out past a solder cone on the far side, with a small fillet where it goes in.
   - **Crimp ferrule**: a bootlace ferrule over the bare copper, square to the face, its collar
     over the insulation in its size's DIN 46228-4 color; picked by a hole's edge, it's pushed
     into the hole (a terminal block's clamp).
   **Breakout** does the same with plain ends, stripped to the **Bare copper** length.

**Route sketches.** An inserted cable's route is three pieces: a fixed straight lead out of each
end (its Straight lead setting; automatically long enough to hold that end's strips, at least
twice the cable's size) and between them one smooth 3D spline. Drag the spline's control points to reshape the route: it stays smooth and
in line with the leads (its two points nearest each lead are fixed too). Its control points are
on the planned route: round each bend at most 0.4 x the minimum bend radius apart (so the curve
keeps the planned bends and SolidCraft's sweep accepts it), and along straight runs further
apart away from the bends (points in line add no bend, and a lighter curve sweeps faster). Move points gently, a few together
for a big change: one point dragged far from its neighbors bends the curve tighter than the
cable, and the sweep then fails ("control net doubles back on itself"); undo and drag less.

After editing a route, press **Refresh** in the Cables panel for the new lengths, and **Apply**
(with nothing noted) to build the cable again along it if anything didn't follow (breakout and
termination runs, strips longer than their lead). Route Cable refuses a cable's own route: the
cable already follows it.

**Planes.** None, as a rule: a cable's profile and strip cuts sit on its fixed end leads, so they
can't move. Only where something can move under them (a Route Cable path of your own, or a strip
longer than its lead after you've dragged the route) is a plane made, one that follows the route,
and it's hidden. The profile sketches are hidden too, and so is each route sketch when it's drawn (with many wires,
routes over every one fill the view): show a cable's route sketch in the browser to drag it. SolidCraft 0.49 can't
color or dash 3D sketch curves, so the tangent marks are what show which joint is which.

**Grouping.** Each cable is built in a component of its own named after it ("Cable 1"): its
route sketch, every layer, its strips, breakouts and terminations. Its features are in one
timeline folder ("Cable 1"), its strips, breakouts and terminations in another ("Cable 1 ends").
Untick **Own component** to build in the active component instead.

**Routing.** Routes are straight runs joined by circular bends: straight out of each end (square
to a face, along a hole's axis), then the shortest way across, leg by leg through the places it
lies on, with every bend at least **Minimum bend** x the jacket's size (2x by default). Routes
are tested against the solid parts in the design and go round them (a terminal's own part
excepted); mesh and open imported bodies can't be tested and are skipped.

**Time.** Insert Wire, Cable, Terminate, Breakout and Route Cable run as jobs: up to 10 minutes
each (a plain command gets 30 s), with progress in SolidCraft's operations list. Jobs have no
live preview: a preview would build the whole cable again on every change in the dialog.

| Entry | What it does |
|---|---|
| **Insert Wire** | A cable between 0-2 picked ends, every property set up front. |
| **Cable** | One cable's dialog: properties, sizes, strips, colors, route. |
| **Cables Panel** | The docked list of cables; click one to edit it in place. |

On the ribbon, Insert Wire, Cable, Terminate and Breakout have buttons of their own; the
**CableCauldron** menu (the cauldron) holds Cables Panel, Apply and Discard Cable Edits, Route
Cable and Sample Cables. Pin any of them as its own button from SolidCraft's ribbon settings.
| **Terminate** | At one end, each conductor through or against its contact face, soldered. |
| **Breakout** | At one end, each conductor on its own route to its terminal, stripped there. |
| **Route Cable** | A cable along existing sketch curves or a body's edges, picked in any order (below). |
| **Sample Cables** | Every type side by side, end A stripped (Plugins menu; the cauldron icon). |

## Insert, Bunch, Dress

Inserted wires are routed the way panels and harnesses are wired (see `docs/ROUTING.md`):

- **Out of the terminal and straight down to the base.** A crimped end's ferrule goes into its
  terminal. The wire leaves straight for its collar and a little more, bends, and drops to the
  nearest surface toward where it's going.
- **Along the base, the short way.** It runs along the base plate or chassis floor, lying on it,
  and goes over a low part (up its side, across its top) where that's the short way, at its own
  terminal's row, rather than round the part's far end. Runs are square, with few turns.
- **Run along**: pick a face for a wire to run along, and it goes there.

**Bunch** (pick a body of each wire) dresses wires into one run:

- The wire that comes furthest stays as it is: the others are laid beside it, touching, side
  by side (never stacked on it), from it outward, so none crosses another. Where there isn't
  room beside it (it runs close along a row of blocks), it's moved over to make room.
- Each joins the run where it comes to it and stays with it until it must leave for its own
  terminal, branching off square where there's room for its bends (else on a short slant).
- Wires from a row of terminals copy the first wire's way out, so the row gets even bends.
- Any dress already on them is taken off first (it wouldn't fit them laid again): Dress again
  after.

**Dress** (after Bunch: pick a body of each wire) holds them together where two or more run side
by side, and stops where a wire leaves:

| Dress with | What it makes |
| --- | --- |
| **Jacket** | One outer jacket over the run they all share: they become one cable there (each wire keeps its own insulation). |
| **Threading** | Lacing: one cord along the top of the run, pulled tight to the wires, with a lock stitch (round once and over itself) every half **Spacing**. |
| **Tape** | A band of 1/2 in electrical tape about every **Spacing** (50 mm). |
| **Ties** | A cable tie where the wires come together and where they part, and between those about every **Spacing** (50 mm), sized to the bundle: a flat strap pulled tight round the wires where they lie together, its head on top with the strap's cut tail. |
| **Sleeve** | Spiral wrap: a flat band (up to 5 mm wide, narrower on thin wires) wound tight round the wires, one piece along the run. |

Threading and spiral wrap leave a bend bare where it's tighter than the bundle is wide (they'd
fold through themselves there); the reply says how many.

Each dressing is its own component, in one history folder.

## Route Cable: picking a path

- **Sketch curves** (2D or 3D, construction lines too) or **the edges of one body**, not a mix:
  SolidCraft sweeps along one or the other.
- **Any order.** The pieces are put end to end the way SolidCraft's sweep does it. **End A** is the
  free end of the first *end* piece you pick, so pick the piece at the end you want as A first.
  Or tick **Swap ends A and B**.
- **Follow connected curves** (on by default): pick one segment of a polyline and the cable
  carries on along the sketch's connected curves until the run branches or ends. The result
  says how many it added.
- Pieces must meet end to end: within 0.00001 mm for 2D sketch curves, and 0.001 mm once 3D curves
  or edges are involved (SolidCraft's own tolerances). Constrain ends coincident. A gap or a
  branch is reported with where it is, before anything is built.
- **Bends:** an arc tighter than half the cable's width would make the tube cross itself. It's
  refused up front, with the radius it needs. **Sharp corners** (lines meeting at an angle) are
  mitred by the sweep. The result notes them; fillet them in the sketch for a real bend.

## Cable types

1, 2, 3, 4 or 5 conductors, or 1, 2, 3 or 4 pairs. Round for all; flat for 2–5 conductors and
2–4 pairs. Solid or 7-strand conductors. A jacket by default (off for a single conductor, which is
a plain hook-up wire).

Sizes come from the gauge (30–6 AWG) and fill in the dialog's **Size** fields, which you can
then edit. The table is `cablecauldron-src/data/awg.json` (typical values, not a standard):

| AWG | conductor | insulation wall | jacket wall | lay |
|---|---|---|---|---|
| 24 | 0.511 mm | 0.20 mm | 0.50 mm | 18 mm |
| 18 | 1.024 mm | 0.40 mm | 0.80 mm | 36 mm |
| 14 | 1.628 mm | 0.50 mm | 1.00 mm | 53 mm |
| 12 | 2.053 mm | 0.55 mm | 1.10 mm | 63 mm |
| … | | | | |

Stranded conductors are 1.13× the solid diameter (seven strands with a little gap between them).

## Color schemes

One choice colors the jacket, each conductor's insulation, and the copper (metallic):

| Scheme | Conductors | Pairs | Jacket |
|---|---|---|---|
| TIA-568 data | blue, orange, green, brown, slate | white-blue/blue, white-orange/orange, white-green/green, white-brown/brown | blue |
| US AC (NEC) | black, white, green · black, red, white, green · … | black/white, red/white, … | NM-B code: 14 white, 12 yellow, 10 orange, 8–6 black |
| IEC / EU | brown, blue, green-yellow · brown, black, gray, green-yellow · … | brown/blue, black/gray, … | black |
| DC / low voltage | red, black, white, green, yellow | red/black, white/green, … | black |

Pairs default to TIA-568 and conductors to NEC. **Jacket color** takes a `#rrggbb` override.
Conductors also get a Copper material and the plastic a "Cable PVC" material (1.38 g/cm³), so mass
properties are meaningful.

## Install

```sh
nix develop          # Rust + wasm32 target, wasm-tools, zip, python3
./build.sh           # tests, builds cablecauldron/cablecauldron.wasm, packs cablecauldron.zip
./build.sh --test    # also: solidcraft-cli plugin check + plugin test
```

Then **Preferences › Plugins › Install plugin…** and pick `cablecauldron.zip`. Without Nix you need
`rustup target add wasm32-unknown-unknown` and `cargo install wasm-tools`.

## How it works

- **Profile.** A sketch on a hidden plane square to the path at end A
  (`construct.plane.along_path`, so it follows the route) with the cross-section: each conductor's circle (and strands), each insulation circle, and the
  jacket's two circles (round) or a slot (flat). No two circles touch, so every region is clean.
- **Layers.** Three `solid.sweep`s: every conductor's copper (each strand) in one, every
  insulation in one, the jacket in one. Each region is its own named body (`Cable 1 jacket`,
  `Cable 1 insulation 2 white`, `Cable 1 conductor 2`), named in one go (`body_names`). The plugin
  checks the first and last body of each sweep hold their own region; if SolidCraft ever named
  them in another order, that layer is swept again one region at a time.
- **Length.** The conductors sit evenly round the path, so together they hold exactly their area
  times the path's length, bends and twist included. The plugin measures their volume to get the
  true length (used for strip positions on spline paths).
- **Stripping.** For each end and layer: a hidden plane square to the path that far in (it follows
  the route), `solid.split_body` on it,
  and `solid.remove` of the piece at the end (found by which side of the plane the path's end is
  on). Strip features go in their own folder; changing a strip deletes it and strips again. The
  cut's place comes from the route's own lines and arcs, without reading the plane back.
- **Terminations.** Through: the part's thickness under the contact comes from
  `inspect.classify_points` along the face's normal (1.6 mm assumed when it can't be measured, and
  the result says so). Solder is a `solid.cone` in the material "Cable solder".
- **The Cable dialog** checks or plans the route first (reads only), then deletes the cable's
  features (keeping its route sketch when rebuilding along it: every curve in it, whatever ids
  hand edits gave them) and builds it again in its component with the same tag, then redoes its
  ends. Its hook fills the fields in from the cable; the **Editing** field says which cable they
  came from, and the dialog refuses to apply settings that weren't loaded from the cable picked.
- **The Cables panel** is a `ui@0.1` docked panel. SolidCraft won't open a dialog from a panel
  click, and gives a panel entry only the field that changed, so the panel keeps its cable and
  the changes noted for it in your own settings (`user-storage@0.1`, keyed by the design's id
  from `design@0.1`), not in the design: clicking a row (`panel`) sets the cable, each form
  change (`panel`) notes a value and shows only that field back, **Apply** (`apply`) builds them
  in with the Cable dialog's code, **Discard** (`discard`) drops them. Only Apply is an edit (and
  an undo step). Number fields are text fields: a dragged number field sends a change every
  frame, more runs than SolidCraft queues, which showed as "Reading or updating a plugin
  package…" messages.
- **The last cable's settings** are kept in your own settings too (`last-cable`), and the Insert
  Wire and Route Cable dialogs' hook fills every field you haven't changed from them.
- **Speed.** An insert lists only the bodies near its route (`inspect.measure` with `within`)
  and measures only those that aren't cables, to plan round them (it used to measure every body
  in the design); a route's length comes from its lines, arcs and curve (no measuring of the
  swept bodies); stranded conductors are one round body each unless **Draw each strand** is on
  (seven bodies each, seven times the sweeping); and the route's curve has few points on its
  straight runs. Apply with nothing noted does nothing unless the route was changed by hand,
  and a color or strip change redoes only that.
- **Lines in a route.** On Apply, a route whose pieces meet at a sharp corner (over 20°) is read
  as points (lines' ends, arcs sampled, splines' control points), rounded with the planner's
  fillets at the bend radius, and drawn again as lead + curve + lead.
- **Data.** Each cable's settings, path and bodies are kept in the design (`storage@0.1`), which is
  how the Cable dialog finds the cable from any of its bodies.
- Every entry is also an agent tool (`cablecauldron.insert`, `cablecauldron.cable`, …) over SolidCraft's MCP.

## Limits to know

- **Twist is capped at 4 turns over the whole cable.** That's SolidCraft's sweep limit. A 300 mm
  Cat-type cable wants ~17 turns; you get 4, and the reply says so (`twist.limited`).
- **Multi-pair twist** turns the whole bundle about the cable's axis (the pairs lay round the core).
  It doesn't twist each pair about its own axis. A single pair twists properly.
- **Stripes** (white-blue, green-yellow) are a single tint: SolidCraft colors whole bodies.
- **Spline paths:** strip positions along a spline are close, not exact. Line and arc paths are exact.
- **Terminations** are simple: one straight conductor per contact, no crimp or pin geometry.
  "Through" needs a face (or a hole's edge) on a solid part to measure; a sketch point has no
  face, so it can only be a Breakout terminal.
- **Planning again** re-picks the cable's saved ends; if a picked face has gone or changed index,
  pick the ends again. Route Cable cables: drag their path sketch, then apply their Cable dialog.
- **Dragging the route** moves the cable and its strip cuts (in proportion along each piece),
  but breakout and termination runs stay where they were drawn: apply the Cable dialog after
  dragging. A drag that leaves a cut off the cable fails that feature until you do.
- **Renamed from Cables (0.2):** the plugin id is now `cablecauldron`, so cables made with the old
  plugin aren't recognized by this one.
- **Changing strips** deletes the previous strip's features. Anything you modeled that references a
  stripped body may need re-picking afterwards.
- **Panel data** is view state: SolidCraft clears it when a design closes, and entries run from
  the ribbon can't update it. Press **Refresh** (or Cables Panel). Noted changes are kept for the
  design until you Apply or Discard them, also across closing it (if SolidCraft keeps its id).
- **Picking before Insert Wire**: SolidCraft carries what's selected into the dialog's first
  pick field (Ends) only, at most two, and only faces, edges, sketch curves and sketch points
  picked from outside their sketch. A body's corner (a vertex) can't be picked by a plugin at
  all, nor a sketch point selected while you're editing its sketch: pick the face or the hole's
  edge instead, or pick in the field once the dialog is open.
- **The panel** can't hide a setting that doesn't apply (SolidCraft's panel forms have no way
  to), so it says "not used" and ignores changes to it; the Cable dialog hides them.
- **Spade lugs and ferrules** are plain solids sized from tables, not any maker's part: a flat
  tongue with a fork, a round barrel; a tube with a collar.
- **Install asks for two more permissions** (0.6): your own settings (`user-storage@0.1`) and the
  open design's id (`design@0.1`).
- **Changing the conductor count** of a terminated or broken-out cable: contacts of conductors
  it no longer has are dropped, and new conductors carry on along the route until you Terminate
  or Break out that end again (the reply's notes say which).
- **Cable dialog without the panel:** if its fields don't load when you pick a cable (Editing
  stays empty), it won't apply settings; reopen it from the Cables panel.

Built for **SolidCraft 0.50** (the v0.50.0 release). It uses 0.50's dialog sections and ribbon
menus, so SolidCraft 0.49 refuses to install it: use CableCauldron 0.4.x there.

**Commands.** A plugin may only run the commands `plugin.json` lists. The tests' stand-in for
SolidCraft refuses any other, as SolidCraft does, so a command added to the code but not to
`tools/gen_manifest.py` fails the tests instead of failing in SolidCraft.

## Ideas for later

- **Live preview in the Cables panel:** show noted changes on the cable as you make them (before
  Apply), instead of only listing them.
- Moving a cable's ends by hand.

## Development

```
cablecauldron/        the package (what the .zip holds)
  plugin.json         generated: tools/gen_manifest.py, which refuses any key
                      SolidCraft 0.49 doesn't accept
  icons/              generated: tools/gen_icons.py (SolidCraft's icon rules, checked)
  tests/              cases for `solidcraft-cli plugin test` (tester-*.json: TESTER routing,
                      on tests/fixtures/TESTERa.sc)
cablecauldron-src/           the Rust crate
  wit/plugin.wit      craft:plugin@0.2.0, from SolidCraft v0.49.1
  data/awg.json       the size table (read by the crate and the manifest generator)
  src/                catalog, colors, layout (cross-sections), path, cable (route/strip),
                      entries (insert wire, samples), store, fake (test host)
```

`cargo test` in `cablecauldron-src` runs 108 unit tests, including whole Insert/Route/Breakout/Strip/Recolor/Samples runs
against a fake host that simulates the commands for straight paths.

### Testing on a real panel: TESTER

(Development only: TESTER, these tools, the plugin test cases and the stand-in host `fake.rs`
are kept out of the repository. Without `fake.rs`, `build.sh` builds without running the tests.)

`TESTERa.sc` (in the repository's root) is a generic industrial control panel made for testing:
slotted wire ducts, two DIN rails with a breaker, surge protector, 24 V supply, relays,
contactor, fuses and a PLC, a push-in terminal strip, screw-clamp motor terminals, a barrier
strip, a PE bar, a duplex receptacle, an interface board with soldered pads and a screw block,
cable glands, and a segregated mains corner with its own gland and copper bus bar. Its wiring
points are painted by kind (72 of them). `TESTERa_wired.sc` is it wired with
`tools/tester/wires.json` (33 wires, a Bunch and a Dress). Each wiring run is kept as
`TESTERa_wired-NN.sc` (00, 01, ...) for review.

Everything that drives SolidCraft runs on a headless SolidCraft MCP server
(`solidcraft-cli mcp --headless --http`), never in an open window, through `tools/sc/mcp.sh`
(curl and jq; `nix develop` has them). Set `SOLIDCRAFT_CLI` to the solidcraft-cli to use.

```
tools/tester/tester.ts      the panel as first built, a run_script TypeScript program with its checks
tools/tester/build.sh OUT   build it: OUT.sc, and terminals.json (each wiring point's face pick)
tools/tester/riser.ts       adds the vertical duct (a riser) joining the horizontal ducts, to a
                            painted panel as it is (run_script)
tools/tester/paint.sh SC    read the wiring points painted on the panel into terminals.json (a
                            run_script, terminals.ts): purple ferrule clamps, blue solder pads,
                            orange spade studs, green duct floors; the glands kept
tools/tester/wires.json     the wiring: terminals by name (b a list: one per conductor, broken
                            out), Insert Wire settings per wire, Bunch or Dress steps (edit it)
tools/sc/wire.sh WIRES TERMINALS DESIGN OUT [PKG]
                            lay every wire in order into one design, save it, check it
tools/sc/plan.sh WIRES TERMINALS DESIGN PKG [NAME...]
                            plan each wire alone (a CC_TEST=1 build's plan entry): about 2 s a wire
tools/sc/check-wiring.sh    every overlap of a cable with another cable or a part
tools/sc/together.ts        how much of a wire runs with others (a harness, or one joining it)
tools/tester/cases.json     the routing cases for `solidcraft-cli plugin test`: tools/tester/cases.sh
                            writes them to cablecauldron/tests/tester-*.json (with the panel as
                            their fixture)
```

Insert Wire's reply has `routing: {planner, length_mm, rise_mm, in_ducts_mm, in_ducts}`, so a
case can expect, say, a grid route that runs in the ducts.

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or
the MIT license ([LICENSE-MIT](LICENSE-MIT)), at your option. Contributions are dual licensed the
same way unless you say otherwise.

The **CableCauldron name and icon** are not under those licenses: they're under the
[CableCauldron Brand License](LICENSE-BRAND). Use them freely as part of CableCauldron and to refer
to it. A fork you distribute needs its own name and icon, and using them for anything else needs
written permission. See [NOTICE](NOTICE) for third-party material and trademarks.
