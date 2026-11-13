# November 13 contact playtests

## Ghosts and Magic half-pipe join

Stage 20 places two copies of `halfpipe.rad` side by side, 1,960 cm apart.
Each copy has finite side-wall proxies as well as the sloped surfaces. Java's
ordered contact pass lets the sloped surfaces carry the car through the join;
resolving every overlapping proxy is not equivalent to that source behavior.

Our wall repair made later walls eligible even after an earlier surface handled
a wheel. This exposed an internal cap and stopped Tornado Shark near the join at
both 21 and 120 Hz. It is a regression in that repair, not a new Java bug.

The repaired path now retains placed-model identity in immutable tracker metadata.
The wall exception repairs a model's own side-entry case; it does not replace
Java's ownership between different placed objects. A lazy query of the update’s starting probes
identifies an adjoining, identical support plane.
That handoff retains source priority when a larger step reaches the next piece's
surface and cap together. The exception also retains Java's approach-direction
condition. There is no contact timer, new force, fitted clearance or persistent
wheel geometry. The metadata affects only the existing `java_bug_fixes` policy;
the source path keeps its original ordered response. Agreement advances to v94.

`HalfpipeSeamRunner.java` runs extracted, unmodified `Mad.drive` against the two
original tracker sets. Removing the internal caps produces identical Java motion
and zero wall damage for all 24 updates. The Rust fixture independently checks the
authored model's tracker coordinates. Its active regression checks the same
cap/no-cap equivalence at 20, 21, 60, 120 and 240 Hz. The existing original dirt-ramp
side-entry regression must continue to pass.

## Car-to-car launch and opening-pack reports

The [moving contact comparison](car-contact-episodes.md) adds phase-by-phase
Java motion/damage qualification and records the subsequent AI changes.

The one-second contact report uses original Tornado Shark, Mighty Eight, Masheen
and Radical One models, with a Tornado target. It separates the first velocity
and damage changes from the later launch height. It is descriptive, not a golden
trajectory or a demand for equal outcomes across rates.

For the saved Mighty Eight head-on setup, the current experimental path reaches
about 223 cm at 21 Hz and 94 cm at 120 Hz. First damage is 960 in both cases.
Disabling experimental scaling at 120 Hz produces a roughly 27-metre launch;
removing the sustained-lift scaling is therefore not a complete solution.
Tornado and Masheen have zero `lift` in the original handling data, so they are
poor tests of that particular upward-launch effect. Masheen still has powerful
horizontal transfer and damage.

The original single-call and mixed-car Java impulse/deformation fixtures pass.
This does not establish equivalence over a complete encounter: contact duration,
repeated calls while bodies overlap, grip and reconstruction also matter. The
next collision investigation should trace those intervals rather than simply
increase a force or reduce damage until an endpoint looks right.

The opening report runs the actual NFM 2 campaign presets for stages 21/22, seeds
0–2 and ten seconds, with the human holding throttle. With normal bug fixes, the
six runs at 120 Hz eliminate 0–4 of seven cars; five have their first elimination
within 1.35 seconds. At 21 Hz the same presets eliminate 0–3 cars, with several
first eliminations much later. Disabling bug fixes gives still worse high-rate
examples, including six eliminated cars. This confirms the reported opening-pack
problem, but does not yet separate the collision model from attacking/traffic
choices. No AI or damage tuning was made to hide it.

## Majestic Duty and delayed rebounds

The actual stage-19 overlap report identifies the green `bumproad` at
(0, 250, -11200), the checkpoint approach at (0, 250, -14000), and the road end
at (1750, 250, -12250). The offscreen micro-motion capture uses those exact
objects and production track preparation. A 0.01 cm camera move switched 342
interior pixels between tan rough artwork and gray asphalt. Raised quads can
triangulate into a raised triangle and a completely flat triangle; routing the
whole quad as relief omitted the flat triangle’s coplanar ordering. Classification
now happens per rendered triangle. The source height, color and normal are
preserved, with no new shader. A CPU regression checks the mixed quad and the
Vulkan capture checks the originally unstable interior fragment.

Ghost/delayed rebounds remain an open playtest issue. Existing isolated landing
comparisons do not qualify the complete game as fixed.

Run the focused investigations:

```sh
cargo test -p nfm-sim --all-features halfpipe_seam -- --include-ignored --nocapture
cargo test -p nfm-sim --all-features report_car_contact_launch -- --ignored --nocapture
cargo test -p nfm-content --test opening_pack -- --ignored --nocapture
cargo test -p nfm-game majestic_rough_road_overlap -- --ignored --nocapture --test-threads=1
```

## Presentation

Position, lap and wasted counters use the top row; secondary information is
below. Look-behind follows `Medium.follow`: an initial two degrees per authored
update accelerates with the current offset, capped at twenty degrees per update.
Releasing returns quickly at first, then slows near forward. Interpolation keeps
the source timing while rendering at the display rate; a mid-update input change
starts immediately from the visible angle.
