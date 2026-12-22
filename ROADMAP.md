# Roadmap

## Available in 0.35.0

The [0.35.0 package](https://github.com/jbae-89/CableCauldron/releases) routes wires with or
without wire ducts: along the ducts where there are any, else along the chassis floor. See the
[release notes](README.md#release-notes) and the full [CHANGELOG](src/cablecauldron/CHANGELOG.md).

0.35.0 was built against SolidCraft 0.53 and tested on SolidCraft 0.69. It passed
`solidcraft-cli plugin check`, its host cases and the unit tests against the stand-in host. It
wired TESTERa, b and c (33, 16 and 25 wires) with no wire overlapping another or a part.

See the [feature guide](docs/FEATURES.md) for the commands and
[Status](README.md#status) for current limits.

## Next planned work

> [!NOTE]
> Work since 0.35.0 is in the CHANGELOG under **Unreleased** until the owner cuts the next release.
> Keep the package, the README's release notes and this roadmap in sync for each release.
> The version is bumped only when the owner says so.

A routing change is complete only after a run of each tester, TESTERa, b and c
(`tools/sc/wire.sh`, saved as `TESTERx_wired-NNi.sc` inserted and `-NNb.sc` bunched), has been reviewed in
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
- [ ] A crowded insert that lays the wires in its way again is slow. Most take
  1 to 20 s now; the slowest on TESTERa2 take 46 and 55 s. Bring them under 20 s.
- [x] Open chassis, no ducts: routes are built along the floor, square round the parts, never
  under a board, a crossing one low hump (`floor.rs`; `BENCH.sc` and a real power supply
  chassis are its tests).
- [x] A route never goes where the parts weren't measured (one went through a battery pack
  outside the measured area).
- [x] Terminals off square (45° arms), short leads between boards, and short wires that cross:
  straight across, with one low hop (TESTERb, a pedal, and TESTERc, a quadcopter).
- [x] A field cable goes square through a duct's slot, so its jacket no longer grazes the edge.
- [ ] Bunching two wires with a clear run each can take them a longer way round (the pedal's
  output pair: 105 to 124 mm).
- [x] Dressing a dressed bunch again replaces the old dress.
- [x] Spiral wrap and ties sized to the bundle, down to very thin wires (26 AWG).
- [ ] A part right across the floor, wall to wall, is still crossed on the grid's route (the
  heat shield in the power supply chassis).

#### Phase 3: Wiring like a panel builder (in progress)

The owner's review of `TESTERa_wired-04` (pink lines over his screenshots) is the reference for this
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
- [x] Pathway routes win: 32 of 33 wires on `TESTERa2.sc` are built without the grid search.
  `TESTERa2.sc` is TESTER with a riser on its left side.
- [ ] The grader counts wires at different levels in a duct as crossing. Tell them apart.
- [x] A thick cable comes into a duct where other cores lie without going over the duct (W14 was
  18.7 mm up, now 0).
- [x] No overshoot and double-back by a terminal: each wire goes straight out, one soft S, and
  square through the nearest opening it fits.
- [x] Openings measured on the duct itself, so any make of duct works, slotted or plain.
- [x] A wire in the way moves over when that saves crossings and doesn't send it a long way round.
- [x] Bunch lays wires in the order of their terminals, touching, nested round the corners.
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
- [x] A harness that runs in the open, so Dress is tested too (`BENCH.sc`).
- [x] A bunch lies a tie's thickness off the floor, and ties keep off parts and other wires.
- [ ] A tie round a wire Bunch couldn't lay afresh (flat on the floor) still cuts into the floor.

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

**0.35.0.** Routing along the chassis floor where there are no ducts. Ducts of any slot spacing.
Straight and hopping short wires. Breakout conductors kept apart. Bunch and Dress reworked, with
ties and wrap sized to the wires. A one-page feature guide.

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
