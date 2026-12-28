# Rough-road presentation

The green bumpy road (`bumproad`) and tan shoulders (`sideoff`, `bsideoff`)
have raised artwork over flat collision trackers. Their original decorative
peaks are about 70 cm and 105 cm high respectively. Ordinary depth rendering
lets those peaks hide a car driving on the flat surface. Java's painter can
draw the car over the road artwork without treating the bumps as solid terrain.

The renderer now retains the full source height, colors and lighting normals.
The earlier flattening and 5 cm relief cap are removed. Collision geometry,
car poses, physics and multiplayer state are unchanged.

## Draw ordering

The existing 3D opaque pass draws these groups in order:

1. Sky, background scenery, patterned ground and genuine flat road surfaces.
   These retain normal depth testing and depth writes.
2. Non-solid raised road artwork. It uses normal Bevy PBR shading and depth
   testing against the first group, but does not write depth.
3. Ordinary solid geometry, including cars, walls and ramps. These retain
   normal depth testing and depth writes. Glass and particles follow in the
   usual transparent pass.

This intentionally treats decorative relief as road artwork rather than an
occluding obstacle. A wall or car can cover it, while solid geometry continues
to occlude other solid geometry normally. Only models with rough-road tags,
opaque artwork with no authored light faces, and one consistent flat, zero-thickness collision
plane qualify. Solid ramps and volumetric scenery cannot enter the relief group.

Classification happens after triangulation. A warped rough-road quad can contain
one triangle exactly on the flat support plane and another above it. Its flat
triangle belongs to the first group, with the ordinary authored coplanar layer
offset. Treating the whole quad as raised artwork instead causes depth fighting
against a crossing road. Triangles retain their original positions, colors and
lighting normals; this requires no new shader or physical-height change.

Intersecting patches need a consistent painter order within the relief group.
At track preparation, Servo/WebRender's `plane-split` library splits intersecting
triangles into a static BSP tree. Spatial median partitions limit splitting
between distant patches. Traversal uses the camera position for perspective
and the viewing direction for orthographic projection. Coplanar faces retain
the existing authored road-art layers. Source triangle colors/normals survive
splitting; the result is an ordinary indexed Bevy mesh.

The renderer traverses the tree each frame and changes the index order only
when necessary. It reuses the same mesh and allocations. Camera motion does
not rebuild polygons or the BSP. Bevy re-prepares a mesh when its indices change;
this is not a dedicated index-only GPU upload. Menu overview visibility changes
filter the relevant artwork through the same traversal.

## Bevy integration and cost

A small material extension selects opaque color output without relief depth
writes. Raised relief uses Bevy's standard shaders. The flat road and textured
field use a specialized fragment shader (`ground.wesl`) with the same material
bindings. It calls Bevy's directional and ambient lighting functions directly,
including specular response, shadow filtering, fog and the display transform.
This avoids reading clustered light lists on each ground pixel. Authored
unlit artwork still bypasses lighting. The blended preview fade keeps the
standard shader.

This specialization assumes nonmetallic ground, one sun and sky fill. Car
lamps are emissive surfaces. Revisit the shader if adding local lights,
additional suns or reflective metal to the ground. The offscreen test
`ground_lighting_matches_standard_material` compares RGB readbacks against
the standard material for SDR without MSAA and HDR with 4× MSAA.

Private markers route prepared draws by main-world entity.
The queues are temporarily partitioned after batching and restored after the
transparent pass, preserving Bevy's retained queue across frames. Materials
are distinct across these groups so a batch never straddles the partition.

A replacement for the pinned Bevy 0.20 opaque-pass system draws all three groups
inside the same attachment/pass. It preserves the viewport, MSAA, diagnostics,
skybox, opaque and alpha-mask draws. This adds no camera, render target,
full-screen texture, depth copy or extra attachment store/load. BSP splitting
can increase triangle count; the optional preparation report records that cost.
This integration should be reviewed when upgrading Bevy.

A support-plane fragment-depth shader was investigated and rejected. Near the
horizon, a visible raised face can project where the support plane lies behind
the camera. Such a fragment has no suitable support depth. Explicit draw ordering
handles these views without a depth fallback or offset workaround.

## Verification

CPU tests cover all three original models, full height and attribute retention,
solid-ramp exclusion, perspective/orthographic order against an independent
ray-intersection oracle, coplanar layers, overview visibility and mesh reuse.
A stationary camera must not emit another mesh modification.

Offscreen rendered-image tests cover HDR on/off, MSAA off/4x, perspective,
orthographic and grazing views. An original Tornado Shark remains visible behind
raised artwork; a nearer solid wall occludes both. Intersecting artwork is
compared with ordinary depth-rendered geometry, including silhouettes against
background geometry above the horizon. The offscreen harness uses synchronous
pipeline compilation so readback cannot race first-use material compilation;
runtime compilation remains asynchronous. These tests have run on software
Vulkan; they do not establish laptop frame-time performance or replace playtesting.

Run the focused tests and optional reports with a Vulkan adapter available:

```sh
cargo test -p nfm-game ground_relief -- --include-ignored --test-threads=1
cargo test -p nfm-game built_in_relief_preparation_report -- --ignored --nocapture
```

## Decorative car rocking

There is also a separate display correction for rough-road steering lean and
rocking. While upright and supported, it compares rotated wheel anchors with
the physical anchors and applies the minimum upward display translation that
preserves the lowest physical anchor's clearance. Both interpolation endpoints
use it. Airborne and capsized poses are unchanged; actual physical penetration
remains visible. This correction does not replace the artwork draw ordering.
