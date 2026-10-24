# Rough-road recovery at higher simulation rates

The current baseline retains the original chassis candidate selection and the
existing elapsed-time scaling. No recovery tuning was merged from this investigation.

Reproduce the report without a renderer or AI:

```sh
cargo test -p nfm-sim --lib report_rough_ground_recovery -- --ignored --nocapture
```

The diagnostic loads the authored `bumproad.rad` model, including its generated
support triangles, and places Tornado Shark at five roll angles with initial
forward speeds of 0, 50 and 150 solver units. Each case runs five simulated
seconds at 21 or 120 Hz with neutral controls and seed zero. The reported settling
time is the first tick with `mtouch` and an upright capsized flag; it does not
claim sustained stable contact. The timer column measures accumulated supported
capsized time in original update units.

For a stationary, initially tilted car, first supported upright contact was:

| Initial roll | 21 Hz | 120 Hz |
| --- | ---: | ---: |
| 30 degrees | 0.095 s | 0.475 s |
| 60 degrees | 0.143 s | 0.475 s |
| 90 degrees | 0.190 s | 0.475 s |

The 120 Hz cases reach the existing ten-source-update partial-contact timeout
before being classified as fully supported. This reproduces delayed settling,
but does not establish which specific gameplay incident was reported.

The automatic self-righting timer is separate. Stationary 135- and 180-degree
cases recover at both rates; moving cars can remain intermittently supported
on the bumpy model. More frequent contact sampling changes which frames advance
that timer. It is not justified to shorten the timer to compensate for a different
contact or rotation trajectory.

## Rejected trials

The Java chassis heuristic combines a geometry-derived compression angle with
a signed one-degree fallback. Applying compression angles without timestep
scaling improved this settling example, but failed the existing straight ramp
entry sweep through 240 Hz, causing upside-down and backwards entries. That
trial was reverted.

A second trial scaled compression angles by the square root of elapsed source
time, while keeping the one-degree fallback proportional to elapsed time. This
was motivated by the small-compression behavior of `acos(1 - compression)`.
It passed the existing simulation suite and straight-ramp sweep, but did not
consistently improve recovery: some moving, capsized bumpy-road cases accumulated
less recovery time. That local approximation does not establish a sound extension
of the complete solver, so it was also reverted.

Next work should distinguish contact-induced wheel compression from motion-induced
wheel displacement before changing their response. Any retained adjustment needs
a mechanical explanation and checks for tilted settling, supported capsized
recovery, ramp entry and trick engagement. The report is diagnostic, not an
assertion that trajectories at different rates must coincide.
