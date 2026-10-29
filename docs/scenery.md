# Clouds and mountain backdrops

Track scenery is generated from stage declarations, rather than loaded from car
or object models. The reference is the pinned multiplayer
[Medium.java](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L992).

`clouds(r,g,b,blend,height)` specifies cloud color, its blend weight toward the
stage sky, and the cloud-layer height. The fourth value is **not coverage**;
zero gives the supplied cloud color and does not remove clouds. Cloud count and
distribution come from the `maxl/maxr/maxb/maxt` stage boundaries. Missing custom
track boundaries fall back to placed-object extents.

Clouds use Java's three smoothed rings, twelve outline vertices per ring, opaque
underside and six shaded faces between each pair of rings. Java used
`Math.random`; this implementation uses a separate visual seed derived from the
mountain seed, making repeated previews stable without consuming gameplay RNG.
`mountains(seed)` reproduces the original seeded ridge shapes, colors, placement
pivot and radius derived from the same stage boundaries. Seed zero is valid.

Java projected clouds using `P - camera/20` and mountains using `P - camera/30`.
Expanding each layer into world space by its divisor gives the equivalent
relative direction: `d*P - camera = d*(P - camera/d)`. The renderer applies the
normal centimetre-to-metre and Y/Z axis conversions afterward. This preserves
the distant movement using a single Bevy camera and normal depth testing.
Clouds no longer follow the camera horizontally. Mountain placement no longer
uses an approximate perimeter offset or mirrors the source Z bearing.

Each generated backdrop is batched into an ordinary Bevy mesh. Existing polygon
triangulation handles the outlines; vertex colors and opaque unlit materials
retain the painter's shading. Scenery casts and receives no dynamic shadows.
The race and preview cameras share a 20 km far plane. Stars sit behind the
expanded backdrops with their previous angular size. The menu overview hides
both backdrops along with perimeter artwork, keeping opaque clouds out of the map view.

Road fog would obscure this geometry at kilometre distances. Backdrop materials
therefore disable ordinary distance fog and bake the source cloud fog bands and
mountain sky/ground/fog color blend in backdrop coordinates. This uses a viewpoint
at the track center: camera-dependent altitude/color changes and the source's
viewport-specific pixel projection are not reproduced exactly. Geometry,
parallax and opaque shading are the current fidelity target.

Verification covers the extracted Java cloud generator with its random source
seeded to 7, the stage-1 mountain bearing/elevation from Java, all original stage
declarations, camera-relative coordinate equivalence and actual generated Bevy
mesh validity. No graphical playtest is implied by these CPU tests.

```sh
cargo test -p nfm-sim --lib scenery
cargo test -p nfm-content --test loading all_original_stages_and_car_definitions_load_into_a_simulation
cargo test -p nfm-game --bin nfm-game backdrop
```

Stage boundary metadata is part of content agreement. Content fingerprint v57 /
protocol 104 require matching multiplayer builds.
