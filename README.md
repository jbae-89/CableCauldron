<div align="center">

<img src="src/cablecauldron/cablecauldron/icons/cablecauldron.svg" width="96" alt="CableCauldron icon">

# CableCauldron

A free, open-source [SolidCraft](https://github.com/tangency-labs/solidcraft) plugin that adds
wires and cables to 3D models of electronics.

[![Latest release](https://img.shields.io/github/v/release/jbae-89/CableCauldron?label=release)](https://github.com/jbae-89/CableCauldron/releases)
[![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](#license)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-orange)

[**Download**](https://github.com/jbae-89/CableCauldron/releases) ·
[**Install**](#install) ·
[**Features**](docs/FEATURES.md) ·
[**Roadmap**](ROADMAP.md)

![A control panel wired by CableCauldron, with wires running through the ducts to breakers, relays and a barrier strip](docs/images/hero.png)

</div>

## What it does

- Routes a wire between two terminals: through wire ducts or along the chassis floor, round
  parts, and within its minimum bend radius.
- Models copper, insulation and jacket as separate solids with materials.
- Strips the ends and adds spade lugs, ferrules or solder joints.
- Bunches wires, and holds them with ties, lacing, tape, spiral wrap or a jacket.
- Lists every cable in a panel, where you can edit it later.

The [feature guide](docs/FEATURES.md) explains each tool.

## Example projects

The plugin routed every wire in these three test projects.

| Control panel | Guitar pedal | Quadcopter |
|:-:|:-:|:-:|
| ![A control panel with wire ducts](docs/images/project-panel.png) | ![A guitar effects pedal, seen from its open back](docs/images/project-pedal.png) | ![A quadcopter with its speed controllers on 45 degree arms](docs/images/project-quadcopter.png) |
| 33 wires, with ferrules, spade lugs and field cables | 16 wires | 25 wires |

## Details

| | | |
|:-:|:-:|:-:|
| ![Spade lugs under a barrier strip's screws](docs/images/gallery/5-spade.png)<br>Spade lugs | ![Ferrules pushed into push-in terminals](docs/images/gallery/6-ferrules.png)<br>Ferrules | ![A field cable's three conductors broken out of a wire duct to their terminals](docs/images/gallery/7-breakout.png)<br>Cable breakout |
| ![A quadcopter's flight controller wired to its receiver and camera](docs/images/gallery/8-stack.png)<br>Board-to-board wires | ![Three motor wires crossing over each other](docs/images/gallery/9-crossed.png)<br>Crossed wires | ![Two bunched wires held with cable ties](docs/images/bunch-ties.png)<br>Cable ties |

## Cable types

![Every cable type CableCauldron makes, with end A stripped](docs/images/samples.png)

| | | | |
|:-:|:-:|:-:|:-:|
| ![A round 5-conductor cable, stripped](docs/images/gallery/1-round.png)<br>Round | ![A flat 4-conductor cable, stripped](docs/images/gallery/2-flat.png)<br>Flat | ![Four twisted pairs in TIA-568 colors](docs/images/gallery/3-pairs.png)<br>Twisted pairs | ![Flat twisted pairs, stripped](docs/images/gallery/4-flat-pairs.png)<br>Flat pairs |

## Install

1. Download `cablecauldron-0.35.0.zip` from
   [Releases](https://github.com/jbae-89/CableCauldron/releases).
2. In SolidCraft, go to **Preferences › Plugins › Install plugin…** and pick the zip.
3. Allow the permissions it asks for: your own settings, the design's id, and 4096 MiB of memory.

**Your first wire:** select two terminals (faces or hole edges), click **Insert Wire**, and
confirm. For a look at every cable type, run **Sample Cables**.

Built against SolidCraft 0.53 and tested on 0.69.

## Release notes

**Latest: 0.35.0.** The full history is in the [CHANGELOG](src/cablecauldron/CHANGELOG.md).

<details>
<summary><b>What's new in 0.35.0 and 0.34.0</b></summary>

### 0.35.0

- **Routes without wire ducts.** Wires now run along the chassis floor, square round the parts and
  beside other wires. They never go under a board or past the plate's edge.
- **Wire ducts:** works with slots of any spacing. A wire already in the way moves over when that
  saves a crossing.
- **Short wires** between angled terminals or two boards go straight across. Short wires that must
  cross go over each other in a low arch, where they used to end as straight placeholders.
- **Cable breakout:** the conductors no longer run through each other where the jacket ends, and
  the jacket no longer clips the edge of the duct's slot.
- **Bunch** never leaves a wire running through another, and names any wires that couldn't join.
- **Dress:** ties and spiral wrap are sized to the wires. Dressing again replaces the old dress.
- **Fixed:** a cable added after a ground wire no longer gets a green-yellow jacket.
- **Fixed:** Bunch could move a wire's end off its terminal.
- **Fixed:** Insert Wire failing with "couldn't find where to cut".
- **New:** a one-page [feature guide](docs/FEATURES.md).

### 0.34.0

- **Wired like a panel builder does.** Where there are wire ducts (found by their shape), a wire
  goes from its terminal into the nearest duct by a slot, along the ducts and risers, and out by
  the slot beside its other terminal. In a duct each wire takes its own lane, in order, so none
  crosses another where it leaves; when there's no room in order, the duct's wires are laid
  again in new lanes.
- **No routes through the air.** The old slanted fallback planner is gone. A wire that can't be
  routed gets a straight placeholder and the reply says to route it by hand. Two terminals near
  each other are wired directly, not the long way round the ducts.
- **Breakout from Insert Wire.** Pick end A, then a terminal for each conductor. A field cable's
  jacket is stripped inside the duct, and its cores take ordered lanes to their terminals.
- **Ends:** a ferrule picked at the bottom of a clamp goes in from the hole's mouth; spade lugs
  come in square and stop at the next screw; a wire picked on a board's pad ends there.
- **Harnesses attract later wires**, and a dressed harness is thicker by its dress.
- **Routes are hidden** as they're made, so a panel of wires stays readable.
- **License:** the code is MIT OR Apache-2.0, and the CableCauldron name and icon are under
  their own [brand license](LICENSE-BRAND).

</details>

## Features

**Cables**
- 1 to 5 conductors, or 1 to 4 twisted pairs. Round, or flat for 2 to 5 conductors and 2 to 4 pairs.
- Solid or 7-strand conductors, 30 to 6 AWG. Sizes come from the gauge, or you can set any layer's
  diameter yourself.
- Real layers: copper, insulation and jacket, each its own named body with a material, so mass
  properties are meaningful.
- Color schemes: TIA-568, US AC (NEC), IEC/EU and DC/low voltage, plus a custom jacket color.
- Stripping per layer at each end, and a straight lead out of each terminal.

**Ends**
- **Terminate** with a spade (fork) lug, a soldered through-hole joint, or a crimped bootlace
  ferrule pushed into a terminal block's clamp (DIN 46228-4 collar colors).
- **Breakout**: each conductor on its own route to its own contact. In Insert Wire, pick end A
  and then a terminal for each conductor (a field cable's L, N and PE onto three terminals).

**Routing**
- **Insert Wire** plans the route between two picked ends: straight out of each terminal, down to
  the base, and square along the chassis floor or over low parts, with every bend at least the
  minimum bend radius. Routes avoid the solid parts in the design.
- **Run along**: pick faces, edges, points or holes for the wire to pass through, in order.
- **Route Cable** follows sketch curves or a body's edges that you pick, in any order.
- **Edit by hand**: show the cable's route sketch (routes are hidden as they're made, so a panel of wires
  stays readable), drag its points, or redraw it with lines. The corners get
  rounded at the bend radius when you next edit the cable.

**Harnessing**
- **Bunch**: lays wires side by side in one run, touching. Each one branches off near its own
  terminal, and a wire with no clear way beside the others stays where it was.
- **Dress** a bunched run with a shared outer jacket, lacing (threading with lock stitches),
  electrical tape, cable ties or spiral wrap.

| Cable tie | Outer jacket |
|:-:|:-:|
| ![Bunched wires held with cable ties](docs/images/bunch-ties.png) | ![Bunched wires under one outer jacket](docs/images/bunch-jacket.png) |

**Editing**
- Every cable is one object in its own component and timeline folder.
- **Cables panel**: lists every cable. Pick one and press **Edit...** to change its settings. Only
  what changed is redone (a color change is just a recolor).
- The next cable starts from the last one's settings.
- **Sample Cables** builds one of every type side by side (the picture under Cable types).
- Every entry is also an agent tool over SolidCraft's MCP server.

## Status

CableCauldron is in active development. Everything under Features works today, and you can adjust any route by hand. It's tested with unit tests, host tests on the real
SolidCraft engine, and the three projects above, where no wire runs through another.

<details>
<summary><b>Known issues and limits</b></summary>

### Known issues

- **Crowded designs are slower.** A wire laid where others are in its way lays them again round
  it, which can take a minute or more.
- **A wire can come out as a straight placeholder** when no way is found. The reply says so, and
  you route it by hand.
- **Not every wire joins a bunch.** Short wires between close terminals often have no room to
  come together, and a bunch can take a longer way round than the wires did on their own. Dress
  refuses wires that don't run together.
- **Thin plates:** a route round the end of a barrier or a backplate can graze it slightly.
- **Cases that don't build yet:** a jacket sweep on twisted pairs into spade lugs, and a 12 AWG
  2-conductor jumper into spades (the sweep fails inside the geometry kernel).
- **Spiral wrap and lacing** leave a bend bare where it's tighter than the bundle is wide.
- **Dragging a route** too far in one go can make the sweep fail ("control net doubles back").
  Undo and drag a few points together, by less. Terminations and breakouts don't follow a drag
  until you edit the cable again.
- **Long jobs** (a big Bunch) are discarded by SolidCraft if you change the selection or design
  while they run.

### Limits (by design, or from SolidCraft)

- Twist is capped at 4 turns over the whole cable (SolidCraft's sweep limit). Multi-pair cables
  twist as one bundle, not each pair about its own axis.
- Striped insulation (white-blue, green-yellow) is one tint, because SolidCraft colors whole bodies.
- Strip positions along a spline are close, not exact. On lines and arcs they're exact.
- Lugs and ferrules are plain solids sized from tables, not any maker's part.
- Mesh and open imported bodies can't be tested for collisions, so routes ignore them.
- Box-selecting a 3D route sketch picks its lines but never its points (a SolidCraft bug; draft
  report in [src/cablecauldron/docs](src/cablecauldron/docs/solidcraft-bug-box-select-3d-sketch.md)).

### Not done yet

- Moving a cable's ends by hand.
- Crimp or pin geometry inside connectors (terminations are one straight conductor per contact).

</details>

## Contributing

Found a route that looks wrong? [Open an issue](https://github.com/jbae-89/CableCauldron/issues)
with a picture and, if you can, the design. Odd layouts are the most useful kind.

- [src/cablecauldron/](src/cablecauldron/): the source, in Rust, compiled to WebAssembly
- [Developer guide](src/cablecauldron/README.md): how it's built and tested
- [CHANGELOG](src/cablecauldron/CHANGELOG.md): every release
- [docs/ROUTING.md](src/cablecauldron/docs/ROUTING.md): how real panels are wired, and how the
  router follows it
- [ROADMAP.md](ROADMAP.md): what works, what doesn't yet, and what's planned

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.

The **CableCauldron name and icon** are not under those licenses: they're under the
[CableCauldron Brand License](LICENSE-BRAND). Use them freely as part of CableCauldron and to refer
to it (reviews, tutorials, "wired with CableCauldron"). A fork you distribute needs its own name
and icon, and using them for anything else needs written permission. [NOTICE](NOTICE) lists the
third-party material, and states that CableCauldron isn't affiliated with SolidCraft or any
maker of cables or panel parts.
