# Non-solid ground relief

The green rough-road bumps are raised artwork over a flat physics surface.
`bumproad.rad` reaches 70 cm above its placement plane, but all its authored
trackers are horizontal and have zero vertical radius. The car can therefore
be clear of the floor while intersecting that artwork. This is separate from
physical landing penetration and body-pose lag.

## Java's drawing policy

Java projects the actual raised polygons, then draws whole objects in painter
order. The object's `grounded` multiplier biases its sorting distance, generally
putting ground artwork behind cars. There is no per-pixel depth buffer that
would expose the intersections. This is a drawing-order policy, not solid
terrain collision.

References in the pinned multiplayer decompilation:

- [ContO distance weighting](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1450)
- [GameSparker object ordering](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L919)

## Bevy policy

`GroundReliefMaterial` keeps the original triangles, projected silhouette,
colors, world positions and lighting normals. Its vertex shader calculates
depth from the common flat support plane instead of the raised artwork. The
material still uses Bevy's depth buffer and standard PBR fragment shader.
Solid walls continue to occlude cars normally.

For world plane `p`, the clip-space plane is `transpose(world_from_clip) * p`.
For each vertex, leave clip `x`, `y` and `w` unchanged and solve
`a*x + b*y + c*z + d*w = 0` for `z`. Plane depth is affine in screen coordinates,
so ordinary triangle rasterization interpolates the correct depth. This works
with perspective and orthographic projections. When the view is exactly parallel
to the plane, use geometric depth rather than divide by zero.

This is one forward draw pass with a small plane uniform. It adds no camera,
render target, screen-sized texture or fragment-depth output. Material instances
are cached by source material/layer and placed plane height; the existing
spatial mesh batches remain. A geometric depth prepass and shadow casting are
disabled for this non-solid artwork. Coplanar artwork layers keep the existing
polygon-offset policy, with relief footprints participating at their support
plane so overlapping flat paint and roads retain their ordering.

The classification uses authored metadata rather than asset names: a model must
have collision trackers, all trackers must agree on a horizontal, zero-thickness
plane, all faces must have RAD road/ground hints, be opaque and non-emissive, and some
vertices must depart from that plane. Transparent or emissive artwork, ramps,
walls, volume colliders and objects without trackers do not qualify. Models
with mixed solid and decorative geometry conservatively keep ordinary depth.
Custom models can declare road artwork with `road()`; the flat collision-plane
requirements still apply. Built-in ground face classes are also recognized.

## Asset audit

| Artwork | Rendering policy |
| --- | --- |
| `bumproad.rad` green rough road | Ground relief; flat trackers, 70 cm decorative bumps |
| `sideoff.rad`, `bsideoff.rad` dirt-road shoulders | Ground relief; flat trackers, raised decorative shoulders |
| Flat road paint, junction artwork, road markings | Existing coplanar polygon offset; no relief needed |
| `offbump.rad`, takeoff ramps and solid terrain | Actual geometric depth; sloped/volume collision patches |
| Walls, cars, clouds and mountains | Actual geometric depth; no universal painter override |
| Generated flat ground decoration | Existing ordered ground layers |

Do not apply the policy to every object with a Java `grounded` multiplier.
That legacy sorting heuristic also affects solid assets. This conversion keeps
the narrower intent of non-solid ground decoration, rather than reproducing the
whole painter renderer or changing physics to match visual triangles.

## Verification

Component tests distinguish real built-in relief from flat roads and solid
ramps, and reject missing ground hints, missing/conflicting planes, volume or tilted trackers, glass
and lights. A production geometry/spawn test verifies unchanged raised mesh
positions and normals, yaw/translation handling, and the placed world-plane
uniform. Offscreen software-Vulkan tests use the actual rough-road model and a
low supported red body partly behind a solid wall. Ordinary geometric depth
reproduces the burial. Relief depth restores exactly the body pixels visible
without the artwork, while the wall still hides its share. The test covers SDR,
HDR and an orthographic view. The test also requires the artwork itself to
render and preserve the original projected coverage. A car-only visibility
assertion can otherwise pass when the entire ground material is missing.

The initial shader imported `bevy_pbr::render::view_bindings`, a local alias in
Bevy's transformation library rather than a registered module. The valid import
is `bevy_pbr::render::mesh_view_bindings`. The positive artwork assertion
reproduced the missing-patch failure before this correction.

The full game suite passes 260 checks (four
existing/adapter-dependent checks ignored by default); the relief graphics
check was also run explicitly on software Vulkan. Strict workspace Clippy passes.

The graphics test is ignored by default because it requires an adapter. Run it
explicitly with:

```sh
cargo test -p nfm-game relief_keeps_supported_bodies -- --ignored --nocapture
```

This changes presentation only. Physics, AI drive surfaces, content hashes and
the multiplayer protocol are unchanged. Physical hull overlap after landing
and remaining jump-height differences still require their own investigations.
