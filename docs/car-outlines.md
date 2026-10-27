# Car polygon outlines: source investigation

Car body outlines now render in previews and races. The source investigation
below explains the visual rules; the implementation and qualification follow.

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
The car renderer consumes outline intent. Model-wide `stonecold` and `newstone`
now suppress all model polygon outlines, including polygons preceding the flag.
The effective per-polygon flag is already part of content agreement.

The generated wheel meshes use a modern procedural layout. Java's wheels have
their own generated planes, some marked `solo`. Drawing every procedural wheel
triangle would introduce spokes/diagonals unrelated to the authored body panels.
Keep wheel-edge treatment a separate visual decision.

## Material implementation

Ordinary Bevy meshes use `ExtendedMaterial<StandardMaterial, CarOutline>`.
The existing car surface pass draws antialiased inset boundaries, without an
extra scene camera, line mesh, depth offset or outline render pass. Wheels keep
their existing procedural material; track materials are unchanged.

The unindexed triangle layout carries barycentric coordinates in UV0 and a
constant three-bit edge mask in UV1. Car models have vertex paint and no texture
UV mapping. An edge is marked only when its polygon indices are consecutive in
the original closed outline. Triangulation diagonals stay unmarked, including
when damage makes a face concave and it is triangulated again. Damaged/repaired
surface meshes rebuild these attributes alongside the actual vertex positions.

The shader measures framebuffer-pixel distance to each enabled edge using
barycentric derivatives. Its 1.25-logical-pixel inset is multiplied by the current
window scale factor. Ordinary borders are black. Lit lamp borders use half the
original sRGB channels, converted back to linear color before rendering. This
conversion runs only for lit-border materials. Glass borders raise their alpha
toward opaque as coverage increases, rather than inheriting the glass panel's
transparency. Lighting, fog, exposure and the existing HDR/SDR processing remain
in the normal PBR path. Border coverage fades on very small projected triangles
to avoid turning distant thin panels solid black.

Shared car materials are cached across the roster. DPI/night updates change
those materials only when their values change. The mesh, material, visibility,
normal depth testing and damage lifetime belong to the existing car entities.
No renderer output feeds the simulation. Physics/content changes in the same
build advance the race fingerprint to v36 and wire protocol to 82.

## Qualification and remaining visual work

CPU geometry tests cover quad and concave perimeter coverage, missing diagonal
edges, no-outline faces and model-wide flags. Existing damage, repair, shared
asset, preview and menu schedule tests pass with the extended materials.

A real Vulkan offscreen test compiles the material and reads back rendered
images. It checks opaque and glass borders, absence of a quad's triangulation
seam, half-color night-light edges in HDR/SDR, and increased stroke footprint
at 200% scale. The same test also captures the original Tornado with its actual
opaque, glass, lamp and wheel materials. It can use hardware Vulkan or a
software implementation such as SwiftShader:

```sh
cargo test -p nfm-game quad_and_concave_panel
cargo test -p nfm-sim --test cars model_wide_outline_flags
cargo test -p nfm-game authored_quad_renders -- --ignored --nocapture
```

Render captures go to the system temporary directory on the currently supported
desktop platforms. The test requires a working Vulkan driver and is ignored in
the default suite; geometry and menu tests run normally.

An inset border is not identical to Java's centered stroke: shared panel edges
and silhouettes can have different apparent widths. Impact/repair-colored
outline flashes and procedural wheel outlines are not implemented. Real moving
cars, grazing angles, damaged faces and different GPU drivers still need visual
playtesting; static offscreen images do not establish flicker-free motion.
