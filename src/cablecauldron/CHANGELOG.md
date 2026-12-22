# Changelog

## 0.35.0

Routes are built now, not searched for (a second look at the photos of good panels, and at
wired panels straight from above). For any electronics project, with wire ducts or without:

- **In the ducts.** Each wire goes straight out of its terminal, one soft S, and square through
  the nearest opening it fits, so a row of wires combs into its duct. Openings are measured on
  the duct (slots of any spacing, gaps, a plain wall's top). Its lanes are chosen with its ways
  in and out, against the other wires as they lie, and wires nest round every corner.
- **Along the floor, where there are no ducts.** A new planner: down to the chassis floor, square
  round the parts, beside the wires already there. Never under a board or a part, and never past
  the plate's edge. A crossing that can't be helped is one low hump.
- **A wire in the way moves over** when that saves crossings.
- **Bunch** lays its first wire afresh with room for the rest, and the others lie touching it,
  nested round the corners, and fan out in the order of their terminals.
- **A tie fits under its bunch:** a bunch on the floor lies a tie's thickness off it, and
  **Dress** moves a tie along, off parts and other wires, and ties in a wire lying on top.
- **Part of the way in a duct**, then along the floor, for a terminal with no duct near it, when
  that's shorter.
- **Ducts of any make.** A riser whose duct isn't cut away for it is entered by its slots or over
  the top; ducts are joined from either side, and straight across.
- **Fixed:** a thick cable no longer climbs over the duct (W14, 18.7 mm up since `-04`); wires
  no longer pass across the front of a terminal row to reach a riser; breakout cores take the
  same planned lanes as other wires.
- **Fixed:** a route no longer goes where the parts weren't measured (in a chassis it could go
  through a part past the area looked at); small corners are no longer missed by the check.
- **Terminals at an angle.** Between terminals turned off square (a drone's 45° arms) a short
  wire goes straight across, slanted, beside its neighbor. So does a short lead between two
  boards' tops, when the way down and back up is a quarter longer.
- **Short wires that must cross hop over each other** in one low arch (crossed motor phases),
  where they used to end as straight placeholders.
- **Bunch never leaves one of its wires through another:** a wire that ends up in another's way
  is put back as it was, and the reply names the wires left as laid.
- **Fixed:** Bunch moving its first wire over could move the wire's end off its terminal.
- **Fixed:** "couldn't find where to cut": a wire SolidCraft sends no mesh of is now cut by its
  box.
- **Wires come down past the board below.** From the upper board of a stack, a wire on the floor
  now goes out past the lower board's edge before it drops, so wires from one row come down
  together.
- **Short leads from a board go straight across,** in an arch over a wire between if they must,
  where they went down to the floor and back up.
- **Fixed:** whether a wire found its lane beside the bunch's first wire was down to luck: a run
  a few hundredths of a millimeter off straight wasn't seen as one to lie beside.
- **The shorter way is taken** when one of a wire's ducts can only be reached along the floor and
  another duct would do.
- **Fixed:** Bunch moving its first wire over could put it through the edge of a board.
- **Bunch says when wires don't come together:** short leads lie side by side, as far apart as
  their terminals, and wires in a duct lie loose.
- **Dress: ties to size.** A small tie on thin wires, a bigger one on a thick bundle; one where the
  wires come together and one where they part, the rest between.
- **Dress: spiral wrap to size.** A narrow band on thin wires, lying flat where it flared.
- **Dress again and the new dress takes the old one's place,** where it was added over it.
- **Quicker:** the grid search runs only where nothing can be built. Reading the other wires'
  routes took one `document.inspect` a wire (83 in one insert); now it's one in all.
- **Fixed: a cable's cores no longer run through each other** where they part, inside the jacket's
  end or in the duct. Each core is checked against the others from the jacket on, turns off later
  than they do where it has to, and the cores are laid in another order when the first has no
  clear way (a 12 AWG field cable's three cores overlapped by up to 13 mm³).
- **Fixed:** a single wire's color is no longer the next multi-core cable's jacket color (a mains
  cable inserted after a ground wire came out with a green-yellow jacket).
- **Fixed:** a field cable goes straight through the duct's wall before it turns, where its jacket
  used to graze the edge of the slot.
- **Results:** no wire overlaps another, or a part, in the final runs of three test projects: TESTERa (a control panel, 33 wires, and again with a left riser), TESTERb (a guitar
  pedal, 16 wires) and TESTERc (a quadcopter, 25 wires). Most inserts take 1 to 20 s; the
  slowest, moving a wire over on the full panel, about a minute.

## 0.34.0

- **Name and icon protected.** The CableCauldron name and icon are now under the CableCauldron
  Brand License (`LICENSE-BRAND`), like SolidCraft's. The code stays MIT OR Apache-2.0. `NOTICE`
  lists the third-party material and trademarks.

Found by wiring a whole control panel (`TESTERa.sc`: 59 wires, every kind of termination) and
fixed.

- **Wires are laid in wire ducts.** A slotted duct or cable tray (a long open channel, found by
  its shape) is now where a route runs when it can: in through the slot between two fingers,
  along the duct, and out by the slot nearest its terminal. Before, a duct's many slots made it
  a "detailed" part taken as a solid block, so every duct was a 63 mm wall across the panel and
  routes climbed over it or fell back to the old planner (one rose 257 mm out of the
  enclosure).
  - A crossing goes straight through the wall, a bend's length either side, and is moved onto
    the slot's middle, so a rounded bend never cuts through a finger.
  - The duct's walls and floor (thinner than the router's cubes) are seen exactly.
- **Not under devices.** A gap only a few millimeters high (a DIN rail's channel under the
  devices on it, under a device's overhang) is no longer a way through. Routes kept trying it
  and used up their search there.
- **A single wire's color.** The Color picker now colors a wire with no jacket (it was hidden,
  and a lone wire could only be black, brown, red or blue). Green-yellow added to the colors.
- **Picked points on boards.** A wire picked on a pad of a circuit board (a broad face) ends at
  the pad, not at the middle of the board.
- **Spade lugs** come in square to the terminal unless a slant has much more room (a diagonal
  lead-in left no room to round its bends: the route fell back to the old planner).
- **A long route to a close row of terminals** is looked for again on finer cubes before the
  old planner takes over (coarse cubes shut the terminal in between its neighbors).
- **Wires in the way:** when one of the wires a new wire is laid across can't be laid round it,
  the new wire is planned again round all of them, instead of being laid through it.
- Insert Wire's reply says how the route was laid: `routing: {planner, length_mm, rise_mm,
  in_ducts_mm, in_ducts}` (for tests and agents).
- **Tests:** TESTER, a generic control panel (`TESTERa.sc`, built by `tools/tester/tester.ts`),
  and `TESTERa_wired.sc`, it wired. The tools that build, wire and check it run on a headless
  SolidCraft MCP server (`tools/sc/`), and its routing cases are `plugin test` cases
  (`cablecauldron/tests/tester-*.json`).
  - TESTER wired (45 wires, 91 terminals): 43 routes on the grid, 9 minutes for all of them
    (the two on the old planner: W07 and W08, below).
    0.33.0 on the first, larger panel: 17 of 59 on the old planner, 59 minutes, and 9 wires
    laid through others. The tester cases: `plugin test --require-cases` 21 of 21.
  - Left: W07, a 3-core 20 AWG field cable from a gland into the bottom duct, finds a grid route
    whose corners can't all be rounded (4.1 mm, 4.6 needed) and takes the old planner; W08, a
    jacketed 4-core cable (12 AWG), doesn't fit a duct's slot and its terminal is too close
    to bend it over the duct (the old planner's way); a route round the end of a plate thinner
    than the grid's cubes (a barrier, the backplate's edge) can graze it by a few mm³; and a
    crowded insert still lays the wires in its way again, which can take a minute or more.
- `tests/assemble-needs-cables.json` was a case for Assemble, renamed Dress in 0.28: now
  `dress-needs-cables.json`.

Then, with the owner's painted TESTER (ferrule clamps purple, solder pads blue, spade studs orange,
duct floors green):

- **Routes are hidden as they're drawn.** With many wires, a route over every one filled the
  view when zoomed out. Show a cable's route sketch in the browser to drag it.
- **A ferrule picked at the bottom of a clamp's entry hole** goes in from the hole's mouth, as
  far as its tube goes (no further than the hole is deep), its collar at the mouth. Before, it
  was pushed on past the bottom, into the part.
- **In the ducts:** where there are ducts, a wire runs in them for all but its way to and from
  its terminals; out of them, away from its ends, costs two and a half times as much.
- **Harnesses attract.** Wires that have been bunched (and dressed) are a harness: a later wire
  going their way joins it, beside it, rather than run on its own. A harness is never laid again
  to make way for a new wire (its ties would be left round nothing).
- **Loose in ducts.** Bunch lays wires side by side out in the open; in a duct each goes by its
  own slot and lies loose, the duct holding them. Dress goes only on the stretches out of the
  ducts.
- **Thin parts** (a circuit board, a barrier plate: thinner than the router's cubes) are taken
  as their solid boxes: a route no longer goes under a board and up through it.
- **DIN rails** are taken as solid: a route no longer runs in a rail's channel.
- **Settling a route onto the surface below** no longer moves it onto another cable.
- **Spade lugs** stop at the next screw: on a bus bar or a barrier strip, a lug comes in across
  the bar, not over its neighbor's screw.
- Near a stripped end of a multi-core cable, the duct's slots are sized for its cores.
- **Breakout from Insert Wire.** Ends takes one pick per conductor: pick end A, then a terminal
  for each conductor (or one per conductor at both ends), and each core goes to its own (a field
  cable's L, N and PE onto three terminals). Before, Breakout was in the code but no command
  offered it. Where the cores part, the cable comes in straight from behind the terminals if
  that's clear, else from above (down into the gap in front of a terminal strip).
- **A dressed harness is thicker by its dress**: a wire joining it lies against its ties, not
  through them; one going past keeps clear of them.
- Dress on wires that run together only in ducts says so ("nothing out in the open to dress").

Routing along pathways (the owner: "routes still going haywire", wires shooting up for no reason):

- **Pathways.** Where there are wire ducts, a wire's route is now planned along them as a panel
  is wired: from its terminal into the duct beside it (the grid finds only this short way, the
  "last mile"), along the ducts and the risers that join them (the network of ducts, its shortest
  way with the fewest changes of duct), and out to its other terminal. The grid's own route is
  still tried should that one not pass its checks. Insert Wire's reply says `planner: pathways`.
- **Lanes in the ducts.** In a duct a wire takes a lane free along its stretch: across the floor
  first, then a level up on the others, so wires lie beside and on one another there rather
  than through. (Letting them pass through each other in ducts was tried: 39 pairs overlapped.)
- **No more routes through the air.** The old fallback planner (slanted lines climbing over
  everything: W26 to z 314, W31 to z 180) is gone. When the grid's routes all touch another
  wire, the best of them is taken; when there's none at all, a straight placeholder between the
  ends, and the reply says to route it by hand (planner `placeholder`).
- **Breakout:** each core's run is planned the same way (it used the old planner: W12's blue core
  climbed). A multi-core cable broken out with a duct on its way comes straight into the duct
  from its other end (a gland), through a slot it fits, else where the duct's teeth are broken
  off for it (cut, its width, down to the slots' bottom), and its jacket is stripped at the
  duct's middle; the cores run on along the duct to their terminals.
- `route.check` (SolidCraft's cable route check) was looked at for the tests: it needs a motion
  study or a joint, so it doesn't check a panel's wiring.
- Dual licensed under MIT or Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
- **Tests:** `tools/tester/paint.sh` reads TESTER's painted faces into `terminals.json` (a
  TypeScript `run_script`, `terminals.ts`); `wires.json` lays 35 wires on them with a Bunch and
  a Dress between (`tools/sc/wire.sh` takes those steps too); `tools/sc/together.ts` measures how
  much of a wire runs with others.

Neat wiring (the owner's review of `TESTERa_wired-04`, pink lines where the wires should have gone):

- **The jacket is stripped inside the duct.** A field cable split in a duct ended its jacket
  24 mm back from the split (the default jacket strip), outside the duct's wall. Its jacket now
  runs in to 2 mm from the split, near the duct's middle, and comes in level with its gland.
- **Broken-out cores in order.** In the duct each core takes its own lane along the floor to
  beside its terminal: the core whose terminal is nearest takes the lane by the wall they leave
  through, the next the lane inside it, and so on, so each leaves the duct before the next
  one's lane passes and none crosses another. Each goes across at the jacket's height to above
  its lane, then straight down onto the floor. Cores laid already are in the next one's way.
- **Other wires keep off breakout cores.** A cable's cores' runs are kept with it, and later
  wires keep clear of them as of any cable's route (in `TESTERa_wired-05` nine pairs of wires
  were laid through W12's and W13's cores).
- **Round other wires, not over them.** Out on the panel, a route pays more to pass over or
  under another wire, so it goes round it where it can; much more to pass over where another
  wire goes into its terminal (W31 ran across the pads W25 and W26 were soldered to). In a duct,
  where wires lie loose over one another, crossing costs nothing extra, and other wires there
  aren't widened for a corner's cut.
- **A route beside a harness** is taken only when it's square (a slanted near-kink one made
  SolidCraft's split fail on W35).
- **Tests:** `tools/sc/mcp.sh` keeps the headless server running when it's the AppImage's
  `solidcraft-cli` (which stops with the script that started it).
  - `TESTERa_wired-06`: no wires overlapping, none into parts (`-04`: 4 pairs).
  - `TESTERa_wired-07`: one pair (W12 and W32), W35 failed (the beside route, fixed).
  - `TESTERa_wired-08`: 33 wires, none overlapping, none into parts, 406 s for all of them; rise
    0 on all but W14 (18.7 mm), W11 (8.5) and W20 (4.2). `plugin test --require-cases` 20 of 20.
  - Left: W14 (a 2-pair cable, 8 mm bend) comes into the narrow bottom duct beside W13's cores
    and can't turn down onto the floor in what's left, so it goes over the duct; W20 runs past
    X3 and back into it; Dress D1 finds W22-W24 together only in the ducts (nothing to dress).
  - The plan entry's grid map (`map_at`) is drawn from the search box that holds the point.

Excellent wiring, not just decent (a review of about 370 photos of panel shops' work; the rules
they follow are in `docs/ROUTING.md`, "What excellent wiring looks like"):

- **Graded.** `cargo run --example grade -- OUT.replies.jsonl` scores a TESTER run against those
  rules. It reports wires crossing outside and inside the ducts, the detour into and out of
  them, bends outside them, and rise. Insert's reply now carries its route (`routing.pts`) and
  the ducts it was planned among (`routing.ducts`).
- **Wires in order in a duct.** A wire's lane in a duct is chosen among the wires already there,
  so that none crosses another where it leaves. The one leaving first, by a wall, lies nearest
  that wall. When there's no room in that order, the duct is packed again and the wires whose
  lanes moved are laid again in their new ones (a harness, and a breakout's cores, stay put).
- **Pathway routes win far more often.** Planned alone, 15 to 18 of TESTER's 33 wires now
  follow the ducts, up from about 7. Earlier, most were refused and the grid's own route was
  taken. The causes, now fixed:
  - A lane was tested against other wires' points, not their lines, so a long straight along
    the duct looked free and the route ran into it.
  - A riser listed before the duct it joins was never joined to it ("no way between its
    ducts"), and a riser beyond the window round the wire's ends wasn't seen at all.
  - Running back on itself where the wire came in by a slot just past its lane's start, steps
    up and down too short to bend round, and a jog right after a terminal's short lead. These
    are now made where there's room: drop first, then along; a gentle slope; the jog half way
    down.
  - Turning into a riser at the floor went through the wires between, or through the duct's
    wall. The turn is tested, the lane taken is one clear of the wires it crosses, and the grid
    finds the way through the walls' slots when the corner is blocked.
- **Each end takes the duct that suits the whole route**, of those within reach (a terminal row
  has a duct above and below), with the way out to each end costing one and a half times the
  way along a duct.
- **No long way round.** A pathway route more than 1.8 times the square distance between its
  ends (plus 120 mm) is refused: two terminals near each other by different ducts are wired
  directly (W04 had gone 1256 mm round the panel). So is one whose way into the duct wanders
  (more than three times its square distance, plus 60 mm).
- **Boxed in by a wire on its own terminal:** it's no longer laid through that one as if it
  weren't there (W31 through W13's and W14's runs). A pathway route through other wires is the
  last resort, after the grid's least bad.
- **Tests:** graded TESTER runs, `-10` (before) and `-22` (after):

  | | `-10` | `-22` |
  |---|---|---|
  | Wires overlapping, into parts | 0, 0 | 0, 0 |
  | Wires on pathway routes | 7 | 12 |
  | Wire pairs crossing outside ducts | 53 | 50 |
  | Wire pairs crossing inside ducts | 58 | 63 |
  | Detour into and out of ducts | 638 mm | 716 mm |
  | Bends outside ducts | 156 | 167 |
  | Rise, all wires | 31.4 mm | 28.3 mm |
  | Time, all inserts | 466 s | 590 s |

  `-21` and `-22` gave the same results. A duct was re-laned three times (W20: two wires
  moved; W22: three, which took 164 s). `plugin test --require-cases`: 20 of 20. Unit tests: 115.
  - Left: TESTER has risers only on the right, so wires between terminal rows on the left go
    across the panel on the grid (a real panel would have a riser there too). W14 still goes over
    the duct (18.7 mm). W22–W24 lie together only in the ducts, so Dress D1 has nothing to
    dress. The crossings inside ducts include wires at different levels, which is fine; the
    grader doesn't tell them apart yet.

## 0.33.0

- **Fixed: Insert failing with "solid.split_body failed … the intersection loop is left open"**
  (the owner: WAGO_C to a supply screw). Near the screw the route looped round and crossed its own
  way in, so the strip's cut met a body that cut through itself. A route that runs into itself
  is now refused before it's built, and the next one tried (Insert and Bunch).
- **Bunch:**
  - Never stacks a wire on another (the "on top" lane is gone).
  - Moves the trunk wire over when there isn't room beside it for the others on their side
    (red laid close along the WAGO column left no room for blue and gray): its run is shifted
    by whole lanes, its ways out of its terminals carried over with it, and it's laid again.
    Gray now lies on the far side of blue, in the order of their screws.
  - Takes off any dress already on the wires it lays again (old ties got in the way and were
    left round nothing).
  - A wire leaving the run for its terminal branches off square where there's room for its two
    bends.
  - Up out of the run, across and down into a terminal on top of a block: only as high as the
    strip and one bend need (Cable 2 into WAGO_B was 16 mm up; now about 8).
- **Dress, rebuilt:**
  - **Spiral wrap** is a flat 5 mm band, wound tight round the wires (it follows their outline:
    flat over a row of wires), one piece along each run.
  - **Threading** is lacing: one cord along the top, pulled tight to the wires, with a lock
    stitch (round the bundle once and over itself) at intervals.
  - **Ties** are a flat strap pulled tight round the wires where they lie together, a rounded
    head on top and the strap's cut tail out of it; none where the wires have already spread.
  - Both wraps go round bends a little wider than the wires (as a wrap is pressed round them);
    one too tight for them is left bare, and the reply says so.
- **Construction planes and sketches no longer left showing.** SolidCraft 0.53 throws away a
  plugin run's sketch and plane hides when it takes the run's result (`Session::accept_computed`
  keeps hidden bodies and folders only). The plugin now hides each cable's (and dress's)
  Sketches and Construction folders, which SolidCraft keeps.
- **Tests:** 60 of 62 cases build (as 0.32), 54 routes break a rule (0.32: 61), 2% faster. Two
  socket cases now take the fallback planner: their grid routes passed through themselves
  (built in 0.32, but a cable through itself). The owner's PDU: Bunch 1, 2, 6 moves red 2.4 mm over
  and lays blue then gray beside it in screw order; ties, threading and spiral wrap build on it.
  Spiral wrap is made in pieces (a straight every 3 turns, a bend every 15 degrees) that meet
  flush; on thin wires a small step can show where two meet.
- **Box select** (SolidCraft): its 0.53.0 fix takes a 3D sketch's lines only with no dialog
  open, and never their corner points. Bug report: `docs/solidcraft-bug-box-select-3d-sketch.md`.

## 0.32.0

- **Routes keep to aisles, not gaps.** A short narrow passage between two parts (the gap between
  two terminal blocks in a row) now costs extra, so a wire leaves its block toward the aisle it
  runs along instead of going down between the blocks. Long corridors (aisles, the space along a
  row or a wall) are unaffected, and a wire's own terminal (between the barriers of a screw strip)
  is exempt. This works from the parts' shapes alone, on any design.
- **No dips by a raised terminal.** Near a terminal well up off the floor (on top of a block or a
  supply), the floor is no cheaper than the air, so a wire comes to it across at its height
  instead of dropping to the floor beside it and climbing back up.
- **Cables beside each other only count as "together" on a surface.** Hanging in mid-air next to
  another cable's loop is no longer cheaper, so new wires stop hugging other wires' hooks.
- **A wire on the same block as another no longer goes through that wire's loop.** Only the other
  wire's stub right at the terminal is ignored (it was ignored for about 55 mm, so a new wire could
  cut through its loop and then had to bump older wires out of the way).
- **Bunch:**
  - A wire whose terminal faces along the trunk (two sockets on one wall) drops into its lane
    beside the trunk straight after leaving its terminal, and runs with it.
  - It leaves the lane square under or beside its own terminal: up, across, and down into a
    terminal on top of a block (Cable 2 into WAGO_B).
  - Where the last run into a terminal is short, the two bends there share it evenly instead of
    the one by the terminal giving way first and becoming too tight.
  - A wire joining the bunch just before it climbs a part has room for its bends: its lane's
    climb is offset toward both runs it joins.
- **Tests:** 60 of the 62 cases build (0.31: 59), 42 on the grid; the spade-pairs jacket case now builds. On the owner's PDU, his six cables replayed: each Insert keeps its own route, with no
  re-lays. Bunch 4,5,6 lays 5 and 6 dressed beside 4, side by side down the aisle and across the
  supply. Bunch 2,3 lays Cable 2 down beside Cable 3 to WAGO_B. Ties wrap all three supply wires.

## 0.31.0

- **Routes take the short way across, at each terminal's own row.** Wires from the WAGO blocks to
  the supply's screws go down the aisle and straight across the supply's top at their own screw,
  not along its far edge or round its far end on the floor. (The space over a terminal strip
  counted as "over the wire's own part" and cost three times as much, so routes went round it;
  a wire's own way back over its terminal is now exempt. Climbing a part's side in mid-air also
  costs more, so routes no longer climb beside a tall part early and cross the gap in the air.)
- **No more slanted shortcuts near the ends**: cutting a loop by a terminal now goes square, in
  steps along the axes, never on a diagonal (Cable 1).
- **Bunch keeps the wires touching, side by side, until they must leave for their terminals.**
  - The trunk wire stays as Insert laid it (laying it again for the whole bunch's width sent it
    the long way round, by the walls). Its corners are saved with each new cable, so Bunch lays
    the others beside its real corners (older cables: read back from the drawing).
  - A wire whose terminal isn't in a row with the trunk wire's is laid on the grid kept beside the
    wire laid before it on its side, at the same height (side by side, never stacked on it), then
    moved in to touch it. Where it must leave for its terminal it eases off on a slant.
  - The wires are laid from the trunk outward, each side in turn, so none crosses another.
  - A lane beside a run that climbs a part's side stays beside it on the floor, up the side and
    across the top.
- **Dress**:
  - Spiral wrap and threading are even all the way: straights are wound with exact coils, and
    round the bends the wire is swept square to its helix (it was swept at a slant, so its
    thickness came and went).
  - Ties and tape go round every wire where they sit, sized to them there, spaced evenly along
    the run. Wires up to 4 mm apart count as running together.
- **More resources**: the plugin asks for 4096 MiB of memory (the most a SolidCraft plugin can
  have: plugins are 32-bit WebAssembly, so 16 GB isn't possible) and 10x the computing (fuel).
  Install it again and allow the request.
- **Fixed: Insert failing with "timeline.delete failed: the tool does not split the body"** when
  a new wire was boxed in by one laid before (twisted pairs into spade terminals): the wire in its
  way is now laid again round the new one *before* the new one is built, so nothing built after
  it is disturbed.
- **Jacket** over wires that turn too tightly together for it is made in pieces either side of
  that bend (it was refused).
- **Tests**: 59 of the 62 cases build, 41 on the grid, 11% faster. The owner's PDU (his six cables
  replayed): Cables 4-6 go down the aisle and across the supply at their own screws; bunched,
  they run touching across the supply and fan out to the screws; ties wrap all three.
- **Known issues**:
  - Bunch 2,3 (C14 to WAGO_B/C) leaves Cable 2 on its own route: the trunk (Cable 3) runs low out
    of its tab and Cable 2 stays high.
  - Bunched wires that join where the trunk climbs a part early (Cable 6) join it on top of the
    part, not on the floor.
  - Dress still finds nothing on the YWP socket pairs, and a jacket needs all the wires together.

## 0.30.0

- **Bunch never makes a wire worse.** A wire Bunch can't lay with the others (it would take the
  old planner's way, high and slanting) is left as it was, and the Bunch goes on with the rest.
  Each wire's own faces to run along are set aside while it's bunched (the bunch's way decides),
  and an end with no way of its own out (a fan's face) takes the trunk wire's.
- **Fixed: "The design, editing context or plugin settings changed while the plugin ran"**, and
  Bunch seeming to hang. A route that couldn't be found was tried again and again (each gap,
  each grid size, finer and coarser, with tighter bends), so a Bunch could run for minutes;
  SolidCraft throws a long run's result away if anything changes meanwhile (even a click that
  changes the selection). Each route now has a fixed amount of search (about a minute at most,
  usually seconds), and gives up on what it can't find instead of grinding on.
- **Wires sharing a terminal** (the three fan pairs on one screw) no longer block each other's way
  in: a wire already on that terminal is beside the new one's way in, not in it. And a new wire
  laid as if the others weren't there no longer refuses because one of them shares its terminal.
- **A loop by an end is cut across**: coming off a socket's tab boxed in by its neighbor, down
  into a block close by, the route went round a loop to make room for square bends (Cable 1);
  now it comes straight off the tab and down, where that's clear.
- **No more slanting shortcuts over the parts**: a route the grid had laid properly could be
  swapped for a shorter "direct" one slanting over the terminal blocks (Cable 2). A direct route
  is only taken now when it's square and no higher.
- **Every cable's component at the top of the design**, whatever component is active when it's
  made (Cables 5 and 6 had landed inside "Unnamed").
- A wire laid again round a boxed-in one is left as it was if it would then take the old
  planner's way.
- **Tests**: 59 of the 62 cases build (0.29.0: 58), 41 of them on the grid (35), 6% faster.
- **Known issues**:
  - Bunch still doesn't lay jacketed pairs, the C14 socket's wires, or wires that share only a
    short stretch (fans on either side of their screw) together: it now leaves them as they were.
    Dress then finds nothing to dress there.

## 0.29.0

- **A wire boxed in by one already there gets its route, and the other goes round it.** When a
  new wire can only take the old planner's route because a wire laid before runs right across
  its way out of its terminal (the C14's earth tab, the wire from the next pin dropping down the
  wall in front of it), it's planned again as if the others weren't there; if that gives it a
  proper route, it's laid there and each wire in its way is laid again after, round it. (Not
  when the wire in its way is on one of its own terminals: they'd want the same place.) So the
  order wires are made in matters much less.
- **Bunch: wires join the run on top of it** where they can't lie beside it: coming down from a
  row of terminals close to the run, a wire's way out (a copy of the first wire's) has too short
  a straight across to bend in beside the run. It then lands on the run instead (on top where
  the run lies on a surface, out from the wall where it climbs one), or else lies on its far side.
  Each copied way out now also keeps the first wire's own bends at its corners (not the usual
  bend radius), so every wire into a row of terminals really has the same bends; and where the
  first wire's way to its terminal is a straight drop, the copy gets a square straight across to
  its own terminal instead of a slant.
- **Bunch starts faster** where the whole bunch's width doesn't fit: three tries at it, not ten,
  before the first wire is laid at its own width.
- **Routes that keep meeting parts** are planned again on finer and coarser grid cubes before the
  old planner's way (as routes whose corners couldn't be rounded already were).
- **Dress** counts wires a few millimetres apart as running together (a tie or tape pulls them in),
  and says how near each two come when it finds none. A jacket may go round a bend a little
  tighter (to 1.1 times its own radius: it's drawn as lines and arcs).
- **Tests**: 58 of the 62 cases build (0.28.0: 58), 4% faster. Every insert and every Bunch
  builds; "not together" breaks down from 21 to 19.
- **Known issues**:
  - Bunch still doesn't lay jacketed pairs, or the C14 socket's three wires, touching along their
    run: a pair's bends (7 mm) don't fit beside the first one's way out of its terminal, and
    on top or beyond it they often meet it at the far end. Dress then finds nothing they share
    (the 4 failing test cases).
  - A wire laid again round a boxed-in one keeps to the wall above it (Cable 5 runs along the back
    wall over Cable 6, then down into its block), not on the floor beside it.

## 0.28.0

The workflow is **Insert** the wires, **Bunch** them, then **Dress** them.

- **Dress replaces Assemble.** After Bunch, Dress holds the wires together where two or more run
  side by side, and stops where a wire leaves (and starts again where wires meet). Pick:
  - **Jacket**: one outer jacket over the run they all share: one cable there, each wire keeping
    its own insulation.
  - **Threading**: twine wound round them.
  - **Tape**: a band of 1/2 in electrical tape about every 50 mm (**Spacing**).
  - **Ties**: a cable tie about every 50 mm, its head on the side away from the surface.
  - **Sleeve**: helical spiral wrap.
  Dress reads the wires' routes as they are (it no longer bunches them itself). Each dressing is
  its own component in one history folder. Scripts calling `assemble` get a Jacket.
- **Fixed: Bunch failing with "Control Net doubles back"** on a wire with a Run along face. The
  route between a wire's leads is drawn as one smooth spline, and where its straights were short
  the spline turned tighter than its planned bends: tighter than SolidCraft can sweep the cable
  round. Such a route is now drawn as planned, in lines and arcs.
- **Fixed: a wire flying high and diagonally** when the grid's route had a corner it couldn't
  round: the grid now tries again on finer and coarser cubes (which put the corners elsewhere)
  before the old planner's way. Cable 1 on the PDU (to the supply, along the heat shield) now
  goes down to the floor, along the aisle and along the shield's edge.
- **Bunch: each dressed wire keeps its straight out of its terminal.** A dressed wire's first
  bend could start right at its terminal, its strip cut then in the bend ("couldn't tell which
  piece to cut"). Its end corners now narrow as a single wire's do, and a dressed or lane route
  whose strip would still land in a bend is not used.
- **The `plan` command is gone** from the installed plugin (it was for tests only).
- **Known issues**:
  - The earth tab's wire on the C14 socket, made after the wire from the next pin (which drops down
    the back wall right in front of it), has no room to turn out and takes the old planner's
    route. Fixing that needs an earlier wire re-routed when a later one is boxed in.
  - The Bunch's first try at the whole bunch's width costs about half a minute where it can't fit.
  - Bunch still doesn't lay jacketed pairs, or the C14 socket's three wires, touching (each is
    routed on its own beside the others, a few millimetres off): Dress then finds nothing they
    share and says how near each two come. Single wires to a row of terminals bunch and dress.
- **Tests**: 58 of the 62 cases build; the 4 that don't are Dress on those bunches (above).
  Every Bunch builds, 9% faster than 0.27.0's set.

## 0.27.0

- **Bunch no longer lifts wires into the air.** The trunk (routed as wide as the whole bunch)
  could slip through a chassis wall thinner than a grid cube, find a "route" outside the box,
  and after every try failed, fall back to the old planner, which flew the wires up and
  diagonally (to z 73 on the PDU) and dressed the rest along it. Now:
  - routes are searched only inside the base's footprint (the chassis), never round its outside;
  - a trunk that doesn't fit at the bunch's width goes at its own (the others lie beside it),
    instead of falling back.
  On the PDU, the three wires from the WAGO blocks run together down the aisle, along the
  supply's top edge and into its screws, whichever order the cables were made in.
- **Routes go along things, not the long way round or over everything.** Over the top of a
  part cost far more than the floor (11 times, 35 mm up), so a route would rather crawl round
  the whole enclosure than run along a part's edge. It's now 2 to 4 times: the floor first,
  along walls and part edges next, a detour only where it's short. Cables from the WAGO blocks to
  the supply now run down the aisle beside them, in any order made.
- **No route with full bends: tried with a terminal's tighter bends** before falling back to
  the old planner.
- **Spade lugs: the cable leaves the boot straight** for a diameter before it bends (IPC/WHMA-A-620),
  so the jacket ends on the straight, not in the bend with the insulation showing. (Regressed in
  0.25.0.)
- **Fixed: a spade end re-laid from a cable's saved ends** stood the lug on end with the cable
  coming down onto it (its way in along the face was taken for the face's normal).
- **Fixed: "no radial sector of the edge"** when a crimped wire's strip cut fell in the bend
  by its terminal: a route whose end straight is too short for the ferrule's strip is no longer
  built (the next way round is taken). Tidying up a long cable piece's shape after a cut also
  asks for a coarser mesh (a finer one was more than SolidCraft sends a plugin, which ended the
  run).
- **American spelling and terms**: color, gray, purple (was violet), center, ground (was earth),
  checked. Saved settings using the old names open with the new ones.
- **Tests**: 61 of the 62 cases build (0.26.0: 60), 9% faster.
- **Known issues**:
  - Deleting a cable still leaves its folder in the History, empty. SolidCraft gives a plugin no
    safe way to tell which folders exist (asking about one that's gone ends the run), so it
    can't tidy them; reported upstream with a sample design.
  - One test bunch (three spade wires) fails in SolidCraft's kernel (an insulation sweep).
  - A socket tab boxed in by a cable made before it (the C14's earth tab with the wire from the
    next pin running down the wall in front of it) still takes the old planner's route.
  - Bunch tries the trunk at the bunch's width first; where that can't fit, the try costs about
    half a minute before the trunk goes at its own width.
  - The last wire of a bunch into a row of spades can land in its boot at a slant.

## 0.26.0

- **Memory and time: CableCauldron now asks for 2 GB and more time when installed** (up from
  64 MiB). Bunch could stop with "needed more than the 64 MiB of memory allowed". Install the
  plugin again and allow its request (or raise *Max plugin memory* in Preferences › Plugins).
  It uses the room for a finer routing grid: cubes about a third the size they were, so routes
  fit through the gaps between terminals, pins and parts that the coarse grid shut.
- **Routes keep to their own side.** A route leaves the part its end is on by its nearest edge,
  on its own side, instead of crossing the top of the part (over its other terminals) to the far
  side. Routing over a part an end is on now costs three times as much.
- **Fewer routes fall back to the old planner** (the one that flies high and diagonally):
  - A terminal's way straight out is kept open: a check that found the route touching a
    neighbor could shut it, and then the route had no way out at all.
  - A terminal boxed in just past its tip (a socket tab pointing at the next tab) may turn
    sooner, at the tighter bend a terminal allows.
  - The bend at a terminal gives way first where the run to the next corner is short, so the
    next corner keeps its full radius; the route no longer has to go a long way round to make
    room for two full bends.
  - A route that ends at a lug coming in on a slant keeps room for that bend too.
  - When a fine route keeps meeting small features (screw bosses on a floor plate), it is found
    again on coarser cubes rather than given up.
- **Runs stay square.** Pulling a route tight could cut a corner diagonally across the floor or
  over a part (into a screw terminal, say); now it only removes detours along one axis.
- **Bunch: back over the heat shield.** The trunk (routed as wide as the whole bunch) ran out of
  search on the finer grid and fell back to a route that went the long way round or flew high.
  It now searches further on a finer grid; on the PDU, wires from the three WAGO blocks to the
  supply's screws go down, along the aisle and over the shield together. A trunk that can't fit
  at the bunch's width is tried again at its own.
- **Bunch picks the right trunk** from a row of terminals all about as far away (the C14
  socket's pins): the wire whose other end is furthest, not one picked by a few millimeters.
- **Fixed: changing a cable's color changed only part of it.** The pieces a strip cut leaves
  (when a wire turns back past its terminal) kept their old color. They now take the color of
  what they were cut from, including on cables made with 0.25.0.
- **Fixed: a run reported a failed `model.mesh`** (a mesh too big to send, which it had already
  handled by asking for a coarser one) instead of the real reason it failed.
- **Faster**: the test set's 62 cases take 29% less time; the slowest bunches about half.
- **Known issues**:
  - Two of the 62 test cases fail inside SolidCraft's kernel when a strip is cut (`solid.split_body`:
    "no radial sector of the edge"); which ones depends on the route's shape (spade lugs).
  - Bunching the three wires from the C14 socket to the three WAGO blocks: the earth pin's wire
    can be shut in by the wire before it, which runs down the back wall in front of it, and it
    then takes the old planner's route.
  - A Bunch with three or more pairs takes up to five minutes.

## 0.25.0

Routing reworked to follow how wiring is dressed in panels, racks and harnesses: see
`docs/ROUTING.md` for the practice it follows and its sources.

- **Ferrules go into their terminals.** A crimped end's ferrule tube is pushed into the
  terminal, so only its collar shows. The wire then runs straight for its collar and a little
  more before it bends. It was standing on the terminal face, its whole ferrule and more above
  it before it could turn.
- **Routes keep to the base.** A route drops off its terminal to the nearest surface and runs
  along the base plate or chassis floor. It goes over a part (climbing its side, along its top)
  only where there is no way round on the base. Open air and the tops of other parts cost far
  more than the base, and the higher, the more. Pulling a route tight never lifts it off the
  base or over a part.
- **Routes lie on what they run along**, tied down rather than floating a grid cube above it:
  each stretch along the floor, or over a part it must cross, is lowered onto it.
- **A face picked to Run along is a place the route must go**, not just a preference.
- **Bunch dresses the wires**: down off their terminals to the base, along it side by side in
  their terminals' order, and back up. The trunk is now the wire that comes furthest, and its run
  passes the others' terminals. Every other wire's way out of its terminal is a copy of the trunk
  wire's (the same straight, the same bends, the same drop), lengthened or shortened sideways to
  land in its own lane beside the trunk right where it passes: combed in, with even bends at a row
  of terminals. Where there's nothing to lengthen, it fans into its lane over a few bends.
- **Assemble keeps each wire as it is** and adds an outer sleeve: the wires are dressed together,
  touching, and a black sleeve is swept over the run they all share. It used to replace them with
  a new multi-conductor cable.
- **Fixed: sweeps SolidCraft refused** ("control net doubles back", "almost kink"):
  - every bend is now at least the cable's full width (a flat cable's too, bent edgeways);
  - two bends always keep a little straight between them;
  - the corner by an end narrows only as far as that allows.
- **Fixed: strip cuts inside a bend** by recessed socket pins.
- **Fixed: stripping a wire that turns back past its terminal** (up out of it and down to the
  base). The strip's cut also crossed the wire further along, and SolidCraft could refuse joining
  those pieces back together. They're now kept as pieces of the same wire (each looks like what
  it was cut from). Each cut finds the piece it's really in by its shape, and one already cut off
  (two ends at the same height) is removed as it is.
- **Fixed: "the tool does not split the body"** on a jacketed cable whose jacket strip ended
  exactly where its straight lead meets its first bend: the cut moves half a millimeter into the
  bend.
- **Fixed: a misleading error.** When a run failed, it could report an earlier command the
  plugin had already handled (a mesh too big to send) rather than what failed.
- The plugin asks SolidCraft for more computing (fuel), for Bunch and Assemble on thick cables.
- **Fixed: routes went under the chassis** and back up through its floor.
- **Fixed: long jacketed routes stopped with "used all its fuel"**: the grid search is cheaper and
  its retries are capped.
- **Known issues**:
  - Two of the 62 test cases still fail inside SolidCraft's kernel: a jacketed pair with a spade
    lug (its jacket sweep) and a 2-core 12 AWG jumper between spades.
  - Thick multi-conductor cables (12-16 AWG, wide bends) and socket pins that point away from
    the run still often take the older planner, which goes higher and further round.
  - Bunching wires that go to different blocks (the sockets set) is still untidy.
  - Bunching spades and pairs is less even than single wires.
- **Tests**: `tools/gen_cases.py` makes 62 cases from the pdu chassis covering every setting
  (cable type, gauge, color scheme, jacket color, flat and round, twist, bend, terminations at
  each end, strips and leads, Run along, spades, Bunch and Assemble). `tools/route_matrix.py`
  checks each build against what was asked (conductors, insulation colors, jacket and its color,
  gauge by measured copper, ferrules, spades, solder, the sleeve), and each route against the
  rules: high, loops, doubling back, far round, not together, sticking out over its terminal,
  dangling (unsupported), and uneven bends within a bunch. `--plan-only` checks routes in about
  3 s a case through a hidden `plan` entry. `tools/route_shots.py` draws plan-only routes into the
  design for the pictures.

## 0.24.0

- **Bunch lays a real bundle.** The trunk is now the wire in the middle of the bunch, routed
  square on the grid with room for the whole bundle (it was the longest wire's own route, often
  a straight diagonal). The others lie beside it in their terminals' order, leave their ends
  straight and turn square into their lanes, and leave the bundle over their own terminals
  (lanes no longer follow the trunk wire down into its terminal or round its spade). Fixed:
  lanes swapped sides at the trunk's first turn, crossing over it. Where a wire can't reach its
  lane straight (a socket pin pointing away), the way to its lane is found on the grid.
- **Faster routing.** Whether the route meets a part is answered from the part's mesh
  (`model.mesh`, milliseconds a part) instead of asking SolidCraft point by point (up to a
  second or more a call on detailed parts); points the mesh can't settle are still asked
  exactly. (Detailed parts are still kept clear of as their boxes away from the wire's own
  ends: over a perforated cover, not threading its holes.)
- Route tests: `tools/route_shots.py` renders each case from above and in 3-D, each cable in
  its own bright color, with a contact sheet, to judge routes by eye.

## 0.23.0

- **Cables run together.** A new wire whose ends are both near an existing cable is tried
  lying beside it (as Bunch lays them), and its routes are weighed by length less a credit for
  what runs beside other cables: on the pdu, blue to the 12 V terminal now lies beside red for
  98% of its length (was 0-39%), and is shorter. Pulling a route tight no longer pulls it off a
  stretch beside another cable, and it may sit closer to them.
- **The Cables panel is just the list**: Edit... (the Cable dialog, whose dropdowns work),
  Refresh, the cable and its length, and the list. The Settings, Sizes, Ends and Shape tabs and
  Apply/Discard are gone (the dialog does it all).
- **Picking a cable in the list**: its first column, Pick, is blank: a click there always takes
  (SolidCraft 0.51 lets a click on a cell's text select the text instead; fixed in its next
  release). Double-click a row to open Edit... on it; or select the cable in the model.
- Route tests: 25 cases (a wire laid after another to the same terminal block added), all made.

## 0.22.0

- **Settings that don't apply aren't shown.** A terminated end's strips and straight lead are
  set by its termination: Insert Wire hides them once Terminate is ticked, the Cable dialog
  while End A/B isn't "Not terminated", and the panel says they're not used.
- **Fixed: "it used all 256 host calls"** changing a cable from the Cable dialog (Edit...): it
  now runs as a job, as Insert and Apply do (SolidCraft allows a plain command 256).
- **Spade lugs are built on the cable's own end** (they were a separate run from where the
  cable stopped, its insulation bare for 12-26 mm): the copper ends inside the barrel, the
  insulation goes into the boot, and the jacket stops 0.5 mm short of the boot. The lug sits
  round the screw nearest the point picked, the wire in from the side with the most room.
  The Cable dialog's End A/B shows Spade lug too.
- **Short jumpers**: a direct route is taken only when each end's strip lies on its straight
  part, and its leads can run out up to six bend radii for a small loop; a 12 AWG spade jumper
  between neighboring screws is a 38 mm loop (it failed, or went 114 mm round).
- Route tests: 24 cases, all made; only the yellow/white/purple bunch (three different blocks)
  breaks a rule. Spade wires are shorter (275, 192, 224 mm; were 348, 238, 276).

## 0.21.0

- **Set strips on terminated ends** (the user's strip lengths aren't used there for now):
  solder, 1 mm of copper showing and the jacket 1.5 mm further back; ferrule, 0.5 mm of copper
  showing above it and the jacket 2 mm back; spade, the insulation into the boot and the jacket
  2 mm back. A single wire no longer has its jacket cut back ~11 mm (that was the fan-out room
  several conductors need).
- **Less slack**: the straight out of a terminated end is only as long as its strips and the
  start of the first bend (it carried a margin of 1.5x the cable's size before).
- **Direct routes first**: out of each end and straight across, or out a little and round in a
  small loop (a jumper between neighboring terminals), whichever clears everything and is
  shortest; the grid only when none does. 90 degree turns are no longer needed.
- **Spade lugs sized to the screw** they go on (a 12 AWG wire on a small terminal no longer gets
  a huge lug), and 1 mm narrower.
- **Bunch**: the wires lie side by side in the order their terminals are in (red, blue, gray),
  so they don't swap over; trunk corners are taken from the trunk's final route, whichever way
  it was planned; a wire that can't lie beside the trunk is routed on its own, pulled tight
  (not along others' lanes, which could take it far out of the way). On the pdu: red, blue and
  gray to the 12 V terminal's spades, 83%, 99% and 93% of their length together.
- Route tests: 24 cases (a spade bunch and a 12 AWG jumper added): all made; 4 routes break a
  rule (the yellow/white/purple bunch, whose wires go to three different blocks, and one high
  spade route).

## 0.20.0

- **Routes are pulled tight.** The grid search now only decides which way round things a cable
  goes; the route is then pulled straight from corner to corner wherever the cable (at its size,
  with room to round its bends) clears everything, its ends still leaving their faces square.
  No more steps down to a surface and back up, U-turns over the heat shield or wandering: the
  pdu test wires are up to 40% shorter (yellow socket to its block 62 -> 37 mm; white socket to
  the 12 V terminal 464 -> 326 mm), none loop, and every one is laid on the grid (none fall back).
  Length counts most now; surfaces are only a little preferred.
- A cable's end whose way straight out is blocked (a socket's housing, a neighbor) may turn at
  once instead of failing over to the old planner.
- **Fixed: "sketch.arc3d failed: the three points of a 3D arc must ... not be collinear"**: a
  bend of under 2 degrees is no longer drawn as an arc, and any arc too flat to draw is drawn
  as a straight line.
- **Spade lugs**: the tongue runs out past the terminal's edge; an insulated **boot** (red,
  blue or yellow by size, as insulated lugs are) covers the barrel and the wire behind it,
  lifted clear of the face so it doesn't clip the terminal.
- **Bunch** lays the longest wire as the trunk, pulled tight, and the others beside it, side by
  side, rounding its bends concentrically (tighter inside, wider outside); bunched wires may lie
  touching. A wire that would have to cross the trunk to reach its place still keeps to the
  trunk's lane instead (crossing at a branch is next).
- Fixed: a long route's log line went over SolidCraft's 1 KiB limit and stopped the run.
- Route tests: 22 cases on the pdu, all made on the grid; 3 routes still break a rule (one short
  socket-to-block detour, and the yellow/white/purple bunch not yet together).

## 0.19.0

- **Inserting is about 3x quicker** on a real design (the owner's pdu, 6 cables: 39 s -> 12.6 s of
  plugin time). Almost all the time went on asking SolidCraft whether points are inside parts:
  - the router searched three times when a route grazed another cable and asked about the same
    30,000 points each time (now every answer is kept for the run);
  - every part's box was measured (SolidCraft works out its mass too: 6 s for the PSU); it's now
    read from its edges (22 ms);
  - points are asked on a coarse grid first and only refined near surfaces, thin parts and the
    ends;
  - a detailed imported part (a terminal block, the PSU: 0.4-1.6 s a question) is taken as its
    box away from the cable's own ends; near the ends it's asked exactly.
- **Edit... in the Cables panel** opens the Cable dialog filled in from the panel's cable (or the
  one selected in the model). Its dropdowns work (the panel's don't: a SolidCraft bug); it now
  has End A / End B (not terminated, solder, crimp ferrule). Apply rebuilds the cable in place.
- **Spade lugs are back** (they went with the Terminate and Breakout tools in 0.16). Insert Wire's
  Termination has Spade lug: it lies on the face picked, its fork round the screw nearest the
  point picked (as on a barrier strip), and the cable comes in from the side with the most room
  (clear at the lug's height, not over the neighboring terminals or under a cover): on the pdu's
  12 V terminal, toward Fan_C.
- **Fixed: Bunch failed** ("solid.combine ... end vertex given has no shell") on the yellow,
  white and purple wires: the 0.18 routes made a union SolidCraft refused; with 0.19's routes it
  goes through (the owner's three cables bunched on a copy of his design).
- Routes keep further off other cables except right by the terminals they share, and a route
  that met a part is looked for again on the same grid (no extra questions).
- `tools/route_matrix.py` scores every route against the rules: how high it climbs above its
  higher end, loops, doubling back, how far round it goes, and for a bunch how much of each wire
  runs beside another. 22 cases on the pdu (`tools/routes-pdu.json`): 22 made, 18 on the grid;
  17 routes still break a rule (see the report) - the next work.

## 0.18.0

- **Routes no longer pass through thin parts.** The router's grid tested only the middle of
  each cube (2-6 mm), so a heat shield, PSU case or board thinner than that lay between them:
  the route went through it and fell back to the old planner (loops, detours). Each route the
  grid finds is now checked along its length at the cable's own size; cubes where it meets a
  part are shut and it's searched again on the same grid. On the pdu test set (the owner's marked
  faces: purple/yellow/white in any combination, red/blue/gray each with its own, 17 wires,
  many over the heat shield) every wire is now laid on the grid (was 9 of 17), and three wires
  inserted over the shield then Bunched all stay on the grid.
- **Fixed: a wire soldered to a socket pin could fail to build** ("split_body ... no radial
  sector"): the strip's cut fell right where the first bend began. The straight out of a
  terminated end now has room for the strip and the bend, where that's clear of neighbors.
- **Panel: Refresh takes the cable selected in the model** (a row only takes a click beside
  its text in SolidCraft 0.51).
- `tools/route_matrix.py` + `tools/routes-pdu.json`: insert every test pair on its own copy of
  a design in parallel and report grid / fallback, length, bend and time.

## 0.17.0

- **Found why panel edits didn't work, and fixed what the plugin can.** Tested by clicking and
  typing in a real SolidCraft 0.51.1 window:
  - A table row only selects when clicked *beside* its text: clicking the text selects the
    text instead, so no cable was picked and every edit after it was refused with nothing
    shown. Refused edits now say why on the panel's Changes line.
  - SolidCraft's panel dropdown never reports a pick (its source, 0.51.1 to main, reads the
    change from the closed button). Text boxes and check boxes do work, so the panel uses those:
    Cable (`3`, `2p`, `2 pair`), Gauge (`18`), Colors (`tia`, `nec`, `iec`, `dc`), Jacket
    color (a name, `#rrggbb` or `scheme`), and check boxes for Flat, Custom sizes, Jacket,
    Twist and each end's Solder / Crimp ferrule. The click-a-setting tables are gone.
  - Each click or edit ran the plugin twice; now once.
- **Termination carries over to the next cable**, also when it was set in the panel (Apply
  now remembers the cable's settings), and the dialog's Termination (solder/crimp) follows too.
- **Lay on and Route along are one field, Run along.** A flat face picked (a floor, wall or
  plate) is a surface the route keeps to, in lanes; an edge, hole or point is a place it passes
  through. Picking the floor used to force the cable through the exact spot clicked, which made
  the loops in Cables 1 and 2.
- Changing the gauge in the panel puts sizes back to "from the gauge" (it did nothing after a
  diameter had been typed).
- Assemble and Bunch take up to 100 picked bodies (a cable is several bodies): pick any of
  them, or drag a box round the cables.

## 0.16.0

- **Cables panel works by clicks alone.** SolidCraft's panel dropdowns send no changes (and
  typed fields none that ever arrived in the app's log); its table clicks and toggles do. The
  new **Settings** tab lists every setting (type, gauge, colors, jacket color, End A/End B
  finish, strips, leads, sizes, bend, lay length): click one, then its value under Options,
  then Apply. Typed fields stay on the Sizes/Ends/Shape tabs as a second way. Check tab removed.
- **End A / End B finish in the panel**: not terminated, solder or crimp ferrule, one per
  conductor. Apply regenerates the cable with it.
- The Cable, Terminate and Breakout ribbon tools are gone (their changes are in the panel).
- A new cable takes the last one's terminations too (Terminate end A/B and their style).
- **Fixed: terminations at an angle.** Ferrules and solder joints took their axis from the
  route's sketch (which could read as a straight line end to end); they now take it from the
  conductor's own end face, square to the part's face.
- **Assemble** (ribbon): pick 2-10 single wires running between the same two places; they're
  replaced by one jacketed multi-core cable (the thickest wire's gauge), routed as one, its
  conductors broken out at each end to the wires' own terminals and finished as most of them
  were (crimp or solder). Cables of 7-10 cores lay up one in the middle and the rest round it.
- **Fixed: Bunch fell back to the old planner**, so cables didn't share a lane: the first
  route was refused for crossing cables still to be bunched (about to move anyway), and the
  first cells out of a crowded terminal counted as too close. Both fixed.
- **Fixed: an insert beside another wire could fail** ("control net doubles back"): a route
  arriving right at its face left two spline points a hair apart. A third, wider try keeps a
  route off a neighboring cable before falling back.
- The panel can't set its own height (SolidCraft's panel spec has none); drag it once and
  SolidCraft keeps it.

## 0.15.0

- **Fixed: Apply in the Cables panel failed** whenever the cable wasn't the last thing in the
  timeline ("timeline folder must contain one contiguous run of features"), so no edit ever
  took. A changed cable is now made again at the end of the timeline from its settings and
  its route as drawn (same name, component, ends, terminations): to the user it's the same
  cable with new settings. `tools/panel_check.py` now edits a cable with another after it.
- Cables panel **Check** tab: one field of each kind; each change shows under Received and in
  the log, to find which kinds SolidCraft sends.
- Bunch lays cables side by side at one height (on a surface first), not stacked; open air
  costs more. Ends not crowded leave their faces dead straight for longer before bending.
- Removed the panel's Edit… button.

## 0.14.0

- **Bunch** (ribbon): pick a body of each of two or more cables; they're laid again along one
  shared path, the longest first and the rest keeping to it, branching off near their ends.
- **Route along** (Insert Wire, Where): faces to run on; the route keeps to them where it can.
- Routing goes down first off a face (toward the lowest working surface), then toward the
  origin; open air costs more, so runs drop to surfaces.
- An end finished in place on a jacketed cable: the jacket comes back far enough for the
  conductors to bend out of a crowded terminal on their own (the cable's run starts after).
- Cables panel: **Edit…** opens the Cable dialog for the cable clicked (the dialog's changes
  work). The log records what Apply receives.

## 0.13.0

- Cables panel: dropdowns hold their choice's index (as SolidCraft's choice field takes it);
  changes arrive as an index or a title. Insulation stripped further than the jacket pulls the
  jacket strip back with it instead of refusing. `tools/panel_check.py` makes a cable and checks
  12 panel settings each take on the real engine.
- Routing: low and together first. Running beside another cable is cheapest, then on a floor,
  then along a wall; a route that grazes another cable is tried again further off it.
- Ferrules 2 mm shorter.
- Solder in place goes into the face: the copper runs on into it, the joint sits round it from
  inside the face.

## 0.12.0

- Ends leave square to their faces again (0.11's run along small tabs is off).
- Routes keep to working surfaces: running along a floor, plate or wall is cheapest, so cables
  drop to the surface, run along it and rise into their devices. Turns cost less, the grid is
  finer (it turns in the gap between pins), and a wire may bend to half its bend radius right
  at a terminal.
- Hand-editing: a route's curve has four points a bend (two by its corner, one on each
  straight) and none along the straights between. Drag the two by a corner to move its bend.
  A very sharp drag can still make the rebuild's sweep fail (SolidCraft refuses it): undo it.
- Fixed: Apply after a hand edit dropped the ends' terminations.
- Ferrules are half as long.
- The log says what Apply and Discard had noted (`panel: apply ...`).

## 0.11.0

- **Ends are where the cable starts and stops, terminated or not.** Insert Wire's Terminate end
  A / B finishes that end where it's picked under Ends: stripped, and each conductor soldered
  or in a crimp ferrule there. No second set of picks, and no run planned from the jacket back
  to the face the cable already ends on (which looped, and left stray pieces). Terminate on the
  ribbon does the same for a cable already in: its cable (picked, selected, clicked in the
  panel, or the only one), its end (A, B or both) and the termination. Breakout is still the way
  to send conductors to places of their own (and spade lugs, which lie along their face).
- **Cables panel:** edits arriving as SolidCraft 0.50 sends them (a field's path and value; a
  row clicked) are noted, and Apply applies them; before, the plugin waited for an "event" that
  never came, so nothing changed. The log says what each panel action brought
  (`panel: {...}`). The stray "panel-event" button on the ribbon is gone.
- **Wires on solder tabs** are laid along the tab and leave past its free end (as they're
  soldered), not square off its flat side into the next tab. A tab: a part under 2.5 mm thick,
  longer than thick, at most 15 mm long.
- **Quicker:** each part's box is measured once per design and kept (outside the design):
  measuring a big imported part took seconds on every cable. The grid's clearance test looks
  only toward the parts beside each cube.
- The Insert Wire dialog's ends: Terminate, its termination, then the strips.

## 0.10.0

- **Routes laid like hand wiring.** Insert Wire now plans on a grid round the two ends: straight
  runs along the main axes, square turns rounded at the bend radius (with room for each
  between turns), and a price on every turn, so a route can't loop or double back. Runs beside
  other cables are cheaper, so cables share lanes and branch off near their ends; runs right
  beside parts cost more, so routes keep a little off them. Each end leaves its face straight;
  where that's blocked the first turn goes the way that's clear, toward the origin when there's
  a choice. The planner of 0.9 is kept for when the grid finds no way (or places to lie on are
  picked). In a test design three wires from a C14 inlet to three terminal blocks now run
  together along the wall and branch off to each block.
- **Fixed: Cables panel edits still did nothing** in a design with a cable deleted by hand: the
  panel read every cable's route sketch, a deleted one made SolidCraft end the whole run, and
  the edit went with it. Sketches that are gone are skipped (everywhere routes are read). A
  click or edit no longer runs the whole panel refresh after it either (a new `panel-event`
  entry that does nothing; the event itself is handled as it arrives): quicker, and nothing to
  collide with the event's own changes.
- **Terminate uses the faces you selected:** select each conductor's contact face (in order),
  then Terminate: they're its Contacts (the first field). The cable is the one clicked in the
  Cables panel, the only one, or the one with an end nearest them; the end is the one nearer
  them. Insert Wire's terminations take a Contacts list per end too (one field instead of 8).
- **Stranded conductors aren't offered** in the dialogs or the panel for now (solid copper).
- The Terminate test case uses the solder style (the dialog no longer offers the old "through").

## 0.9.0

- **Fixed: editing in the Cables panel did nothing.** SolidCraft 0.50 hands a row click or a
  field change to the plugin's panel-event export and then runs the entry with no parameters;
  the plugin only read the parameters, so it never saw a click or an edit and Apply had nothing
  to apply. Clicks and edits are handled where SolidCraft sends them now: colors, type, gauge,
  strips and the rest note, and Apply applies them.
- **Panel: changing between pairs and plain conductors** takes the new type's usual colors
  (TIA-568 / NEC) when the cable still had its old type's; typing a diameter sets Sizes to
  Custom with it.
- **Fixed: cable names started at 4** (or wherever) in a design whose earlier cables were
  deleted or undone: their records kept their names. A record only keeps its name while some of
  its bodies are there; a new cable reusing the name replaces it.
- **Routes keep off other cables and thin parts.** Planning tested points every half cable
  size against parts, so a pin or sheet thinner than that could fall between two, and it
  ignored other cables altogether. Other cables are now kept clear by their routes (no
  measuring), and a route that looks clear is tried again every 0.4 mm wherever it passes a
  part. (In a test design: a wire that went through the next pin of a C14 inlet and through
  another wire now goes round both.)
- **Placed ends leave room for their termination,** and the conductors' runs keep the straight
  each termination needs: soldered and crimped ends placed back from their contacts failed
  ("no room for the straight run"; in 0.7 the sweep failed instead).
- **Broken-out conductors are stripped without cutting:** each run's last straight is drawn in
  two where the insulation ends and the insulation swept only that far, so SolidCraft has no
  cut or join to refuse (crimp and spade ends failed on some routes).
- **Several contacts on one face** are taken where each was picked (they all went to the
  face's center, on top of each other).
- **Simpler Insert Wire and Cable dialogs,** in the order a cable is made: **Cable** (type,
  gauge, color scheme, jacket color, name), **Where** (ends, places to lie on), **End A**
  and **End B** (strips, termination, contacts), then **Details** (layout, conductor, sizes,
  jacket, twist, bend, leads, component). The diameters show only when Sizes is Custom. Field
  names are unchanged, so scripts keep working.
- Fixed: two terminated ends gave two sketches the same name (the run failed).
- Development: `tools/hostflow.py` runs flows of entries, panel events and commands on the
  real engine; `tools/flows/` has the panel, naming and termination flows.

## 0.8.0

First release tested on the real SolidCraft 0.50 engine (headless), not only the fake host.

- **Much faster:** twist is now off unless you turn it on. A twisted sweep took 10-25x longer
  (a 4-pair cable: 110 s, now about 4 s; Sample Cables: 287 s, now 9 s), and the jacket
  hides it except where stripped. The Twist help says what it costs.
- **Strips sit on the straight leads.** An automatic lead was capped at 60 % of the planned
  straight, so a 15 mm strip got a 10 mm lead and its cut fell on the spline: placed roughly,
  through a temporary plane, its pieces sorted by measuring their volumes. Leads now hold their
  strips (and a terminated end's breakout), and the cut's offcut is found with one cheap
  query instead of measuring (a stripped cable: 19.8 s, now 14.6 s).
- **Fixed: Insert Wire with a termination failed** ("no body `Cable 1 jacket`") whenever the
  cable had strips of its own, e.g. carried over from the last cable: its ends were stripped
  twice. They're stripped once now.
- **Fixed: a lead could run past its piece** of the route and fold it back on itself ("the
  path turns back on itself at a corner") where the route arrives at a placed end.
- **Everything the plugin makes is named:** the profile sketch is "Cable 1 profile" (it was
  "Sketch1"), strips are "Cable 1 jacket strip, end A" and "... offcut, end A" (they were
  Split1, Remove1...), fittings' and breakouts' sketches likewise.
- Known (SolidCraft 0.50): visibility changes a plugin makes during a run are dropped, so the
  profile sketches and planes the plugin hides still show. Reported upstream.
- Development: `tools/hosttest.sh` runs the test cases on the real engine;
  `CARGO_FEATURES=trace ./build.sh` logs every command the plugin sends.

## 0.7.0

- **Terminations: spade lug, solder or crimp ferrule.** The Terminate dialog's style and Solder
  checkbox are now one **Termination** choice. Spade: a fork lug lying flat on the face, its
  fork round the stud picked. Solder: through the face with a solder joint (as before). Crimp:
  a bootlace ferrule square to the face (into a hole picked by its edge), its collar in its
  DIN color. Lugs and ferrules are sized from the conductor.
- **Terminate in Insert Wire, before the route is planned:** Terminate end A / B, the style,
  and each conductor's contact. An end left out of Ends is placed back from its contacts and
  the route planned to arrive there.
- **Settable straight leads:** Straight lead at end A / B (0: automatic, as before), in Insert
  Wire, the Cable dialog and the panel. Changing it in the panel draws the route again along
  its shape as it is.
- **Cables panel:** tabs (Cables, Cable, Layers, Jacket, Ends, Shape) so nothing falls off the
  bottom; settings the cable doesn't use say "not used" and can't be changed; clicking a row
  only refills the form (quicker); cables whose bodies are gone (undone, deleted) aren't listed.
- **Fixed: color changes didn't show.** Recoloring found bodies only under their recorded
  names and skipped the rest silently; it now finds them as they are (cut pieces too), works in
  the cable's component, and says so if it finds none.
- **Only what changed is redone:** Apply with nothing noted does nothing unless the route was
  edited by hand; colors alone recolor, strips alone strip again.
- **Much quicker inserts:** planning lists only the bodies near the route and never measures
  cables (it measured every body in the design each time); lengths come from the route's own
  curves, not from measuring the swept copper; stranded conductors are one body each unless
  Draw each strand is on (it was seven per conductor); the route's curve has fewer points on
  straight runs.

## 0.6.0

- **The next cable starts from the last one's settings** (everything but its ends, places and
  length), in Insert Wire and Route Cable, across designs. Settings that follow the type or
  gauge (color scheme, jacket, twist, lay length) go back to the new type's own default when
  you pick another type or gauge.
- **The Cables panel changes nothing until Apply.** Its cable and noted changes are kept in your
  own settings (SolidCraft's user storage), not the design: no design edits or undo steps while
  you click and type. A change shows back only the field changed, so typing stays quick.
- **Fixed: "Reading or updating a plugin package…" popups** while editing strips (or any number)
  in the panel. Dragging a number field ran the plugin once a frame, more than SolidCraft
  queues. Numbers are now typed (in mm, or with `cm` / `in`); one that isn't a number is noted
  as such, and Apply refuses it.
- **Fixed: changing the conductor count** from the panel. A terminated or broken-out cable made
  with fewer conductors crashed the rebuild (contacts for conductors it no longer had); those
  are now dropped and new conductors carry on along the route, with notes. With custom sizes,
  the jacket keeps its wall round the new conductors instead of refusing a jacket too small.
- **Lines in a route work.** Draw lines in place of part of a route (end to end with the rest):
  Apply rounds the sharp corners where pieces meet at the cable's bend radius and draws the
  route again as its draggable curve, ends where they were. A corner with too little line either
  side to round is refused with what to do.
- Needs two more permissions: `user-storage@0.1`, `design@0.1`.

## 0.5.1

- **Fixed: inserting a cable failed** with "SMLib sweep … Control Net doubles back on itself".
  The route spline's control points sat on each bend's tangent corners, which made the curve
  bend about a third tighter than planned, too tight for the jacket. They're now spread evenly
  along the planned route (at most 0.4 x the bend radius apart): the curve keeps the planned
  radius within a few percent, and a test now checks the curve and its control net for that.

## 0.5.0

For **SolidCraft 0.50** (0.49 can't install it).

- **Fixed: "command sketch.spline3d.control_point is not granted"** when inserting a cable. The
  new route spline's command was missing from `plugin.json`. The tests now refuse any command
  the manifest doesn't list, as SolidCraft does, so this can't slip through again.
- **Dialog sections**: the long dialogs (Insert Wire, Cable, Route Cable) group their fields
  under foldable headings, Cable, Conductor, Insulation, Jacket, Shape, Route; Terminate and
  Breakout under Cable and Conductors. Fields under a layer drop the layer's name.
- **One ribbon menu**: the CableCauldron menu (the cauldron icon) holds Cables Panel, Apply and
  Discard Cable Edits, Route Cable and Sample Cables; Insert Wire, Cable, Terminate and Breakout
  keep their buttons.
- The panel's **Apply** also takes the row selected in its list (0.50 sends it with a press).

## 0.4.3

- **Routes you can drag.** An inserted cable's route is now a fixed straight lead at each end
  and one smooth control-point spline between: drag its control points (two at each end stay
  fixed, keeping it in line with the leads), and the cable follows. Before, a route of lines and
  arcs between fixed leads often had nothing left free to drag.
- **Same cable after a route edit.** Route Cable refuses a cable's own route sketch (that made a
  second cable on it). Every step that reads a cable's route reads its route sketch afresh, so
  curves renumbered by a hand edit don't break it. **Apply** in the Cables panel with nothing
  noted builds the cable again along its route as it is now; **Refresh** shows the new lengths.
- **Color picker.** Jacket color is now a list with swatches: the scheme's own, 13 common
  colors, or Custom with a #rrggbb field (the Cables panel has the same list).

## 0.4.2

- **Cables panel edits now take.** The panel remembers the cable you clicked (it relied on the
  design's selection before, which a plugin can't count on). Changes in its form are noted and
  shown, then **Apply** builds them into the cable in one go (**Discard** drops them): a dragged
  number no longer starts a rebuild for every step of the drag.
- **Selecting a stripped cable** no longer fails on a stale piece name ("no body `Cable 1 jacket
  (1)`"): it picks a body of the cable that's there now.
- **Route sketches always drag.** Bends are no longer held tangent to their straight runs (that
  could leave a drag with no solution, so it was refused); pieces are just joined, and only the
  fixed end leads hold.
- **Color names**: a jacket color can be a name (red, blue, black, white, gray, green, yellow,
  orange, brown, purple, pink…) as well as #rrggbb.

## 0.4.1

- **Route ends stay fixed.** A route sketch's lead out of each end is held fixed (long enough to
  hold that end's strips); only the runs and bends between move when you drag. The Cable dialog
  no longer takes new ends.
- **No planes unless needed.** Profiles and strip cuts sit on the fixed leads, so no plane is
  made for them; one is made (hidden) only where the route under it can move. Profile sketches
  are hidden.
- **The Cables panel edits.** Click a cable: it's selected and its properties fill a form under
  the list; each change applies at once. (SolidCraft 0.49 doesn't open a dialog from a panel, so
  the 0.4.0 double-click did nothing.) Cable on the ribbon opens the full dialog for the clicked
  cable.
- **Ribbon labels**: Insert Wire, Cable, Terminate, Breakout, Route Cable, Sample Cables, Cables
  Panel (all said "Model").

## 0.4.0

- **Cables are objects.** Each has one **Cable** dialog with every property by layer:
  conductor (gauge, diameter, solid or stranded), insulation (outside diameter, stripped at each
  end), jacket (outside diameter, color, stripped at each end), and the cable's type, colors,
  twist and route. It replaces Edit Cable, Strip Cable Ends and Change Colors, and redoes only
  what changed (colors alone: recolored; strips alone: stripped again).
- **Cables panel**: a docked list of every cable; a row opens its Cable dialog filled in.
  Selecting a cable body and clicking Cable does the same.
- **Insert Wire sets everything up front**, strips included.
- **Sizes by outside diameter**, from the gauge (filled in, grayed) or Custom.
- **Longer runs**: the building entries run as jobs, 10 minutes instead of 30 s (no live
  preview, which rebuilt the whole cable on every dialog change).
- **Faster builds**: one sweep per layer instead of one per conductor and insulation; strip cuts
  placed from the route's geometry instead of through temporary sketches.
- **Route sketches stay whole when dragged**: straight runs are held tangent to their bends, and a
  rebuild takes every curve in the route sketch (hand edits can renumber them), fixing the partial
  cable after editing a route.
- **Icon**: a flat, more detailed cauldron on SolidCraft's 64-unit icon grid and stroke weights.

## 0.3.0

- **Renamed CableCauldron** (id `cablecauldron`), with a cauldron-of-wires icon (on Sample
  Cables; SolidCraft 0.49 has no plugin-wide icon).
- **Lay on** replaces Pass through. The cable lies on a picked face (its side on the face), goes
  over a picked edge (its side on the edge), passes its center through a picked point, or goes
  through a hole along its axis. Each place is a leg end the route really reaches, running the
  right way there; before, a waypoint was a corner the bend cut short of.
- **Dragging a route rebuilds the cable.** The profile and strip-cut planes follow the route
  again (hidden now), so the cable no longer disappears when the route sketch is dragged.
- **Edit Cable with just the cable picked** rebuilds it along its route sketch as drawn, redoing
  strips, breakouts and terminations; new ends, places, Clear or **Plan the route again** plan
  it afresh.
- **Through terminations** look like a through-hole joint: the copper sticks out past the far
  side's solder cone, and a small solder fillet sits where it goes in.

## 0.2.0

Features.

- **Terminate.** Pick a cable, an end, a style and a contact face (or hole edge) per conductor.
  The jacket and insulation come back as far as needed and each conductor runs to its contact:
  - **Through the face**: bent square into the face near its center, through the part (thickness
    measured) and 1 mm out of the far side, with a solder cone there.
  - **Against the face**: laid flat across the face, with a solder cone over the copper.
  Solder is optional, silver, in the material "Cable solder", and kept by Change Colors, Strip
  Cable Ends and Edit Cable.
- **Edit Cable.** Change a laid cable's ends, waypoints or settings (type, gauge, colors, sizes,
  filled in from the cable). It's rebuilt in place, same names and component, and its strips,
  breakouts and terminations are redone on the new route. The route is planned before anything
  is deleted, so a bad edit changes nothing.
- **Waypoints.** Insert Wire's **Pass through**: points the route goes through, in pick order.
- **No construction planes.** Profiles are sketched on planes given directly; the temporary
  planes used for strip cuts are deleted.
- `plugin.json` is written compact (SolidCraft's 64 KiB limit).

## 0.1.1

Fixes.

- **Routes are planned, not splined.** Insert Wire and Breakout now lay a route as straight runs
  joined by exact circular bends, drawn as 3D sketch lines and arcs. No spline overshoot or
  loops, and the sweep gets an exact bend radius (the 0.1.0 jacket failure, "control net doubles
  back on itself", came from a spline bending tighter than the jacket).
- **Minimum bend radius 2x the jacket's size** (a flat cable's thickness), as the new **Minimum
  bend** setting. Each route takes the shortest way that keeps every bend at least that wide:
  straight out of each end, then across, without extra slack.
- **Routes go round parts.** A route is tested against every solid, exactly modeled body (mesh
  and open imports can't be tested and are skipped). If the direct way passes through one, the
  plugin tries ways over, under and round it, shortest first. If nothing short gets round, it
  builds the shortest and lists what it passes through.
- **Routes leave and arrive square to their ends**, also where a route has to double back near a
  terminal.
- **Length** in Insert Wire shows only when no ends are picked (a dialog hook hides it).

## 0.1.0

First release: Insert Wire, Route Cable, Breakout, Strip Cable Ends, Change Colors, Sample
Cables.
