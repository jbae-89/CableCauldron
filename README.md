# CableCauldron

<img src="src/cablecauldron/cablecauldron/icons/cablecauldron.svg" width="64" align="right" alt="">

A [SolidCraft](https://github.com/tangency-labs/solidcraft) plugin for modeling cables and wiring.
You insert jacketed cables as editable objects. They route themselves between terminals the way a
panel is wired, and you can strip them, terminate them, bunch them and dress them.

![Every cable type CableCauldron makes, with end A stripped](docs/images/samples.png)

**Latest: 0.33.0** ([releases/](releases/)). Written in Rust and compiled to WebAssembly. Built
and tested against SolidCraft 0.53, and its host tests also pass on SolidCraft 0.68.

## Features

**Cables**
- 1 to 5 conductors, or 1 to 4 twisted pairs. Round, or flat for 2 to 5 conductors and 2 to 4 pairs.
- Solid or 7-strand conductors, 30 to 6 AWG. Sizes come from the gauge, or you can set any layer's
  diameter yourself.
- Real layers: copper, insulation and jacket, each its own named body with a material, so mass
  properties are meaningful.
- Color schemes: TIA-568, US AC (NEC), IEC/EU and DC/low voltage, plus a custom jacket color.
- Stripping per layer at each end, and a straight lead out of each terminal.

![Stripped ends: flat and round, conductors and pairs](docs/images/ends.png)

**Ends**
- **Terminate** with a spade (fork) lug, a soldered through-hole joint, or a crimped bootlace
  ferrule pushed into a terminal block's clamp (DIN 46228-4 collar colors).
- **Breakout**: each conductor on its own route to its own contact.

**Routing**
- **Insert Wire** plans the route between two picked ends: straight out of each terminal, down to
  the base, and square along the chassis floor or over low parts, with every bend at least the
  minimum bend radius. Routes avoid the solid parts in the design.
- **Run along**: pick faces, edges, points or holes for the wire to pass through, in order.
- **Route Cable** follows sketch curves or a body's edges that you pick, in any order.
- **Edit by hand**: drag the route sketch's points, or redraw it with lines. The corners get
  rounded at the bend radius when you Apply.

**Harnessing**

- **Bunch**: lays wires side by side in one run, touching, with none crossing another. Each one
  branches off square near its own terminal.
- **Dress** a bunched run with a shared outer jacket, lacing (threading with lock stitches),
  electrical tape, cable ties or spiral wrap.

Three wires from push-in terminal blocks to a supply's screw terminals, inserted, bunched and
dressed with no hand edits. The battery packs are drawn see-through. The supply, the terminal
blocks and the AC inlet are plain stand-ins for the real parts.

![Twisted pairs, crimped, bunched and held with cable ties](docs/images/bunch-ties.png)

| Outer jacket | Spiral wrap, spade lugs at the supply |
|---|---|
| ![Bunched wires under one outer jacket](docs/images/bunch-jacket.png) | ![Bunched wires in spiral wrap, with spade lugs](docs/images/bunch-sleeve.png) |

**Editing**
- Every cable is one object in its own component and timeline folder.
- **Cables panel**: lists every cable. Click one to edit its properties. Nothing changes until you
  press **Apply**, and Apply only redoes what changed (a color change is just a recolor).
- The next cable starts from the last one's settings.
- **Sample Cables** builds one of every type side by side (the picture at the top).
- Every entry is also an agent tool over SolidCraft's MCP server.

## Status

### Working

- Insert, edit, recolor, re-strip and rebuild a cable, from the dialog or the Cables panel.
- All cable types, sizes, color schemes, strips and the three terminations.
- Breakout, Route Cable and hand-edited routes.
- Grid routing on real imported panel designs (C14 sockets, WAGO blocks, a supply's screw
  terminals, fans).
- Bunch, and all five Dress styles.
- The plugin's own tests: unit tests against a stand-in host, plus host tests on the real
  SolidCraft engine.

### Partly working (known issues)

- **Routing.** On the 62-case test set from a real PDU chassis, 60 cases build. 54 routes still
  break one of the routing rules somewhere (an extra bend, or leaving a terminal less cleanly than
  it should). Routes are decent defaults that you refine and then Bunch. When the grid router finds
  nothing, a simpler fallback planner takes over, and its routes are higher and slanted.
- **Cases that don't build yet:** a jacket sweep on twisted pairs into spade lugs, and a 12 AWG
  2-conductor jumper into spades (the sweep fails inside the geometry kernel).
- **Bunching wires from a row of C14 sockets** is untidy, and it can fail to bring them together
  at all. When that happens, Dress finds no shared run and refuses.
- **Not every wire joins the bunch.** If Bunch can't lay a wire beside the others, it leaves that
  wire on its own route rather than make it worse. You can see this in the spiral-wrap picture
  above, where one wire runs outside the wrap.
- **Spiral wrap and lacing** leave a bend bare where it's tighter than the bundle is wide (the reply
  says how many). Spiral wrap is built in pieces, so on thin wires a small step can show where two
  meet.
- **Dragging a route** too far in one go can make the sweep fail ("control net doubles back"). Undo
  and drag a few points together, by less. Terminations and breakouts don't follow a drag until
  you Apply the cable again.
- **Long jobs** (a big Bunch) are discarded by SolidCraft if you change the selection or design
  while they run. Each route's search is capped so that jobs stay short.

### Limits (by design, or from SolidCraft)

- Twist is capped at 4 turns over the whole cable (SolidCraft's sweep limit). Multi-pair cables
  twist as one bundle, not each pair about its own axis.
- Striped insulation (white-blue, green-yellow) is one tint, because SolidCraft colors whole bodies.
- Strip positions along a spline are close, not exact. On lines and arcs they're exact.
- Lugs and ferrules are plain solids sized from tables, not any maker's part.
- Mesh and open imported bodies can't be tested for collisions, so routes ignore them.
- The Cables panel shows "not used" for settings that don't apply, because SolidCraft's panels
  can't hide fields. Its choice fields are typed text, because SolidCraft's panel dropdown never
  sends a change.
- Box-selecting a 3D route sketch picks its lines but never its points (a SolidCraft bug; draft
  report in [src/cablecauldron/docs](src/cablecauldron/docs/solidcraft-bug-box-select-3d-sketch.md)).

### Not done yet

- A live preview of panel edits before Apply.
- Moving a cable's ends by hand.
- Crimp or pin geometry inside connectors (terminations are one straight conductor per contact).

## Install

Download `cablecauldron-0.33.0.zip` from [releases/](releases/). In SolidCraft, go to
**Preferences › Plugins › Install plugin…** and pick the zip. Allow the permissions it asks for
(your own settings, the design's id, and 4096 MiB of memory).

<!-- To build from source:

```sh
cd src/cablecauldron
nix develop -c ./build.sh          # tests, wasm, cablecauldron.zip
nix develop -c ./build.sh --test   # also solidcraft-cli plugin check + plugin test
``` -->

## Repository

- [src/cablecauldron/](src/cablecauldron/): the source. Its [README](src/cablecauldron/README.md)
  is the full user guide, [CHANGELOG](src/cablecauldron/CHANGELOG.md) has every release, and
  [docs/ROUTING.md](src/cablecauldron/docs/ROUTING.md) has the routing research.
- [releases/](releases/): each version's plugin package (`cablecauldron-X.Y.Z.zip`) and its
  source (`-src.zip`).
- [docs/images/](docs/images/): the screenshots above, rendered headless with `solidcraft-cli snapshot`.
