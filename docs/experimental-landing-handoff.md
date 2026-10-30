# Experimental landing handoff (model v67)

Historical checkpoint: the [current v68 foundation](physics-model.md) retains
Java's temporary probes and endpoint response. Persistent-patch/peak behavior
and the results below are preserved on `experiment/persistent-impact-patch`;
they are not the current baseline.

`experimental_scaling = true` now includes the formerly separate peak/rate
rotation candidate and retained virtual-probe travel. This is a runnable
experimental model, not a claim that arbitrary-rate landings are fully solved.
The ordinary comparison path remains available. Matching clients/servers require
content model v67 and protocol 114.

## What changed

Java's transient probes encode both motion and deformation. Reconstructing the
rigid car every short tick can discard the incoming travel of corners that have
not yet reached the ground. The earlier
[test-only intervention](probe-displacement-investigation.md) demonstrated this
loss without introducing a new bounce gain.

The runtime now saves the centroid-free difference between corrected probes and
rigid anchors during an initial, staggered contact wave. A bit mask tracks the
initially descending channels which have not received their first actual
positive-to-negative contact response. The displacement is stored in body-local
coordinates and transported with subsequent body rotation, including commanded
rotation. It never changes the source's stored wheel velocities.

The candidate ends the carry when those channels have all reflected, or when a
fully supported patch settles without an outgoing bounce. Changing between the
source's wheel and roof support geometry invalidates the previous representation;
repair also clears it. No elapsed-time release threshold or decay coefficient
is added. **This event-based ending remains an incomplete model choice:** it
still discards nonzero collision-probe deformation.

The carried residual is centered before storage, so it does not cancel commanded
translation or undo a positional body correction. Wall traversal now starts from
the same probe geometry used by the rest of the movement pass. This consistency
does not qualify the existing wall response itself.

The saved state includes the local displacement, pending mask and source support
offset. It participates in snapshot equality and the canonical desync digest.
Tests replay every tick through the contact wave at 21/60/120/240 Hz, verify every
saved field affects the hash, and exercise repair, ordinary-path isolation,
centroid preservation and rotation transport.

The nonlinear angular response also includes the preserved v66 changes: treat
all compression-driven contact rotation as an authored rate, and evaluate the
maximum compression traversed within the reference chord instead of losing it
when its endpoint re-expands. These deliberately change Java's endpoint behavior,
including at native rates. They are not presented as uniquely required unit
conversions. No floor restitution coefficient or bounce-strength gain changed.

## Measured progress and tradeoffs

The combined-angle Tornado cases use 40° roll, 25° pitch, forward 282 and initial
floor gap 75 cm. Values are maximum rigid-wheel clearance during a fixed
three-second window. Source samples come from the pinned Java reference path;
these measurements are observations, not acceptance targets.

| Fall | Java | Previous v64, 120/240 Hz | Current v67, 120/240 Hz |
| --- | ---: | ---: | ---: |
| Descent 80 | 82.94 cm | 66.00 / 54.10 cm | 88.26 / 88.66 cm |
| Descent 220 | 846.48 cm | 829.88 / 423.68 cm | 855.89 / 795.40 cm |

The larger fall's total first-rebound roll/pitch travel is 80.50°/56.05° at
120 Hz and 71.71°/52.43° at 240 Hz, versus Java's 68°/57°. The initial contact
wave now completes at 50 ms for both high rates. The largest per-tick roll turn
in that episode is about 6.12°/3.05°, rather than interpreting a large geometric
repair as an instantaneous turn.

![Landing trajectories and initial-contact response](figures/landing-handoff.svg)

The upper row shows clearance through 2.5 seconds, including later rebounds.
The lower rows show only the initial 0.5 seconds. Angular curves are unwrapped,
so angle wrapping is not drawn as a false discontinuity. The plot includes the
previous v64 implementation and the current 21/120/240 Hz model, not just the
most favorable endpoint.

A 20-case short-drop subset per high rate (five orientations, descents 80/220,
zero/full forward motion) gives a mixed picture. At 120 Hz, clearance is closer
to Java in 12 cases, farther in four and unchanged in four; at 240 Hz the counts
are ten/six/four. Median absolute clearance differences increase from
16.77 to 27.89 cm and 24.22 to 36.41 cm respectively. Pure bank45 descent-80
landings bounce about 76–77 cm instead of Java's 33.68 cm. Thus this is meaningful
progress on the combined-contact failure, not uniform source parity.

The direct fixed-heading geometric orientation fit was also tested separately.
It reduced the combined large-fall 120/240 Hz clearances to 350/286 cm and the
smaller ones to 33/25 cm. It avoids persistent geometry but does not resolve the
lost-travel response. It was not layered into this candidate.

## Explicit unresolved problems

- **Probe release:** in the larger combined fall, ending the carry drops about
  98/94 cm of residual geometry at 120/240 Hz. The following probe-start jump is
  measured explicitly by `nfm-high-fall-handoff.csv`. This is not a one-metre
  jump in the displayed body, but it can affect subsequent contact eligibility.
- **Rigid reach:** some impulses occur while the corresponding rigid anchors
  remain clear of the floor. The active floor-reach test still fails; carrying
  deformed probes does not make that assertion pass or make the issue disappear.
- **Coarse response:** Tornado's smaller 21 Hz combined-angle drop rotates
  about 162° in roll during its rebound, versus Java's 50°. A broader matrix
  finds one new motion alarm: La Vita Crab, nose45, descent220, gap35, slope15,
  forward120, at 21 Hz. It pitches 44.0° -> 87.5° -> 165.9° in consecutive ticks.
  `a_coarse_nose_landing_on_a_slope_does_not_flip_instantly` reproduces it using
  the actual game simulation and remains failing; no alarm budget was relaxed.
- **Existing overlap:** the separating-supported-corner penetration check now
  fails in addition to the previous stable failure set. Its assertion is kept.
- **Interactions:** commanded-rotation transport and repair have mechanical
  tests; those tests do not establish complete ramp, wall, rough-ground or
  multi-car handling quality.

The next isolated investigation should explain the coarse contact rotation
before attempting to remove the release discontinuity with another reset rule.
Neither a bounce gain nor an arbitrary offset-decay duration is justified by the
current evidence. The candidate remains in the existing experimental flag so
these interactions can be improved together rather than abandoning the rebound
improvement whenever another scenario changes.

## Reproduction and verification

```sh
cargo test -p nfm-sim --all-features --lib runtime_travel
cargo test -p nfm-sim --all-features --lib probe_travel
cargo test -p nfm-sim --all-features --lib report_high_fall_rebound -- --ignored
python3 crates/nfm-sim/tests/support/plot_landings.py \
  /tmp/nfm-high-fall-phases.csv /tmp/landing-handoff.svg
cargo test -p nfm-content --test landing_matrix \
  a_coarse_nose_landing_on_a_slope_does_not_flip_instantly -- --nocapture
```

The optional plotting script requires matplotlib and numpy and streams the large
phase CSV. `--baseline PATH` overlays another run's phase CSV; the checked-in
figure uses v64's preserved measurements. The handoff report records pending
masks, retained/discarded displacement, actual probe resets and angular steps.

Verification: 274 simulation unit passes, 12 failures (the previous 11 plus the
separating-corner check), 60 ignored. The updated weak-mode controls explicitly
select expanding chords; their existing error budgets were not increased. The
side-rebound travel check now starts at the actual carried `probe_start`, rather
than counting the new saved displacement as another velocity impulse.
Four source integration checks and seven rollback/replay tests pass. The ordinary
canonical replay reproduces its previous fingerprint when only the new absent-
state hash marker is removed; the new golden fingerprint includes that marker.
All 11,184 source/ordinary rows in the 20,208-row matrix are byte-identical.
All 9,024 experimental rows remain finite; there is one motion alarm, reproduced
above. The seven prior active landing-matrix checks and five scheduled-roughness
checks pass; the newly added coarse regression fails. Strict Clippy across
simulation, content and networking passes. Network tests report 56 passes and
one setup-timeout failure; that test passes when rerun alone with UDP permitted.
