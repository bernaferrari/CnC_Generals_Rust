# Ground mist and radiation glow for mods

The Rust renderer accepts an optional `FieldShader` line inside a `ParticleSystem`.
For example, put this override in a map’s `map.ini` for slower, lighter mist.

```ini
ParticleSystem AnthraxFieldLarge
  FieldShader = Mist 0.6 0.85
End
```

The map inherits the existing particle definition. The change affects the image
only. Particle timing, placement, color animation and gameplay stay the same.

| Setting | Result |
| --- | --- |
| `Auto` (default) | Uses mist for known retail poison fields and Radiance for radiation fields with the original decoded EXPuddle pixels. New system names and replacement artwork use the classic sprite. |
| `Classic` | Always uses the original sprite, even with retail artwork. |
| `Mist` | Opts a compatible effect into mist with normal motion and density. |
| `Radiance` | A low glow with slowly moving highlights. Uses one mask sample per pixel. |
| `Radiance 0.5 0.8` | Half-speed movement with a softer glow. |
| `Mist 0 1.2` | Freezes internal drift and increases brightness by 20%. The particle can still move, rotate and fade. |

Both Mist and Radiance accept two optional numbers. The first number controls motion from 0 to 2. The second controls density
from 0.25 to 2. Each defaults to 1 when omitted. Density scales the additive
light contribution, so bright overlapping fields can saturate.

For a custom effect, use `Type = PARTICLE`, `Shader = ADDITIVE`,
`IsGroundAligned = Yes` and a `ParticleName` pointing to a grayscale mask.
Both shaders read red and alpha for the pattern and take their tint from
the particle colors. Other particle types and blend modes keep their normal
renderer. Use Classic for multicolor sprites.

Keep this line in Rust-specific overrides. The original C++ parser does
not recognize the extension.
