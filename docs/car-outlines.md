# Car polygon outlines: source investigation

This is an implementation proposal, not an enabled rendering feature.

## What Java draws

The pinned multiplayer source renders cars with filled, outlined polygons.
[`Plane.d`, lines 967–1078](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Plane.java#L967)
first calls `fillPolygon`, then `drawPolygon` with the same transformed vertex
arrays. The lines follow every authored polygon perimeter, including internal
body-panel boundaries. They are not a triangle wireframe or only a silhouette.

| Source rule | Result |
| --- | --- |
| Ordinary face, `flx == 0`, outlines enabled and `!solo` | Black perimeter, independent of ordinary face lighting. |
| Same face with `lightson` and a nonzero light channel | Perimeter uses half of each original RGB channel. |
| `noOutline` within a polygon | `ContO` supplies `solo = true`, suppressing its ordinary outline. |
| `stonecold` / `newstone` | Model-wide `noline`; `newstone` also keeps subsequent polygons in the no-outline state. |
| `flx` impact/repair effects | Alternate black, cyan/green or blue edge colors. Some branches update the flash state after drawing. |
| Near-plane intersection or certain distant/back-facing conditions | Ordinary outlines suppressed; this is partly a painter-renderer detail. |
| Nearby road face with outlines suppressed | A separate darker-fill-color perimeter branch; outside the initial car-only scope. |

Relevant additional source:

- [`ContO` model flags and polygon loading](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L176).
- [`Plane.d` distance and facing suppression](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Plane.java#L818).
- [`ContO.d` painter ordering and per-plane calls](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1409).
- [`GameSparker` final image scaling](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L1883).

There is no custom stroke width set in the inspected source. Java's default
one-user-unit stroke is drawn in the game image, then scales with that image.
`Madness.anti == 1` temporarily enables antialiasing for the ordinary outline.
Thus copying a one-physical-pixel line at every modern display density would
not reproduce the source's apparent stroke size.

The source uses painter ordering, so later filled faces cover earlier strokes.
A modern depth-tested implementation should preserve occlusion using the depth
buffer, rather than copying Java's ordering or near-plane artifacts. Damage
already changes the same polygon vertices used by fill and stroke.

## Current port

The RAD loader retains per-polygon `SurfaceSemantics::outline`, light channels
and original polygon vertices. The renderer triangulates those polygons into
unindexed Bevy triangle meshes, grouped into opaque, glass and light surfaces.
It currently ignores outline intent. Model-wide `stonecold` and `newstone` are
accepted but discarded, so those semantics need explicit preservation before
claiming complete authored-flag support.

The generated wheel meshes use a modern procedural layout. Java's wheels have
their own generated planes, some marked `solo`. Drawing every procedural wheel
triangle would introduce spokes/diagonals unrelated to the authored body panels.
Keep wheel-edge treatment a separate visual decision.

## Recommended first prototype

Keep ordinary Bevy meshes and extend the car material with an antialiased
boundary treatment in the existing surface pass. Bevy 0.20 provides
`ExtendedMaterial<StandardMaterial, Extension>` / `MaterialExtension` for this.
The current unindexed triangle layout can carry barycentric coordinates and
an edge mask: mark an edge only when its two polygon indices are consecutive
in the original closed outline. Triangulation diagonals remain unmarked.

A fragment shader can measure screen-space distance to the marked edges using
interpolation derivatives, then blend a thin dark border over the shaded face.
This uses the surface's own depth, positions and damage deformation, avoiding
an extra overlay mesh with a guessed world-space offset. Restrict the extension
to car surfaces; do not change track materials or add a second scene camera.
Fade undersized distant outlines smoothly rather than copying the source's
abrupt distance cutoff. Multiply the desired logical stroke width by the
window scale factor when evaluating framebuffer-pixel distances.

This proposal still needs a visual prototype. An inset fragment border is not
identical to Java's centered stroke: shared edges and silhouettes can have
different apparent widths. Glass requires checking its existing transparency
and depth behavior; an opaque black frame must not become see-through just
because the panel is glass. Preserve night-light edge colors, and ensure HDR
and SDR apply the intended final dark color. Do not present the prototype as
finished until these cases are checked.

Qualification should include a quad with no diagonal, concave panels, authored
no-outline faces, distant/moving cars, damage and repair, glass, night lights,
shared panel seams, silhouettes, 100%/200% scaling and HDR on/off. CPU geometry
checks can verify the edge mask; actual GPU screenshots and rotation tests are
needed to assess line quality and temporal flicker.
