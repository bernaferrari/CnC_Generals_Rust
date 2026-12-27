# Normal OTHER scheduled speed regression

## Current Rust behavior

Rust projects velocity onto the heading at the start of each step. The
scheduled tests bound the impulse by the signed speed gap and the available
acceleration or braking. They also check the selected heading, reflected
motion, slide direction and friction.

## Historical extraction and comparison

The public `tests/other_speed.rs` covers thirteen immutable original-backed scenarios through the authored loader, Worker-only object admission, public pose/velocity/move setup, and one scheduled fixed tick. It distinguishes the signed component-product speed metric from ordinary dot projection, and independently distinguishes the entry sample from a sample after rotation. Cached entry force direction remains a separate obligation. The rested slide is only an unchanged-direction sentinel; nonzero slide speed is outside this slice.

## Original authority and replay

`source-pins.json` pins six original files and every extracted block. The generator executes unchanged `Locomotor.cpp:2326–2404` (OTHER), `PhysicsUpdate.cpp:939–957` (signed forward speed), force/motive helpers, coordinate normalization, frame conversion and velocity-add statements. The original OTHER scalar is sampled before rotation and retained for force. Magnitude is the square root of the sum of squared component products; the sign comes from their sum, with zero selecting positive. Rotation outputs, body, clock, mass and template access are explicitly labelled harness providers. Original scheduler, full rotation, terrain, collision, friction and whole-frame trajectory do not execute in the extraction.

From this directory run `python3 generate_other_speed_oracle.py --output /tmp/new-other-speed-replay`, then `python3 verify_other_speed_oracle.py --run /tmp/new-other-speed-replay`. Both require a new output directory and the installed C++17 compiler; no download or Cargo is used. A source-only package can pass `--source-root <root>` containing the six exact pinned original paths. The default source root is this checkout. Source-file, block and manifest drift fail before compilation.

The fixture is `../../fixtures/other_speed_original.txt`, SHA-256 `8d1119310807f7d3abb1a781059888690629f5ba01e87cc6febf778b778188ef`. Its 26 rows use distinct raw-frame and host-impulse adapters; `fixture-schema.json` describes the 47 fields. The host adapter uses explicit prior host velocity, parsed/rebound host speed, and acceleration/braking times dt. Original XYZ maps to host `(X,Z,-Y)`. Projected displacement is labelled diagnostic, not original-engine position evidence. Supplied headings never come from candidate force or motion.

A nonturning diagonal distinguishes original speed 30 from dot 42.4264, reversing acceleration/braking at goal 36. The independent axis-input 30-degree turn distinguishes entry speed 30 from late speed 25.9808 at goal 27: original X impulse is -2.999998093, late sampling gives +1.019239426. Reflected cases, cancelling component products, negative diagonal and axis clamps, 90-degree and negative-speed turns, a masking diagonal-to-axis turn, a rested turn and a rested slide bound the selected behavior. Approach stays enabled but all selected goals exceed its slowdown distance.

The three labelled diagnostic mutations alter entry metric only, sample timing only, or both, while retaining original force direction. They change respectively 10, 8 and 16 force rows. Axis, negative-axis, rested turn and rested slide controls remain identical. The masking case would reject an incomplete entry-dot repair even though the current late-dot output coincides with original. Mutations are not original evidence. Verification requires byte-identical original fixture replay and all orthogonal control outcomes.

## Public measurement and limits

The test starts with an empty warm tick so the measured movement is due. It verifies pristine admission, mass one, authored parser/binding bits, no locomotor-field repair, no authoritative shadow coupling, no path/worker/weapon/containment/collision writers, no pivot/wander/reverse/braking/stun/freefall/held state, and unchanged nonzero entry velocity through `move_to`. Cancellation explicitly selects positive 30 despite zero sign sum, while negative cases retain -30. The approach margin is independently guarded.

Entry values, requested normalized heading, scalar inputs, and the observed output yaw/direction are recorded before production changes, then matched exactly in baseline/candidate evidence. Fixed tolerances against the separately supplied original headings allow pre-existing matrix/trigonometric differences; force never generates a heading expectation.

Default lateral friction and public ultra-accurate extra friction stay active. `previous_velocity_change()` captures the pending change before gravity and friction. The shared `physics_friction::marched_velocity` helper reverses lateral or aerodynamic drag to recover the velocity used for marching. Subtracting entry velocity gives the impulse. Both marched velocity and impulse are compared with frozen original host rows. Lateral friction is separately checked, and actual XZ displacement must equal marched velocity times dt. The force tolerance is 3e-5 and position tolerance 2e-5 host units; Y is not reconstructed. This is bounded force-stage evidence, not original whole-frame or full-trajectory parity.

The production scope is normal non-slide OTHER. TWO_LEGS, Hover, Wings, Treads, Climber, Wheels, nonzero slide semantics, persistent state, serialization and ownership remain outside this correction.

## Executed boundary

Accepted baseline `24fd064777a33a6b219299a111cbe0945cfab4ba` passed six tests, including the all-case admission/heading/friction control, and failed eight intended original-adapted marched-X force comparisons. The test and fixture were frozen before production editing. The baseline reused the prior verified Main library: both rlib/rmeta hashes, sizes and mtimes matched the accepted build, and all 2,448 tracked Main production-source mtimes stayed unchanged. Cargo rebuilt the new test executable, whose identity was retained outside its mutable output path.

The candidate passed all fourteen focused tests and 119 adjacent tests: **133 passed, zero failed, one pre-existing ignored alliance-save test**. Its Main library and focused executable genuinely rebuilt and have distinct hashes and newer mtimes. Independent review replayed both retained executables with the same red/green results. All 39 frozen entry/request/heading observations match exactly, as do five full control outputs. Maximum marched-velocity component error was 2.384185791015625e-7 against the original host adapter; maximum impulse error was 1.9073486328125e-6 and the diagnostic displacement residual using Python double arithmetic at ideal 1/30 was 3.0517578125111022e-6. The Rust position assertion independently uses its actual f32 DT, with the fixed 2e-5 tolerance.

The original 26 rows replayed byte-for-byte in the checkout and in a copied source-only tree without Git. Source, pin-manifest, frozen-fixture and generated-output drift rejection checks passed. Scoped Rust 2024 formatting, whitespace, LOC and unsafe ratchets passed, with unchanged allowlists. Fresh default-feature, offline, locked, single-job public integration compilation supplies native Main type-check evidence. No separate check/release/internal profile was created. `bd` was unavailable in the canonical environment; no issue mutation was possible.

This correction adds only a stack-local signed scalar for normal non-slide OTHER before rotation and uses it ahead of the previous fallback. No new public API, owner, ambient state, unsafe boundary or serialization field is introduced. Existing cached force direction remains separate and unchanged; all existing direction/slide controls pass. Nonzero slide, other appearances, original whole-frame ordering, retail gameplay and WASM execution remain outside the evidence.
