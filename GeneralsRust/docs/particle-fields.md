# Particle shaders for mods

Use the **same ParticleSystem.ini, map.ini and images** in both games.
The Rust renderer already ships seven styles. It selects them for specific
retail effects only when their decoded artwork matches the original.
Replacement artwork, new system names and unrelated effects sharing a
texture retain their original sprite rendering by default.

To customize the look, copy [ParticleShaders.ini](ParticleShaders.ini)
to `Data/ParticleShaders.ini` in the mod. Keep it outside `Data/INI`.
The file is optional and uses one line per existing particle system.

```ini
; Name from ParticleSystem.ini = style [motion] [density]
AnthraxFieldLarge = Mist 0.6 0.85
RadiationFieldMedium = Radiance 0.5 0.8
ChimneySmoke = Plume
MortarDebris = Grit 0.8 0.9
FireSmall = Image
```

Use the exact system name. Style names ignore case. Restart the match to
reload styles. A later valid line replaces an earlier choice for the same
system. Unknown systems are skipped, so maps can share one preset file.

| Style | Compatible sprites | Appearance |
| --- | --- | --- |
| Auto | Any | Restores automatic selection |
| Image (or Classic) | Any | Displays the authored image unchanged |
| Mist | Ground, additive | Two layers of drifting mist |
| Radiance | Ground, additive | Steady glow with moving highlights |
| Ripple | Ground, additive | Uneven crest and a trailing ring |
| Flame | Additive | Flame tips sway while the base stays anchored |
| Plume | Alpha | Rolling smoke, dust and steam with soft edges |
| Grit | Alpha | Scattered dirt with an irregular, feathered outline |
| Foam | Alpha | Moving detail in water spray and wakes |

The main menu beach uses Plume for `MortarDust` and Grit for
`MortarDebris`. Each keeps its own texture, color and timing. Use
`MortarDebris = Image` to restore just the original dirt sprite.

Motion ranges from 0 to 2. Density ranges from 0.25 to 2. Both default
to 1. Setting motion to 0 freezes the internal animation. The emitter can
still move, rotate and fade. Density changes brightness for additive
sprites and opacity for alpha sprites.

The shader uses the image already named by `ParticleName`. Mist and
Radiance read the red and alpha channels as a mask. The other styles
keep the image colors. An explicit style works with custom artwork.
An incompatible blend mode or particle type keeps the ordinary renderer.
These choices do not change particle lifetime, gameplay or saved state.
