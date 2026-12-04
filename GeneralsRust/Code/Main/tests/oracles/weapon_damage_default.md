# Original unnamed weapon defaults

`weapon_damage_default.rs` uses the public template/admission/AttackObject/update
route. Its expected independent `Explosive` / `Normal` pair is grounded in the
original `WeaponTemplate` constructor and `dealDamageInternal` copies preserved
by this partial extraction.

`generate_weapon_damage_default.py` checks the three complete original file hashes, selects twelve
unique enum/default/getter/copy spans, and writes a small C++ harness plus
`extraction.json`. `output.txt` is the captured output: speed, radius, DamageType
ordinal, DeathType ordinal. All six rows are EXPLOSION (0), NORMAL (0).

Expected rows and pins are in `../fixtures/weapon_damage_default/`.

Reproduce from this directory with an explicit repository root and output folder:

```sh
python3 generate_weapon_damage_default.py --root /path/to/repository --out /tmp/weapon-default-oracle
c++ -std=c++17 -O0 -g0 /tmp/weapon-default-oracle/weapon_default_original.cpp -o /tmp/weapon-default-oracle/oracle
/tmp/weapon-default-oracle/oracle
```

The extractor's default root records the original cloud checkout. Use
\`--root\` for another checkout. The C++ harness checks the independent damage
and death defaults from Weapon.cpp. It substitutes the surrounding structs
and supplies speed and radius values itself.

The Rust integration fixture now parses a fresh Weapon.ini row into the
receiving world's catalog and fires through an ordinary AttackObject order.
The omitted WeaponSpeed cases exercise the constructor's 999999-unit
divisor, which is effectively immediate for this encounter. The zero-speed
case asserts that the shot stays queued at the x87 integer-indefinite frame
offset and that the victim's health and damage type stay unchanged during
the observed updates.

The finite shots travel ten units at two units per logic frame. C++
Weapon.cpp:998–1063 computes the fractional quotient. BaseType.h:204–225
adds the largest f32 below one before truncation. At five frames the addition
rounds to six as f32, so the fixture checks both that exact queued deadline
and the health and damage type on arrival. The queued snapshot also checks
source and victim identity and the independent damage and death types.
