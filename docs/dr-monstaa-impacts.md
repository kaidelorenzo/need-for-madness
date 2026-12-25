# Dr Monstaa offset impacts

Two effects show up in these examples. An opening wheel pair can trigger a
new transfer. A still-closing pair can also reuse speed imparted by the
previous exchange. The [approach guard](separating-car-contact.md) addresses
the first effect. The second depends on which wheels met on entry and how
their velocities changed before the next query.

## Reproduction

```sh
cargo test --locked -p nfm-sim --lib impact_analysis -- --ignored --nocapture
```

The tests run both policies in either build. Each car starts on a flat floor
at full power, facing forward, with centers 900 cm apart along Z. The opponent
is reversing. The tests run collision and drive passes with neutral input for
one second (21 updates for the source step). They omit race progression, AI
and destruction. Source means the fixture-checked Rust source step. These
particular offset encounters have not been run in Java.

Each cell gives raw damage to **Dr Monstaa / opponent**. Every point in these
rows was accounted for by car contact. The intervening drive passes added zero.

| Opponent | Speeds | X offset (cm) | Source | 21 Hz | 120 Hz | 120 Hz guarded |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Radical One | 120 / −120 | 140 | 688 / 1,222 | 699 / 1,222 | 1,422 / 1,351 | 1,168 / 1,128 |
| Tornado Shark | 200 / −45 | 210 | 1,291 / 2,595 | 1,291 / 2,595 | 2,037 / 2,673 | 729 / 2,106 |
| Mighty Eight | 120 / −45 | 210 | 480 / 3,880 | 355 / 3,995 | 972 / 6,007 | 316 / 3,979 |
| Mighty Eight | 120 / −45 | 280 | 370 / 3,337 | 370 / 3,340 | 726 / 3,102 | 356 / 3,257 |

## Radical One — why the guard leaves 1,168

Both the source and 120 Hz runs have **five damaging wheel exchanges** for
Dr Monstaa. What changes is which wheels transfer momentum and when.

| Phase | Source | 120 Hz |
| --- | ---: | ---: |
| First query with damage | 134 + 130 + 129 + 137 = 530 | 131 + 136 + 134 = 401 |
| Next query | 0 | 767 |
| Later opening pair (3, 2) | 158 | 254 |

The first source hit occurs at a longitudinal gap of 180 cm. At 120 Hz the
first hit occurs at 363.5 cm. The speed-dependent contact radius is similar
(333.6 and 331.7 cm), but it applies to individual probes. The source transfers
in order through (0,0), (0,2), (0,3), (1,0). At 120 Hz the order is (0,2),
(0,3), (1,2). Each transfer immediately mutates the velocities used by later
pairs, even though the guard reads direction at call entry.

At 120 Hz, track the forward channels for Dr Monstaa wheel 0 and Radical One
wheel 2. Both start with magnitude 119 in opposite directions. The (0,2)
exchange leaves them at +238 and +119. Then (0,3) accelerates Dr Monstaa's
wheel 0 to +357 and (1,2) accelerates Radical One's wheel 2 to +357.

The next drive pass limits each wheel to within 200 of its car's truncated
mean. The means are 148 and 75, giving ceilings of 348 and 275. After the
drive pass the wheels are at +348 and +271.8. They are closing again. Their
probe distance is 198.4 cm inside a 218.6 cm radius.

The important distinction is between **eligibility and strength**.
The approach check permits (0,2). The Z reverse push uses Radical One's
forward channel of 271.8, even though the difference between them is just
76.2. Dr Monstaa's reverse push coefficient is 1. Its damage input after
the threshold is about `271.8 × 2 × 1.27 × 0.52 − 100 = 259`, compared
with about 57 for a 119-speed return. Deformation sums integer contributions
over nearby vertices using the current mesh and random stream. This exchange
alone adds 767. The guard removes the later 254, leaving 401 + 767.

### Swap the movement after the first hit

Restore each post-impact snapshot, including its random stream. Advance only
drive for the stated interval, then query collision once. Each cell is damage
to Dr Monstaa from pair (0,2) on that query. No intermediate impacts occur.

| First impact captured at | One 120 Hz step | Six 120 Hz steps | One 21 Hz step |
| --- | ---: | ---: | ---: |
| 21 Hz | 394 | Outside radius | Outside radius |
| 120 Hz | 767 | 664 | 699 |

The first row shows how early resampling can introduce another impact.
The second shows why delaying the next evaluation alone cannot restore the
coarse result. The entry state already differs. In the six-step branch from
21 Hz, a different pair adds 240 despite (0,2) being out of range.

## Tornado Shark and Mighty Eight — opening pairs

Against Tornado at 120 Hz, Dr Monstaa takes 729 initially and 414 and 894 on
opening pairs at ticks 31 and 102. The guard removes both later hits. Source
damage was all on the initial query, so the guarded result undershoots it.

Against Mighty Eight at 280 cm offset, the first hit does zero damage to Dr
Monstaa. At 120 Hz the next query finds wheel (1,2) opening at +204 versus
+253.1. Its reverse push adds all 726. With the guard, a different pair (1,0)
closes three ticks later and adds 356, close to the source's 370.

At 210 cm offset, Mighty Eight takes 1,588 on first contact, 2,249 on opening
pairs, then 2,170 on two closing exchanges. The guard changes subsequent
motion, yielding 1,588 + 1,277 + 1,114. Subtracting the opening damage from
the unguarded total would predict the wrong result.

## Reading the traces

`PAIR` gives zero-based tick, longitudinal gap, dominant player, wheel indices
in directed order, probe distance / radius, signed center and pair dot products
(positive is opening), transfer bits (1 X, 2 Z), forward velocities before and
after each exchange, incoming lateral velocities and damage in directed order.
The X subtotal includes the X branch's vertical registration. `FORK` prints
the wheel channels before each independent query, then (0,2)'s distance,
radius, direction and damage to Dr Monstaa, plus damage to it across all pairs.
The cases were selected for large differences. They do not measure prevalence.
