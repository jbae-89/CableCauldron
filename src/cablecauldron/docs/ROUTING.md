# How CableCauldron routes and dresses wires

How wires are actually laid and dressed in control panels, enclosures, racks and harnesses, and
how CableCauldron's router follows it. The sources are listed at the end.

## What the trade does

1. **Into the terminal, straight out, then bend.** A ferrule goes into the terminal, and only
   its collar shows. The wire runs straight out of the termination for at least about one cable
   diameter before it starts to bend (IPC/WHMA-A-620: the start of a bend at least 1 D from the
   back of the connector). Don't bend at the point of termination.
2. **Tight at terminals, wider in runs.** A single wire breaking out to a terminal strip may
   bend at 3x its diameter where it is supported. A bundle bends at no less than 10x the
   diameter of its largest wire (FAA AC 43.13 practice). NASA-STD-8739.4A Table 7-1 sets an
   overall harness (AWG 10 or smaller) at an optimum of 10x OD and a minimum of 3x OD.
3. **Supported, never dangling.** Bundles follow structure: the back panel or mounting plate,
   walls, duct, trays, ladder rack. They are tied or clamped at intervals and must not sag
   between supports. Panels tie about every 100 mm, aircraft clamp every 24 in or less, and
   telecom pathways support every 1.5 m (TIA-569). A tie goes on each side of every breakout
   (within about 3 bundle diameters) and on the straights either side of a bend, never on the
   bend itself.
4. **Defined, square paths.** Runs go horizontally and vertically, never diagonally across the
   face. Each circuit family has one defined path from entry to termination. Use 90 degree
   transitions, and as few crossings as possible, made at right angles.
5. **Off the components.** Keep bundles off devices, heat sources and moving parts, routed past
   them on the panel rather than over them.
6. **Breakouts near the terminals, in order.** Wires run parallel in the bundle, untwisted and
   uncrossed, in the order they leave it. Each one leaves (breaks out) near its own terminal. At
   a terminal row the wires fan out with *even bends*: NASA-STD-8739.4A's preferred practice is
   "All wires dressed with even bends", and it marks one wire pulled taut and different from the
   rest as non-conforming.
7. **Drip or service loop.** Wires come down and back up into a terminal or connector, rather
   than hanging straight into it. This leaves stress relief and slack for re-termination.

## What excellent wiring looks like (photo review, December 2026)

About 370 photos were reviewed. About 130 of them showed panel interiors from panel shops'
galleries, and about 15 close-ups were studied at full size. Decent wiring and excellent wiring
differ in these ways:

1. **A duct beside every terminal row.** The duct runs parallel to the row, 20 to 40 mm from it.
   Each wire leaves its terminal straight and drops into the duct slot in line with that
   terminal. Outside the duct a wire never travels sideways; its only sideways move is a small S
   bend, short and close by the duct, when the slot is slightly off line. All travel along the panel happens inside ducts.
2. **The visible part is a comb.** Between a terminal row and its duct the wires are parallel,
   evenly spaced, equal in length and the same shape. One wire that is taut, slanted or longer
   than the rest stands out at once.
3. **Nothing crosses outside a duct.** No wire crosses another wire, a device or a terminal row
   in the open. Crossings, if there are any, are hidden in the duct.
4. **Fans are nested.** Where a group leaves one place for a row of places (a duct gap to two
   terminal rows, or a module to a row of glands), the wires form a family of offset curves. The
   wire on the inside of the turn goes to the nearest terminal, and no two cross.
5. **Open-air bundles lie flat on the surface.** On doors and side walls a bundle is tied to
   adhesive mounts every 50 to 75 mm. It runs only horizontally and vertically, with the same
   radius at every corner. Wires leave the bundle square, one at a time, in terminal order, from
   the side facing their terminal, so the bundle gets thinner as it goes. A door harness has a
   service loop at the hinge.
6. **Heavy conductors run as a set.** Large cables run straight and parallel at equal spacing,
   and they bend together.
7. **Power and control are kept apart.** They go in separate ducts or on separate sides of the
   panel, and their insulation colors follow their function.

These rules can each be checked on a wired panel, so a TESTER run can be scored:

| Check | Excellent |
|---|---|
| Wires crossing outside ducts (plan view) | 0 |
| Sideways travel outside a duct, beyond the terminal-to-slot offset | 0 |
| Overshoot: passing the terminal along the duct, then coming back | 0 |
| Rise above the surface a wire lies on (except into a raised terminal) | 0 |
| Wires into one row: slot order matches terminal order, even pitch | yes |
| Lane swaps inside a duct | 0 |
| Bends between the duct and the terminal | 2 at most |

## How CableCauldron does it

- **Ends.** A crimped end's ferrule goes into the terminal (its tube below the face, its collar
  above it). The wire leaves straight for its collar and about one diameter, then bends at its
  own bend radius.
- **Single wire (Insert): a grid search with dressing costs.** Running on the ground (the base
  plate, the chassis floor) is cheapest. Beside a wall comes next, then on top of a part, which
  is dearer the higher it is. Open air costs most, so a route leaves a terminal, drops to the
  nearest surface toward where it's going, and keeps to surfaces. It goes over a part where the
  way round on the ground is long (over a part costs 2 to 4 times the floor, so a short detour
  wins and a trip round the whole enclosure doesn't), climbing the part's side. The search stays
  inside the base's footprint (the chassis). Runs are square. A
  shortcut that pulls the route tight is taken only at one height and along one axis, so pulling
  tight never lifts it off the ground or cuts a corner diagonally. A route leaves the part its
  end is on by its nearest edge, on its own side, not across that part's top. The bend at a
  terminal may be half the run's radius; where room is short it is the one that gives way.
  Each turn costs extra, so turns are few. Running beside other cables is
  cheaper, so new wires join existing runs.
- **Built, not searched for.** A tidy route has a known shape, so CableCauldron builds it, and
  only falls back on the grid where that finds no way. Nothing about a design is assumed: ducts,
  their openings, the floor and the parts' footprints are all measured on the parts themselves.
  - **Two terminals facing each other**, near: straight across, with a soft S when they're out of
    line.
  - **In wire ducts** (`pathways.rs`). Straight out of the terminal, a soft S close by the duct,
    and square through the nearest opening the wire fits (a slot, a gap, or over the wall's top).
    A terminal uses the duct it faces. Then down onto a lane, along, and out the same way. The
    ways in and the lanes are chosen together, against the other wires as they lie. Crossing one
    costs most, then height, then length. A short run keeps by the wall it leaves by and a long
    one further in, so later wires nest with it. From one duct into the next it goes at its own
    height where the walls are open, else by the lowest opening above.
  - **Along the floor** (`floor.rs`), where there are no ducts for it. Out of the terminal, down
    to the floor both ends stand on, and along it on square tracks: by the parts' sides, and
    beside the wires already there. Never under a part, a board on standoffs included, nor past
    the edge of the plate. Where the floor's full it lies on what's there. A terminal that can't
    reach its duct straight goes along the floor to an opening. It never goes past the area
    where the parts were measured: what looks empty there needn't be.
  - **Part of each.** Where the ducts are only the long way round, a wire uses the duct it faces
    as far as that helps and goes along the floor from there, when that's shorter.
  - **Crossing** another wire is one low hump straight over it; close to a corner the wire stays
    up round the corner.
  - **Moving over.** When a new wire would cross fewer wires with one of those moved over, that
    one is laid again round it (never a harness, nor a cable broken out), unless that makes the
    two longer by more than 60 mm for each crossing saved.
- **Bunch (dress a set of wires).**
  1. The wire that comes furthest is laid first, afresh, with room beside it for the rest (one
     routed by hand stays as it is). On the floor a bunch lies a tie's thickness off it.
  2. The others follow in the order of their terminals, nearest first: each along the floor,
     touching those laid already wherever they go its way. They nest round the corners and fan
     out to their terminals in order. In a duct each keeps its own lane.
  3. Where that finds no way, a wire copies the first one's way out of its terminal and lies in
     a lane beside its run, or is laid on the grid beside the others.
- **Dress (after Bunch).** The wires' routes as drawn are walked to find where two or more lie
  touching (one touching another that touches a third counts too); a wire joining or leaving
  starts a new stretch. Over each stretch: a jacket (only where all of them run together),
  twine or a spiral wrap wound round, or bands of tape or cable ties on the straights about
  every 50 mm. A tie moves along, off a part or a wire that isn't in the bunch. The middle line of a stretch is rebuilt as lines and arcs (its straights found
  again and met at corners, each rounded as the wires turn there), so it sweeps cleanly.

## Sources

- IPC/WHMA-A-620 *Requirements and Acceptance for Cable and Wire Harness Assemblies* (Section 14,
  Securing: breakouts, restraint spacing, bend radius).
- NASA-STD-8739.4A *Workmanship Standard for Crimping, Interconnecting Cables, Harnesses, and
  Wiring* (Table 7-1 bend radii; Appendix A, wire dress).
- FAA AC 43.13-1B practice as summarised by [Aero Guide: wire installation and bundle
  routing](https://www.aircraftsystemstech.com/2017/05/wiring-installation.html).
- Photo review: galleries of [Pacific Coast Automation](https://pca-inc.com/photo-gallery/),
  [EG Controls](https://www.egcontrols.com/projects/project-gallery/),
  [Select Control Systems](http://www.selconsys.com/),
  [Innovative Control](https://innovativecontrolinc.com/services/control-panels/),
  [Acrolab](https://www.acrolab.com/custom-control-panels/),
  [Columbus Controls](https://columbuscontrols.com/gallery/) and
  [Cates](https://www.cates.com/industrial-control-panel-fabrication/custom-control-panels/), plus
  Openverse. Written guides: [control-panels.org](https://control-panels.org/procedures/wiring-best-practices),
  [Curry Controls: Wireways](https://www.currycontrols.com/controls/control-panels/panel-design/wireways/),
  [AutomationDirect: Avoid Wiring Errors](https://library.automationdirect.com/avoid-wiring-errors/),
  [Lanz](https://www.lanzmfg.com/blog/control-panel-wire-organization-tips/).
- [Panel Wiring Field Guide](https://www.dynamicrep.com/panel-wiring-field-guide);
  [Cable management for panel assemblies](https://mccpanels.com/knowledge/cable-management-panels).
- Server racks: [Cable Management: A Field Guide to Clean
  Racks](https://accesscabling.com/blog/cable-management-guide) ("never diagonally across the rack
  face").
- TIA-569 pathway support spacing, as summarised by [J-hook
  spacing](https://cables.nyc/j-hook-spacing/).
- Harness routing algorithms: [Automatic cable harness layout routing in a customizable 3D
  environment](https://arxiv.org/html/2311.09061v1). It routes on a cubic grid where a cost field
  marks preferred zones (clip-able surfaces), adds a bundling term that rewards shared paths,
  places branch points with minimum distances from terminals, and then runs a smoothing stage for
  bend radii.
