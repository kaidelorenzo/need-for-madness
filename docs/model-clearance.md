# Display-pose floor clearance

The authored-time body follower preserves Java's visible settling response. With
ordinary depth rendering, a lagging model could briefly intersect the global
floor even while its physical hull was clear. The recorded side-fall case showed
about 1.46 cm of overlap at 120 Hz and 6.82 cm at 240 Hz. Java's whole-car painter
ordering does not have the same per-fragment floor clipping behavior.

The correction belongs to the rendered pose. It does not change simulation body
position, physical or followed angles, wheel rates, collisions, damage or inputs.
The body-follower clock and source flat-contact snap remain as previously defined.

## Geometry rule

After interpolating translation and rotation, calculate the lowest world-space
vertex of the current model under two transforms:

- the interpolated physical orientation and unadjusted position;
- the actual displayed orientation and its existing contact-rocking translation.

Use current polygons, including damage, rather than cached rest-pose bounds.
The source global floor is world y=0. The additional display translation is:

```
lift = max(min(physical_bottom, 0) - displayed_bottom, 0)
```

For a physically clear hull, this is the minimum lift that removes visible floor
penetration. For a buried physical hull, it retains that negative depth instead
of lifting it onto the surface. An already higher model is not lowered. The
`min`/`max` bound stays continuous as the physical hull crosses the floor; a hard
"physical clearance >= 0" eligibility switch would create a pose jump there.

Evaluate this after frame interpolation. Correcting only fixed-tick endpoints
can leave an intermediate rotated model below the floor. The same current mesh
is used for both reference and display transforms, matching the mesh selected
by the renderer during damage updates. Identical transforms return zero without
a vertex scan. The existing contact-anchor correction still handles steering
lean and rough-road rocking, including raised support surfaces.

This extra bound concerns the source global floor, not arbitrary raised obstacle
geometry. It adds no shader, material, render pass, physics state or networking
setting. The camera retains its previous interpolation path; it does not follow
the extra display-only floor translation.

## Verification

The active game regression starts the same ±30°/±60° high side falls at
60/120/240 Hz, using the ordinary GGRS snapshot-load/advance API. It runs the
production simulation, including damage, and checks the production rendered
transform at five interpolation fractions per tick. The test first proves that
the old transform introduces clipping, then checks that a clear physical hull
stays clear on screen. Rendering cannot mutate the saved simulation snapshot.

Separate tests retain rough-shoulder tire clearance, verify that genuine physical
burial remains visible, and perturb physical floor clearance across ±1 mm to
check continuity. The simulation crate retains its physical-origin, wheel-rate,
rotation and rollback checks. The old ignored simulation-side graphics
qualification is removed; it is no longer a substitute for testing the actual
presentation transform.

```sh
cargo test -p nfm-game presentation::body_clearance -- --nocapture
cargo test -p nfm-sim following_side_landings_does_not_move_physics_or_break_replay
```

Validation: 616 active simulation/content tests and 124 presentation tests pass,
as do pinned native Java fixture verification and strict Clippy for
simulation/content/tools/game (all targets/features). The shader/render-pass
configuration and simulation content fingerprint are unchanged.
