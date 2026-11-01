# Body pose following

The v80 account below is historical. The v84 audit retains only the qualified
rest/wrap repairs under `java_bug_fixes`; it removes follower preservation during
physical snaps. Current behavior and evidence are in the
[option audit](physics-options.md).

Model v80 / protocol 127 changes experimental body-pose smoothing. It does not
change floor projection, physical rotation, restitution, launch strength or the
reconstructed origin.

[Java Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427)
reconstructs position using physical angles, then follows those angles with the
body angles. Each update reduces the remaining angle error to
`max(abs(error) / 2 - 2 degrees, 0)`. The source stores integer body angles.
Our experimental path retains fractional angles and nearest-full-turn handling.

Previously we converted that correction into a continuous wall-clock response.
That interpretation gave the visible body a fixed delay while contact geometry
advanced through finer steps. In a 120 Hz side landing, the physical hull could
clear the floor by 26 cm while the followed hull still extended below it.
Bevy already interpolates the simulation snapshots for display.

The retained policy interprets the source follower as numerical pose smoothing,
not physical angular inertia. It applies the source correction once per actual
simulation update. For a target moving by `d` degrees per update, the steady
lag is bounded by `max(d - 4 degrees, 0)`. As updates become finer, the lag
therefore shrinks. This is an explicit experimental interpretation, not proof
that Java intended a particular physical time constant.

Body angles also participate in collision and damage geometry. Consequently
this remains shared deterministic simulation behavior, and can change later
contacts. It is not a render-only correction. Ordinary/source behavior is
unchanged.

Verification includes 88 cases produced by unmodified Java movement, fixed and
moving-target component checks, mirrored 30/60-degree landings at 60/120/240 Hz,
and exact first-contact save/restore replay. Each landing tick checks that
following changes neither the physical pose, reconstructed position nor outgoing
wheel velocities. Visible hull clearance uses only floating transform roundoff
as tolerance. The previous follower fails that test; the retained one passes.
The saved upright drop has no observed panel intrusion at 120/240 Hz. This does
not establish universal nonpenetration: coarse simultaneous-contact and inverted
physical-hull overlap still need separate investigation.

The broader suite also exposed an AI merge defect: an intermediate marker on a
straight road truncated the forward merge distance, making a wide rejoin too
steep. Rejoining can now extend through collinear forward markers until a corner
or required gate. A component test checks both boundaries. The original mixed
stage-1 pack finish requirement passes without changing its time budget or AI
preset parameters.
