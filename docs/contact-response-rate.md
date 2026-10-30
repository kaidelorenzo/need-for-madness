# Contact compression in authored displacement units

Historical investigation. The [current v68 contract](physics-model.md) defines
the active architecture and complete slope-controller clock. The measurements
and intermediate model descriptions below are preserved for comparison.

Model v64 / protocol 111 replaces the experimental partial-contact square-root
clock. It retains the [source-shaped virtual probes](virtual-probe-clock.md),
source contact order and restitution, free angular-rate curve, direction rules,
equal-post-velocity guard, weak response and strongest-pair selection. The
ordinary Java comparison path is unchanged. There is no new setting, persistent
state, bounce gain, angular ceiling or hidden low-frequency loop.

## Why the angle multiplier was insufficient

For a tilted pair touching a floor, motion-generated squared shortening is
`A*h - B*h*h`. Java's compression response is nonlinear:

```
Phi(edge) = acos(length(edge) / rest_span)
```

Multiplying that sampled angle by `sqrt(h)` gives the right leading order near
zero shortening, but does not recover the authored response rate for finite
steps. It also weakens a fixed geometric correction for overlap already present
at the start. An angle multiplier cannot distinguish those two contributions.

The replacement normalizes displacement first, then applies the original
nonlinear map. This extends the same reference-unit rate interpretation already
used for free angular response.

## Separate geometry from motion

For each source wheel pair, define edges in centimetres:

```
e0 = starting edge
eg = starting edge after pre-existing geometric contact repair
ef = actual free edge after this tick's travel
ec = actual corrected edge after the ordered contact pass

G = eg - e0                    # existing geometric correction, cm
C = ec - ef                    # total observed correction, cm
V = (C - G) / h                # movement-generated correction, cm/authored update
```

Starting points are copied into transient bookkeeping. Only floor/raised/slope
planes actually encountered by this tick's real contact pass can repair that
copy. Their original contact predicates, slope depth window and geometric reach
are retained.
Finite trackers must also contain the initial point: entering a patch by motion
must not become pre-existing support against its infinite plane extension.
This bookkeeping does not project the real car a second time or change rates.

Let `u` be the relative vertical wheel channel, in cm/authored update. Source
horizontal probe travel is shared translation, so it cancels from a pair edge.
Evaluate the reference virtual chords algebraically:

```
reference_free      = e0 + (0, u, 0)
reference_corrected = reference_free + G + V

geometric_turn = Phi(eg) - Phi(e0)
contact_rate = Phi(reference_corrected) - Phi(reference_free) - geometric_turn
turn = h * free_rate + geometric_turn + h * contact_rate
```

`Phi` uses the existing geometric domain handling for stretched/compressed
pairs; that domain handling is not a new angular-speed cap. The existing source
guard, direction, weak response and pair selection still surround this formula.
Continuing full-patch fitting remains a separate experimental branch.

## Properties checked before whole landings

- **Authored unit:** at `h=1`, `G` cancels from the reference corrected edge and
  the geometric turn cancels from rate composition. The compression branch
  recovers the unrounded combined source response, subject to existing geometry
  representation differences and the separate direction/fallback rules.
- **Affine contact motion:** when `C(h) = G + h*V`, the reference chords are
  independent of tick duration. Contact motion therefore contributes a rate
  integrated with `h`, rather than a square-root approximation to that rate.
- **Fixed overlap:** when no motion changes the projection, `C=G`; the geometric
  contribution remains unscaled. Position repair is not divided by time.
- **No contact change:** an unchanged compression ratio adds no contact turn.
  Free response, translation invariance and the equal-velocity guard remain.

The isolated regression covers two spans, three tilts, two overlaps, two descent
rates and four durations. It fails with the previous square-root clock. A real
Tornado simulation repeats frozen partial-floor motion at 20/21/60/120/240 Hz
and independently calculates the authored chord response; it also fails with
the old clock. Its fixture adjusts the initial gravity phase solely to hold
probe travel constant across samples; there is no runtime gravity compensation.
The existing fixed-geometric-response check now passes without increasing its
tolerance. Slope bookkeeping is checked against independent normal/tangent
coordinates, including rejection of initial points outside the finite tracker.

## Whole-episode observations

Tornado, roll 40°, pitch 25°, gap 75 cm, forward channel 282. Heights are the
first-rebound minimum-probe clearance; they were not used to choose coefficients.

| Descent | Java | Before 21 / 120 / 240 Hz | New 21 / 120 / 240 Hz |
| --- | ---: | ---: | ---: |
| 80 | 82.94 cm | 111.68 / 25.11 / 36.81 cm | 111.69 / 66.00 / 54.09 cm |
| 220 | 846.48 cm | 817.98 / 256.37 / 293.41 cm | 819.26 / 829.88 / 423.67 cm |

For the larger fall at 120 Hz, initial mean upward rate changes from 62.04 to
106.80, versus Java's 103.00; whole-rebound roll/pitch travel changes from
47.62°/42.03° to 59.63°/49.53°, versus Java's 68°/57°.
The 240 Hz deficit remains substantial. Different contact grouping, changing
active constraints and reconstruction still need tracing; these results do not
justify an extra restitution multiplier.

This is a local authored-response extension, not an exact continuous solution of
all Java heuristics. Existing overlap feedback, finite-edge transitions, mixed
constraints and full-patch fitting remain qualification boundaries. The next
investigation should compare the earliest differing contact/rate/rotation phases
in the 120/240 Hz large fall, keeping this derived clock fixed.

## Verification snapshot

- Full simulation units: **263 pass, 11 existing failures, 57 ignored**, versus
  259/12/57. The fixed-geometric-response check now passes; there are no new
  failing test names. Existing motion/penetration/recovery checks are retained.
- The complete 20,208-row matrix has identical Java/ordinary rows before/after.
  All 9,024 experimental cases remain finite with zero motion alarms. Of those
  rows, 7,965 change. Maximum-episode penetration medians at 120/240 Hz change
  from 15.14/8.90 cm to 8.62/5.94 cm; 95th percentiles change from 52.80/44.30 cm
  to 50.93/25.21 cm. These remain descriptive measures, not fitted targets.
- Four Java-reference integration checks, seven rollback checks, four protocol
  checks, nine multiplayer manifest checks and strict Clippy pass. All seven
  active landing-matrix checks and five scheduled-roughness checks pass. The
  landing sweep retains six failures; authored-track continuity fails only on
  unchanged ordinary-path scenarios.

```sh
cargo test -p nfm-sim --lib compression_tests
cargo test -p nfm-sim --lib partial_floor_contact_uses
cargo test -p nfm-sim --lib experimental_clock_keeps_projection_geometric
```
