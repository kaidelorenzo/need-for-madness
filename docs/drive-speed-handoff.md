# Drive-speed handoff across variable timesteps

Implementation following `1caf2fa`, under the existing default experimental flag.
This addresses the [rough-road reacquisition investigation](rough-road-reacquisition.md).
The ordinary source-derived path retains its original reset.

The later [ordered-burst restoration](rough-road-velocity-clock.md#removal-observations)
removes probabilistic rough sampling while retaining this handoff. The report
numbers below describe the earlier sampling checkpoint.

## Source operation and adaptation

[Mad.drive L854–L867](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L854)
applies a whole update of tyre grip, then replaces scalar driving speed with
physical wheel speed. Simply retaining the reset after each much shorter grip
update discarded most of the pending drive demand before it could transfer.

The experimental path now retains a **remaining traction allowance** for that
handoff. It is derived from the existing grip bound, not a fitted duration or
additional force:

1. On the first supported update with pending speed reconciliation, initialize
   the allowance to one source update's projected grip capacity, `G`.
2. Apply normal per-axis wheel corrections using `grip * h`, exactly as before.
3. Consume allowance using `R = max(0, R - G * h)`.
4. Keep scalar drive demand within the remaining allowance around measured
   physical speed: `speed = physical + clamp(requested - physical, -R, R)`.
5. Finish synchronization when the allowance is exhausted or mean horizontal
   wheel velocity reaches the current target.

`h` is elapsed authored-update time. `G` includes the car/surface/steering grip
bound projected onto the driving direction: per-axis grip times
`abs(sin(heading)) + abs(cos(heading))`. Initialization uses the first supported
step's capacity; subsequent supported steps consume capacity at their current
grip rate. This also accounts for changed direction or surface friction during
the handoff.

No wheel velocity is changed by synchronization itself. It only bounds pending
drive demand while the existing grip correction transfers motion. A full
source-sized step consumes the allowance in one pass and produces the original
complete reset. Fine ticks do not receive a source-sized impulse each time.
There is no extra simulation clock, hidden physics substep, arbitrary grace
period, rate-specific coefficient or new user setting.

This is a purposeful extension of the source's coupled grip/reset operation,
not a claim that dimensional analysis uniquely determines a drivetrain model.
Its benefit is established by the isolated motion regression and wider reports.

## Contact lifecycle and deterministic state

The source pending-reconciliation flag remains armed until the handoff completes.
Partial support pauses the allowance without consuming or replenishing it. Loss
of all support, capsize or repair cancels the current allowance; a later landing
can start a new handoff. An unrelated driving-state change also clears stale
allowance.

The optional remaining capacity lives in `Integration`, alongside the other
adaptation state. Snapshot cloning/restoration and canonical digests include it.
Tests roll back through pending handoffs at 120 and 240 Hz and check that both
presence and value change the digest. No presentation or input state feeds it.

The diagnostic CSV adds `handoff_remaining` and `reset_complete`. Partial scalar
adjustments remain observable; the full-road reconciliation count records
completed handoffs rather than counting every partial adjustment as a new event.

## Results

Continuously supported flat ground, physical speed 200, driving demand 230,
held throttle, zero pitch/roll. The source result is independently confirmed by
extracted Java.

| Clock | Sample time | Before: physical wheel speed | After |
| --- | ---: | ---: | ---: |
| Source | 48.182 ms | 220.000 | 220.000 |
| Baseline21 | 47.619 ms | 219.766 | 219.766 |
| Default21 | 47.619 ms | 219.766 | 219.766 |
| Default120 | 50 ms | 205.000 | 220.000 |
| Default240 | 50 ms | 204.000 | 220.000 |

Reverse drive demand and headings 0°/45°/90°/180°/270° also retain the source's
short-window response within projected integer-target quantization at
60/120/240 Hz. The existing regression's tolerance is unchanged.

For the eight shared source-generated rough bursts, mean physical forward speed
near 289 ms changes from 211.25 to **214.50** at 120 Hz and 210.00 to **213.88**
at 240 Hz. The source is 219.50 and default21 remains 218.63. That improvement is
smaller than the fully supported probe because different contact sequences and
time spent without support remain.

Five-second grade-3 ensembles from rest, eight seeds, normal power updates:

| Default clock | Before physical horizontal speed | After | Before body-lift RMS | After |
| --- | ---: | ---: | ---: | ---: |
| 21 Hz | 195.45 | 195.80 | 27.71 cm | 29.31 cm |
| 120 Hz | 141.73 | 177.25 | 6.59 cm | 13.54 cm |
| 240 Hz | 115.50 | 171.08 | 5.35 cm | 13.03 cm |

These are improvements in physical wheel motion, not merely displayed scalar
speed. High-rate rough-road behavior is **still not matched** to default21.
Grade-4 default21 RMS lift also increases from 58.47 to 74.37 cm, while the
120 Hz value increases from 12.16 to 20.11 cm. This wider change remains visible;
it is not tuned away by weakening rough impulses or reverting the handoff.

## Verification and remaining work

- The previously failing continuous-support acceleration regression passes.
- Forward/reverse and rotated-heading cases pass without changing old assertions.
- Pending-state GGRS rollback, snapshot hashing, partial-support pause, airborne
  cancellation and repair cleanup pass.
- Independent Java reference verification passes; the ordinary-path rows in the
  20,208-case matrix are unchanged.
- The same matrix has zero experimental motion alarms and zero nonfinite states.
  Its existing neutral-slanted first-rebound classification failure remains.
- The full simulation suite reports 205 passed, 14 known failures and 47 ignored.
  Strict Clippy passes. All 57 networking library tests pass when local socket
  creation is allowed by the execution sandbox.

The next useful work is the remaining rough contact/reacquisition sequence,
particularly intermittent corner support and the partial-support timer. Compare
that separately from this drive-demand handoff. Do not add more rough strength
to compensate for a contact-state problem.

```sh
cargo test -p nfm-sim --lib reacquisition -- --include-ignored --nocapture
cargo test -p nfm-sim --lib drive_handoff -- --nocapture
cargo test -p nfm-sim --lib report_shared_rough_burst_traction -- --ignored
cargo test -p nfm-sim --lib report_rough_road_feedback -- --ignored --nocapture
```

Race fingerprint v49 / protocol 96 separate this physics from older multiplayer
builds. All peers and authoritative servers need the same build.
