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
   bend when the slot is slightly off line. All travel along the panel happens inside ducts.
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
- **In wire ducts (pathways).** Each end takes a duct within reach of it, the pair that gives
  the shortest route (along the ducts, and out to each end at one and a half times the cost). The route
  runs along the ducts and risers with the fewest changes of duct, and the grid finds only the
  way from each terminal into its duct and, where a corner is blocked, from one duct into the
  next through their slots. In each duct the wire takes a lane in order among the wires there:
  the one that leaves first, by a wall, lies nearest that wall, so no wire crosses another where
  it leaves. If there's no room in that order, the duct is packed again and the wires that move
  are laid again. A pathway route that goes the long way round, or whose way into the duct
  wanders, is refused, and the grid's route is used instead.
- **Bunch (dress a set of wires).**
  1. The wire that comes furthest is routed first as the trunk, on the grid, with room for the
     whole bundle. That's the one whose end is furthest from where the bunch goes. Its route
     passes the other wires' terminals on its way.
  2. The others lie beside it in lanes, touching, in the order they break out. The lanes bend
     concentrically round the trunk's corners, so no wire crosses another.
  3. Each wire's way out of its terminal is a copy of the trunk wire's way out of its own (the
     same straight, the same bends, the same drop to the base). Only the straight that takes it
     sideways into its lane is longer or shorter. So every wire into one row of terminals has
     the same bends, and each drops into its lane beside the trunk's run right where it passes:
     the wires are combed in.
  4. Wires join and leave the bundle square to it, beside their own terminals. Where there's
     no straight to lengthen (coming down off a part into a row of terminals), they fan out
     over a few bends' length.
- **Dress (after Bunch).** The wires' routes as drawn are walked to find where two or more lie
  touching (one touching another that touches a third counts too); a wire joining or leaving
  starts a new stretch. Over each stretch: a jacket (only where all of them run together),
  twine or a spiral wrap wound round, or bands of tape or cable ties on the straights about
  every 50 mm. The middle line of a stretch is rebuilt as lines and arcs (its straights found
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
