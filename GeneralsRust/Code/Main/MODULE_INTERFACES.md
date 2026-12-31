# Game module interfaces

These interfaces describe the current non-network Rust port. C++ remains the behavior
reference. Menus and the HUD continue to use the existing renderer and UI; no GPUI migration
is part of this architecture.

## Dependency direction

| Owner | Responsibility | Dependencies and consumers |
| --- | --- | --- |
| `generals_game_domain` | Canonical host object ID, faction value, combat particle kind, AI difficulty | Depends on serde. Main and Presentation use the same types through reexports. |
| `generals-sim` | Fixed-step driver, recurring updates, grid search, authored weapon and armor rules | Owns frame advance, catch-up and command continuation accounting, wake scheduling, and receiving weapon and armor rules. Main supplies world callbacks, command payloads, presentation, and the receiving RNG. |
| `generals_presentation` | Frozen events, HUD records, objectives, command buttons, weapon visual dispatch records | Depends on GameDomain, serde and glam. Does not depend on simulation, assets, UI widgets or GPU types. |
| Main `presentation_frame` | Builds the completed frame from simulation and adapts it to existing UI/render consumers | Owns `PresentationFrame`, renderable objects and live-host conversions. Its HUD view borrows existing frame fields. |
| Main `assets` | Finds and loads live assets | Each `AssetManager` owns an `ArchiveFileSystem`, which owns the local resolver and BIG mounts. Existing worker synchronization remains at actual I/O boundaries. |
| Main `ai` | Strategic decisions, build/team queues and synchronous host execution adapters | Read decisions use `AiWorldView`; mutable phases still receive the driving `GameLogic`. Native unit AI remains in GameLogic. |

`Team` in GameDomain is the existing host **faction** enum, not the C++/native Team object
or TeamPrototype. Moving its definition does not merge those different domains. Likewise,
the search-local pathfinding layer enum and the broader GameLogic Common layer enum retain
their different discriminants and conversion rules.

## Where behavior changes belong

For search costs, neighbor gating, line seeding or layer transitions, compare `AIPathfind.cpp`
and `AIPathfind.h`, then edit `generals_sim::pathfinding`. World terrain, bridges, object occupancy, coordinate
origin and path admission belong in the existing GameLogic/Main adapters. Cell-center height
is supplied by the caller; a leaf search must never discover an active terrain singleton.

`generals_sim::step` admits fixed steps using `generals_sim::time`, advances the logic frame,
and handles time carried across native commands. Main executes the gameplay phases, admits
object births and retirements, and reports completed steps to its clients. The save decoder
validates the elapsed seconds and carried time before restoring them.

`generals_sim::weapon` applies the weapon masks, attack range, delay and damage rules.
Main supplies the target facts, the firing session's random draw, and its bonus entries.
The legacy template and save adapters use those same rule types.

For HUD and rendering changes, edit the Main frame builder or its consumers. Presentation
contains only immutable contracts and pure dispatch decisions. Builders retain frame timing,
event order, asset associations and serialization layout. `hud_read_model()` returns borrowed
slices; callers must not introduce a second deep copy of the completed frame.
`PresentationFrame::try_publish` and `try_build_from_logic` freeze the receiving
world through one builder. Use the publication entry point to deliver accepted
weapon discharges and include completed victory state when requested.

For asset precedence, edit the owned resolver/file opening path. C++ `FileSystem::openFile`
tries local files before archives. Resident model caching precedes a fresh load. Once a local
file opens, a decode/read failure is not permission to silently substitute archive bytes.
Archive fingerprint queries still describe the archive, independently of a local override.
Relative virtual paths search configured roots in order; the default roots include the
working directory. Explicit absolute paths remain direct caller inputs.
Production mesh loading receives the selected `AssetManager` explicitly. Graphics composition
and authored model-key selection still have ambient asset-provider lookups; resolver ownership
alone does not establish isolation for those consumers.

For strategic AI queries, use `AiWorldView` and its borrowed domain operations. It has no
`Deref`, mutable-world escape, active-instance selection, TLS or snapshot cache. A subsequent
query observes earlier synchronous commands. `world_commands` executes attack state entry
and drains the owning TeamFactory notifications. The update sequence remains base building,
ready teams, queued teams, team building, upgrades/skills, then bridge repair. Do not delay
these commands into a later frame or sort existing iteration order during a structural change.

Mutable AI execution still has broader world access; native configuration and other ambient
stores have separate ownership migrations tracked in beads. This seam is not evidence that
all globals are gone, every subsystem is isolated, or an AI crate can yet be extracted cleanly.

## Choosing a match host

The default `generals` binary runs the Rust client with wgpu. The experimental Three.js
server consumes Main through the same CPU match interface as the headless benchmark.

| Main features | Available behavior |
| --- | --- |
| No default features | Retail match startup, simulation, command previews, scene capture, CPU asset decoding and logical save restore. The host still uses winit key types in saved input records. |
| `renderer` only | Adds the window and wgpu renderer, texture uploads and native world installation. |
| `game_client` (default) | Enables `renderer`, GameClient and audio playback. |

Use `HeadlessSkirmish::preview_commands` for input validation. It leaves one-shot
presentation events for the next scene capture. Pass the offered frame to
`resolve_command` on the receiving match so it checks identity and current eligibility.
Use `capture_scene` for ordinary playback. Only the final frame of an interactive export
needs `capture_preview_scene`, which samples defenses for the captured roster before
the match can advance or be dropped.

`SaveFileManager` validates and stages a candidate world in
`cnc_game_engine/host_authority/restore_stage.rs`. The native engine installs it in
`native_install.rs`. Both builds use the same camera archive fields and validators.
A populated repeat-production or blueprint record requires the corresponding client
or planner feature. Keep new device handles out of archive records and CPU assets.

## Verification

Check production hosts separately. Cargo can enable client dependencies for test fixtures.

```sh
cargo check --locked -p generals_main --no-default-features --bin headless_skirmish_bench
cargo check --locked -p generals-three-bridge
cargo check --locked -p generals_main --bin generals
python3 Code/Main/scripts/check_engine_dependencies.py
```


Run the contract crates independently:

```sh
cargo test --locked -p generals-sim -p generals_game_domain -p generals_presentation --lib
```

Exercise the existing production consumers and state persistence:

```sh
cargo test --locked -p generals_main --lib -- ai:: presentation_frame:: assets:: save_load:: game_logic::pathfinding:: engine_factory:: ui::objectives:: ui::rts_interface:: --test-threads=1
```

The same-ID AI repair test exercises interleaved worlds and reset. Asset tests exercise two
file-system owners, local overrides, BIG fallback, existence checks and streaming readers.
HUD tests cross the real frame-builder/UI seam. Existing save/load suites cover moved type
identity and the unchanged flattened aggregate; extraction does not establish original C++
snapshot fidelity beyond those tests.

For a Rust file split, use `validate_rust_split.py` with `--before-ref` set to the
revision before the split. Pass a moved subtree with `--extracted-source <path>`
when the original crate reaches it through a local dependency. Compare complete
crate relocations against the previous tracked modules and rerun their tests. Run
native and WASM checks, scoped rustfmt, the LOC and unsafe Rust checks, and
`git diff --check`. Record gate results and remaining gaps in Beads.

The game build checks use Main's default game configuration, including GameClient:

```sh
cargo check --locked -p gamelogic --tests
cargo check --locked -p generals_main --tests
cargo check --locked --release -p generals_main --bin generals
cargo check --locked -p generals_main --target wasm32-unknown-unknown --lib --bin generals
```
