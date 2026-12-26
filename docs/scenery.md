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
expanded backdrops with their previous angular size. After the menu reveals the
preview, backdrops and perimeter artwork stay visible as the camera descends.

## Atmospheric shading policy

Backdrops use an unlit forward `ExtendedMaterial<StandardMaterial, BackdropTint>`.
Ordinary Bevy road fog is disabled: applying a road-space fog range to geometry
expanded by 20×/30× would obscure it and double-apply the atmosphere. A small
embedded fragment shader instead evaluates the source palette from the current
camera each frame. Mesh geometry and vertex colors remain static.

The preserved rules are explicit:

- Cloud color crosses the original sixteen fade bands, blending toward the
  snapped fog color with Java's fog weight and integer narrowing after each
  blend. The `fade[7]` visibility limit is evaluated at draw time.
- Mountain tint uses horizontal ridge distance, actual camera altitude in the
  source Y-down coordinates, and the original ground/sky/fog blend, including
  its 3.5 minimum and 0/10 visibility limits.
- One constant distance sample per authored cloud face, or per mountain ridge,
  preserves flat painter shading across triangulation edges. Samples are stored
  in the untextured mesh's two UV channels. They are world-space data, not texture
  coordinates or a camera position baked during loading.
- Sky tint follows the live presentation sky, including storm flashes. Small
  material uniforms update when the sky changes; camera position comes from
  Bevy's existing view binding. No meshes are rebuilt for camera movement.
- Palette arithmetic occurs in byte sRGB as in Java, then converts to linear
  color for Bevy's normal HDR/LDR display transform.

The deliberate adaptation is the **distance metric**: camera-to-face/ridge range
in authored backdrop units replaces Java's distance after viewport-dependent
pixel-origin offsets and painter rotations. At a fixed camera pose, window size
and DPI therefore do not change fog distance. We retain the source color response rather than trying
to reproduce its pixel projection or every intermediate coordinate truncation.

Visibility is evaluated in the fragment shader, so a cloud or ridge hidden from
one position can become visible from another. No scenery is permanently omitted
using a track-center viewpoint. The material skips the default depth prepass
and shadows, preventing a discarded backdrop from leaving invisible occluders.
Ordinary visible fragments still use the scene's depth buffer and single camera.

Verification covers the extracted Java cloud generator with its random source
seeded to 7, the stage-1 mountain bearing/elevation from Java, all original stage
declarations, camera-relative coordinate equivalence and actual generated Bevy
mesh validity. A real offscreen software-Vulkan test additionally checks twelve
HDR/SDR images against independently evaluated Java color formulas, including
fog-distance changes, altitude changes and visibility limits. A depth-prepass
camera and geometry behind each test face verify that discarded scenery leaves
no invisible depth occluder. Display conversion and readback allow two byte
values of channel error. This validates the shader
at those cases; a human playtest of the complete scenery remains separate.

```sh
cargo test -p nfm-sim --lib scenery
cargo test -p nfm-content --test loading all_original_stages_and_car_definitions_load_into_a_simulation
cargo test -p nfm-game --bin nfm-game backdrop
# Requires a graphics adapter (software Vulkan is supported):
cargo test -p nfm-game --bin nfm-game backdrop_shader_matches -- --ignored --nocapture
```

Stage boundary metadata is part of content agreement. Content fingerprint v57 /
protocol 104 require matching multiplayer builds.

## Ground placement

The texture bake follows the original stage coordinates, with rows increasing
along legacy +Z. The field uses the same world conversion as the road meshes.
Its first row lies at the maximum world Z and its last row at the minimum.
Both the preview and the race use this mapping.

## Distant ground in the menu

The preview keeps the textured field and fades the surrounding ground into the
stage haze over 150 metres. The fade shares the field's ground texture and fog.
An offline race can reuse the preview's stage. Both ground meshes are registered
when the preview is built, so the handoff selects the full race mesh and hides
the fade. Returning to that stage in the menu restores the smaller field and
its fade.
