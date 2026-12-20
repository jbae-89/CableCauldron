# Box select still misses 3D sketch geometry (follow-up to #24178 / PR #24188)

**SolidCraft version:** 0.53.0 (Linux AppImage). Unchanged on `main` as of 2026-12-01.

## Summary

#24178 asked for box (marquee) selection to pick a 3D sketch's lines, arcs and splines.
PR #24188 made that work in one case only. It still fails in the cases a user needs to move
a 3D route by hand.

## Steps to reproduce

1. Make a 3D sketch with a few `line3d` and `arc3d` segments (a cable route: lines along the
   axes, rounded corners).
2. Open the sketch for editing.
3. Open a sketch modify tool (Move/Transform) so the selection can be moved.
4. Drag a selection box over several of the segments.

**Expected:** the segments under the box are selected and the tool moves them.

**Actual:** nothing from the 3D sketch is selected. A box drawn without the tool open
selects some segments, but not the points where they meet, so the corners can't be dragged.

## Cause (from the 0.53.0 source)

`crates/ui-egui/src/viewport.rs`, `box_select` (around line 11468 in v0.53.0, line 11557 on
`main`):

```rust
// Its 3D lines, arcs and splines, as a click takes them (window: wholly on screen and
// inside). Ink strokes are taken below, on the placement drawn. A sketch dialog's
// marquee keeps to the plane's curves.
if app.dialog.is_none() && !off("sketch") && !off("sketch_curves") {
    for w in ss.sketch.wires.iter().filter(|w| w.ink_diameter.is_none()) {
```

1. **Modify dialog open:** `app.dialog.is_none()` drops every 3D wire while a sketch modify
   dialog (`Kind::SketchModify`) is open. That's exactly when a box selection is used to move
   geometry. Only the plane's 2D `curves` are tested in that case.
2. **No 3D points:** the points loop below it tests only `ss.sketch.points` (the sketch
   plane's 2D points). The vertices that join 3D wires are never taken by a box, so a route's
   corners can't be box-selected and dragged.
3. **Window mode:** a window (left-to-right) box takes a wire only when every sampled point is
   on screen and inside the box (`pts.len() == w.pts.len()`). A long 3D segment partly behind
   the camera or off screen can never be taken.

## Suggested fix

- Test `ss.sketch.wires` in a `SketchModify` dialog's marquee too, at least when the dialog
  accepts sketch curves.
- Take 3D wire end points (the shared vertices) in the points pass, as a click does.

## Context

This affects CableCauldron, a plugin that draws each cable's route as a 3D sketch so the user
can drag its middle by hand. Box selecting part of a route to move it is the main way to
adjust one.
