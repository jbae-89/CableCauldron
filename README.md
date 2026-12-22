<div align="center">

<img src="src/cablecauldron/cablecauldron/icons/cablecauldron.svg" width="96" alt="CableCauldron icon">

# CableCauldron

**Pick two terminals. Get a real, routed cable.**

A free, open-source [SolidCraft](https://github.com/tangency-labs/solidcraft) plugin that wires
your 3D electronics projects: control panels, enclosures, drones, pedals.

[![Latest release](https://img.shields.io/github/v/release/jbae-89/CableCauldron?label=release)](https://github.com/jbae-89/CableCauldron/releases)
[![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](#license)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-orange)

[**Download**](https://github.com/jbae-89/CableCauldron/releases) ·
[**Install**](#install) ·
[**User guide**](src/cablecauldron/README.md) ·
[**Roadmap**](ROADMAP.md)

![A control panel wired by CableCauldron: wires comb into the ducts and out to breakers, relays and a barrier strip](docs/images/hero.png)

</div>

## Why use it?

Wires are usually the part of a CAD model that gets left out, and then nothing fits.
CableCauldron makes them quick enough to include:

- **It finds the way.** Wires leave each terminal straight, follow your wire ducts or the
  chassis floor, go round your parts and keep to their minimum bend radius.
- **It's real geometry.** Copper, insulation and jacket are separate solids with materials, so
  clearances, lengths and mass mean something.
- **It finishes the ends.** Strip them, then add spade lugs, ferrules or solder joints.
- **It tidies up.** Bunch wires into a harness, then tie, lace, tape, wrap or jacket it.
- **It stays editable.** Change a gauge, a color or an end later, from a panel that lists every cable.

## Three projects, one plugin

Every wire below was routed by the plugin, with none drawn or moved by hand. The parts are plain
stand-ins.

| Control panel | Guitar pedal | Quadcopter |
|:-:|:-:|:-:|
| ![A control panel with wire ducts](docs/images/project-panel.png) | ![A guitar effects pedal, seen from its open back](docs/images/project-pedal.png) | ![A quadcopter with its speed controllers on 45 degree arms](docs/images/project-quadcopter.png) |
| 33 wires through ducts, with ferrules, spade lugs and field cables | 16 wires in a small box, between parts at different heights | 25 wires on 45° arms, with the motor wires crossed |

> [!NOTE]
> The pictures are from the current source. Routing along a chassis floor and hopping over a
> crossing wire are newer than the 0.34.0 download, and come in the next release.

## Up close

| | | |
|:-:|:-:|:-:|
| ![Spade lugs under a barrier strip's screws](docs/images/gallery/5-spade.png)<br>Spade lugs on a barrier strip | ![Ferrules pushed into push-in terminals](docs/images/gallery/6-ferrules.png)<br>Ferrules into push-in terminals | ![A field cable broken out inside a wire duct](docs/images/gallery/7-breakout.png)<br>A field cable broken out in the duct |
| ![A quadcopter's flight controller wired to its receiver and camera](docs/images/gallery/8-stack.png)<br>Short leads between boards | ![Three motor wires crossing in low hops](docs/images/gallery/9-crossed.png)<br>Crossed wires hop, not collide | ![Two bunched wires held with a cable tie](docs/images/bunch-ties.png)<br>Bunched and tied |

## Cable types

![Every cable type CableCauldron makes, with end A stripped](docs/images/samples.png)

| | | | |
|:-:|:-:|:-:|:-:|
| ![A round 5-conductor cable, stripped](docs/images/gallery/1-round.png)<br>Round | ![A flat 4-conductor cable, stripped](docs/images/gallery/2-flat.png)<br>Flat | ![Four twisted pairs in TIA-568 colors](docs/images/gallery/3-pairs.png)<br>Twisted pairs | ![Flat twisted pairs, stripped](docs/images/gallery/4-flat-pairs.png)<br>Flat pairs |

## Install

1. Download `cablecauldron-0.34.0.zip` from
   [Releases](https://github.com/jbae-89/CableCauldron/releases).
2. In SolidCraft, go to **Preferences › Plugins › Install plugin…** and pick the zip.
3. Allow the permissions it asks for: your own settings, the design's id, and 4096 MiB of memory.

**Your first wire:** select two terminals (faces or hole edges), click **Insert Wire**, and
confirm. For a look at every cable type, run **Sample Cables**.

Built against SolidCraft 0.53 and tested on 0.68. The [user guide](src/cablecauldron/README.md)
covers every command.

## Release notes

**Latest: 0.34.0.** The full history is in the [CHANGELOG](src/cablecauldron/CHANGELOG.md).

<details>
<summary><b>What's new in 0.34.0 and 0.33.0</b></summary>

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

### 0.33.0

- **Fixed:** Insert Wire failing with "solid.split_body failed … the intersection loop is left
  open". A route that crossed its own path near a screw terminal is now refused before it's
  built, and the next one is tried.
- **Bunch**
  - Never stacks one wire on top of another.
  - Moves the first wire over when the others don't fit beside it, so they lie in the order of
    their terminals.
  - Removes any old dress from the wires it lays again.
  - Each wire leaves the run square, where there's room for its two bends.
  - Climbs over a terminal block only as high as it needs to (about 8 mm, was 16).
- **Dress, rebuilt**
  - Spiral wrap is a flat 5 mm band wound tight round the wires.
  - Lacing is one cord along the top with lock stitches.
  - Ties are flat straps pulled tight, with a head and a cut tail.
  - A bend too tight to wrap is left bare, and the reply says so.
- **No construction planes or sketches left showing** after a cable is built.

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
  rounded at the bend radius when you Apply.

**Harnessing**
- **Bunch**: lays wires side by side in one run, touching. Each one branches off near its own
  terminal, and a wire with no clear way beside the others stays where it was.
- **Dress** a bunched run with a shared outer jacket, lacing (threading with lock stitches),
  electrical tape, cable ties or spiral wrap.

| Cable tie | Outer jacket |
|:-:|:-:|
| ![Bunched wires held with a cable tie](docs/images/bunch-ties.png) | ![Bunched wires under one outer jacket](docs/images/bunch-jacket.png) |

**Editing**
- Every cable is one object in its own component and timeline folder.
- **Cables panel**: lists every cable. Click one to edit its properties. Nothing changes until you
  press **Apply**, and Apply only redoes what changed (a color change is just a recolor).
- The next cable starts from the last one's settings.
- **Sample Cables** builds one of every type side by side (the picture under Cable types).
- Every entry is also an agent tool over SolidCraft's MCP server.

## Status

CableCauldron is in active development. Everything under Features works today; routes are good
defaults that you can refine by hand. It's tested with unit tests, host tests on the real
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
  until you Apply the cable again.
- **Long jobs** (a big Bunch) are discarded by SolidCraft if you change the selection or design
  while they run.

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

</details>

## Contributing

Found a route that looks wrong? [Open an issue](https://github.com/jbae-89/CableCauldron/issues)
with a picture and, if you can, the design. Odd layouts are the most useful kind.

- [src/cablecauldron/](src/cablecauldron/): the source, in Rust, compiled to WebAssembly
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
