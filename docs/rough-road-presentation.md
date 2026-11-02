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
