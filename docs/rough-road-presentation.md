# Rough-road display clearance

Mad.drive applies decorative steering lean and rough-road rocking after solving
the physical wheel pose. Native depth rendering reveals the resulting tire/road
intersection, whereas Java's painter can draw the car over the road. A five-second
tan-shoulder run with Tornado Shark reproduced about 4.8 cm of displayed tire
burial at 21 Hz and 2.0 cm at 120 Hz, with no chassis-panel burial.

The display now compares its rotated wheel anchors with the physical anchors.
While upright and supported, it applies the minimum upward display translation
that preserves the lowest physical anchor's vertical clearance. Both interpolation
endpoints use this correction. This preserves decorative lean/rocking, leaves
actual physical penetration visible, and does not alter the simulation, mesh,
depth bias, shader or collision shape. Airborne and capsized poses are unchanged.

A real-solver regression at both rates reproduces the former overlap and checks
that corrected displayed tires stay within 5 mm of the road plane. A separate
geometry contract covers tilted physical poses and verifies snapshots are
unchanged. GPU playtesting is still needed to confirm the reported appearance.


## Rough-road relief

The earlier car-rocking test used a flat plane and missed a separate occlusion
source: `sideoff.rad` and `bsideoff.rad` have metre-high decorative peaks over
flat collision trackers; `bumproad.rad` has the same non-solid artwork mismatch.
Java's painter can retain raised silhouettes while drawing a car over them.
Ordinary depth rendering makes those silhouettes cover the car.

The initial rendering fix flattened all that artwork. That removed the overlap
but also removed the visible profile. The current simple prototype keeps shallow
real geometry instead: each qualifying model's vertical relief is uniformly
compressed to at most **5 cm**, preserving its authored outline, colors and
original lighting normals. A single scale per model prevents seams between its
mesh/material groups. This is an explicit art scale, not a physics tolerance or
a claim of Java-height parity. Small tire intersections with decorative bumps
remain possible; metre-high artwork no longer hides the body.

Planar copies still determine overlapping road-art layer order. Source-tagged
relief and flat road faces may share one model, but every collision tracker must
agree on a flat, zero-thickness support plane. Solid ramps remain fully 3D.
Source models, collision geometry, car poses and physics are unchanged.
Preparation runs once at track load; ordinary Bevy meshes and existing materials
do the rendering, without a new shader, pass, camera, texture or triangle budget.

Tests use all three source models and check nonzero bounded relief, intact
colors/normals, shared layer order, and unchanged solid ramp geometry. GPU
playtesting is still needed. This shallow prototype trades Java's full-height
silhouette for simple native depth behavior; restoring full height would need
separate material work rather than increasing an occlusion offset blindly.
