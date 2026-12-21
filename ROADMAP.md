# Roadmap

## Available in 0.34.0

The [0.34.0 package](https://github.com/jbae-89/CableCauldron/releases) wires a panel the way a
panel builder does: along the wire ducts, each wire in its own lane in order, with breakout from
Insert Wire and no routes through the air. See the [release notes](README.md#release-notes) and
the full [CHANGELOG](src/cablecauldron/CHANGELOG.md).

0.34.0 was built against SolidCraft 0.53 and tested on SolidCraft 0.68. It passed
`solidcraft-cli plugin check`, its host cases (`plugin test --require-cases`) and the unit tests
against the stand-in host, and wired the TESTER panel (33 wires) with no wires overlapping.

See the [user guide](src/cablecauldron/README.md) for the commands and
[Status](README.md#status) for current limits.

## Next planned work

> [!NOTE]
> Work since 0.34.0 is in the CHANGELOG under **Unreleased** until the owner cuts the next release.
> Keep the package, the README's release notes and this roadmap in sync for each release.
> The version is bumped only when the owner says so.

A routing change is complete only after a TESTER run (`tools/sc/wire.sh`, saved as
`TESTER_wired-NNi.sc` inserted and `TESTER_wired-NNb.sc` bunched) has been reviewed in
SolidCraft and its overlap check (`tools/sc/check-wiring.sh`) is clean.

### Step-by-step checklist

#### Phase 1: Cable model and ends

- [x] Round and flat cables: 1 to 5 conductors or 1 to 4 twisted pairs, solid or 7-strand,
  30 to 6 AWG, sizes from the gauge or set per layer.
- [x] Real layers (copper, insulation, jacket) as named bodies with materials.
- [x] Color schemes: TIA-568, US AC (NEC), IEC/EU, DC/low voltage, custom jacket color, and a
  single wire's own color (green-yellow included).
- [x] Strip per layer at each end, with a straight lead out of each terminal.
- [x] Terminate with a spade lug, a soldered joint or a crimped bootlace ferrule (DIN 46228-4
  collar colors).
- [x] A ferrule picked at the bottom of a clamp's hole goes in from the hole's mouth, no deeper
  than the hole.
- [x] Breakout from Insert Wire: pick end A, then a terminal for each conductor.
- [ ] Striped insulation (white-blue, green-yellow) as two colors. SolidCraft colors whole
  bodies, so each is one tint for now.
- [ ] Crimp or pin geometry inside connectors (terminations are one straight conductor per
  contact).

#### Phase 2: Routing between terminals

- [x] Grid router (A* over cubes): straight out of each terminal, down to the base, square
  along the floor, every bend at least the minimum bend radius, around the solid parts.
- [x] Run along picked faces, edges, points or holes; Route Cable along picked curves or edges.
- [x] Edit a route by hand (drag its points or redraw it). Routes are hidden as they're made.
- [x] Wire ducts found by shape: in by a slot, along the duct, out by the slot nearest the
  terminal. Thin parts (boards, barriers) and DIN rails taken as solid. No threading under
  devices.
- [x] No routes through the air: the old slanted fallback planner is gone. A wire boxed in
  takes the least bad grid route, else a straight placeholder the reply asks you to route by
  hand.
- [x] A route that crosses its own path near a terminal is refused before it's built.
- [ ] A route round the end of a plate thinner than the grid's cubes can graze it slightly.
- [ ] Dragging a route too far in one go can make the sweep fail ("control net doubles back").
- [ ] A crowded insert that lays the wires in its way again takes 50 to 90 s. Bring it under
  20 s.

#### Phase 3: Wiring like a panel builder (in progress)

The owner's review of `TESTER_wired-04` (pink lines over his screenshots) is the reference for this
phase: wires leave the ducts in an order that doesn't cross, go round other wires (X, Y and Z)
rather than over them, and jackets are stripped inside the duct.

- [x] Pathways: where there are ducts, a route goes from its terminal into the nearest duct,
  along the ducts and risers (fewest changes of duct), and out to its other terminal. The grid
  finds only the last mile.
- [x] Lanes in ducts: across the floor first, then a level up, clear of other wires.
- [x] No wires climbing for no reason (`-04`: rise 0 on 31 of 33 wires).
- [x] A field cable broken out comes straight into the duct from its gland, through a slot it
  fits, else where the duct's teeth are broken off for it.
- [x] Its jacket is stripped inside the duct near the middle, not before the duct.
- [x] Broken-out cores each take a lane along the duct. The core whose terminal is nearest takes
  the lane by the wall they leave through, so the cores leave in order without crossing.
- [x] A route pays more to cross over or under another wire, and much more to pass over another
  wire's termination, so it goes round them on the panel where it can.
- [x] Later wires keep off breakout cores (nine pairs overlapped in `-05`).
- [x] A route beside a harness is taken only when it's square (a slanted kink failed W35's
  build).
- [x] TESTER wired with no overlapping pairs (`-08`: 33 wires, none overlapping, none into
  parts).
- [x] What excellent wiring looks like, from about 370 photos of panel shops' work, written up
  in `docs/ROUTING.md` with checks that can be measured. A grader scores a TESTER run against
  them (`cargo run --example grade`).
- [x] Wires in order in a duct: each takes a lane so that none crosses another where it leaves,
  and the duct is packed again, its wires laid again, when there's no room in order.
- [x] Pathway routes refused for the wrong reasons are fixed: lanes tested against other wires'
  lines, risers joined to their ducts whichever comes first, ducts beyond the ends seen, steps
  and jogs too short to bend moved to where there's room, and the turn into a riser tested.
  Not the long way round.
- [ ] Pathway routes win only 12 of 33 in TESTER, partly because TESTER has no riser on its
  left side. Add one, and look again at the wires that still take the grid.
- [ ] The grader counts wires at different levels in a duct as crossing. Tell them apart.
- [ ] A thick cable coming into a duct where another cable's cores already lie can't turn down
  onto the floor beside them, and goes over the duct (W14 beside W13's cores, 18.7 mm up). It
  should lie on top of them, as wires do in a duct.
- [ ] No overshoot and double-back by a terminal (W20 into X3 ran past the terminal, then came
  back to it).
- [ ] Pathway routes win more often. A pathway route is refused when its way into or out of the
  duct touches another wire, so the grid's own route is used instead (3 of 33 in `-04`). Let
  it take the next slot over.
- [ ] Bunch lays wires in the order of their terminals at both ends, and its branches don't
  cross.
- [ ] Harnesses in the network: a dressed harness becomes a pathway of its own that later wires
  join (now they're only drawn to it on the grid).

#### Phase 4: Harnessing

- [x] Bunch: wires side by side, touching, none crossing, each branching off square near its own
  terminal; never stacked.
- [x] Dress: outer jacket, lacing, electrical tape, cable ties and spiral wrap, only on the
  stretches out of the ducts.
- [x] A dressed harness is thicker by its dress, so a wire joining it lies against its ties.
- [ ] Bunching a row of C14 sockets is untidy and can fail to bring the wires together.
- [ ] Every wire joins the bunch (one that can't be laid beside the others is left on its own
  route now).
- [ ] Spiral wrap and lacing round bends tighter than the bundle is wide (left bare now).
- [ ] A TESTER harness that runs in the open, so Dress is tested on the panel too.

#### Phase 5: Editing

- [x] Every cable is one object in its own component and timeline folder.
- [x] Cables panel: edits wait for Apply, and Apply redoes only what changed.
- [x] Every entry is also an agent tool over SolidCraft's MCP server.
- [ ] A live preview of panel edits before Apply.
- [ ] Move a cable's ends by hand. Terminations and breakouts follow a dragged route without
  pressing Apply.
- [ ] Choice fields as real dropdowns when SolidCraft's panel dropdown sends a change, and hide
  settings that don't apply when panels can hide fields.

#### Phase 6: Release review

- [ ] Cases that don't build yet: a jacket sweep on twisted pairs into spade lugs, and a
  12 AWG 2-conductor jumper into spades (the sweep fails inside the geometry kernel).
- [ ] The 62-case PDU set: all build, and fewer routes break a routing rule (54 in 0.33.0).
- [ ] Long jobs (a big Bunch) stay short enough that SolidCraft doesn't discard them when the
  selection changes.
- [ ] Update the screenshots, install notes, known limits and this checklist for the release.

## SolidCraft follow-ups

- [ ] Box-selecting a 3D route sketch picks its lines but never its points (draft report in
  [src/cablecauldron/docs](src/cablecauldron/docs/solidcraft-bug-box-select-3d-sketch.md)).
- [ ] `route.check` needs a motion study or a joint, so it can't check a static panel's wiring.
- [ ] Twist is capped at 4 turns over a cable (SolidCraft's sweep limit).
- [ ] Mesh and open imported bodies can't be tested for collisions, so routes ignore them.

## Completed

**0.34.0.** Wire ducts, pathways and ordered lanes. No fallback planner. Breakout from Insert
Wire, with the jacket stripped inside the duct and the cores in ordered lanes. Ferrules seated
at a hole's mouth. Harnesses attract later wires. Routes hidden by default. Dual licensed MIT or
Apache-2.0, with a brand license for the name and icon. TESTER panel, its headless test tools
and a grader.

**0.33.0.** Fixed the "intersection loop is left open" failure. Bunch never stacks wires and
keeps terminal order. Dress rebuilt (spiral wrap, lacing, ties). No construction planes or
sketches left showing.

**0.32.0 and earlier.** The cable model, strips, the three terminations, the grid router, Run
along, Route Cable, hand-edited routes, Bunch, Dress and the Cables panel. See the
[CHANGELOG](src/cablecauldron/CHANGELOG.md) for each release.
