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


## Raised tan shoulder artwork

The earlier flat-plane driving test only covered decorative car rocking. It did
not include the actual shoulder mesh. `sideoff.rad` and `bsideoff.rad` contain
non-solid peaks about a metre above their completely flat collision trackers;
ordinary depth testing therefore covers much of a car at the physical road level.
These are the tan dirt shoulders, distinct from the green `bumproad.rad` patch.

Ground artwork preparation now recognizes source roughness grades 3 and 4 and
allows flat road faces alongside source-tagged relief in the same model. Every
tracker must still share one flat, zero-thickness collision plane; every face
must either lie on that plane or carry the source relief tag. Solid dirt ramps
remain 3D. The same existing flattening step puts the decorative shoulder on its
support plane while retaining original colors and pre-flattening lighting normals.
The source model, collision data and simulation are unchanged. This runs once at
track preparation, with ordinary Bevy meshes/materials and no extra render pass.

A regression using both actual shoulder models fails before the correction.
The preparation integration test covers green rough road and both tan shoulders,
including coplanar ordering and nonempty flat meshes. Attribute tests preserve
colors and sloped normals. GPU playtesting remains necessary to confirm appearance.


Flattening deliberately removes the raised silhouette on both green rough road
and tan shoulders. Java can retain that silhouette with painter ordering. This
is an appearance tradeoff for ordinary native depth rendering, not an exact
reproduction of Java's raised artwork.
