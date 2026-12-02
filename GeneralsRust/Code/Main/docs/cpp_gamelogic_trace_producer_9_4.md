# C++ GameLogic trace producer for hq-x1j4u.9.4

9.4 needs one versioned retail skirmish scenario produced by the **original
C++ GameLogic update loop** and by this Rust host, then compared with
`generals.frame_trace.v2`. Fixture-only or Rust-vs-Rust dumps are not a C++
differential.

## What already exists

| Piece | Role | Limit |
| --- | --- | --- |
| `GeneralsMD/Code/ParityHarness/` | Portable C++ producer over `parity_scenarios/smoke_attack.v1.json` | Compiles original `Common/crc.cpp` + `Common/RandomValue.cpp` via `original_random_adapter.cpp`. Does **not** call `GameLogic::update()`. Object/player/command records are fixture-only. |
| Rust `deterministic_trace_dump --scenario lone_eagle.v1` | Live retail Rust skirmish | Captures after each logic update. The C++ counterpart still requires the original Windows engine. |
| Rust `deterministic_fixture_trace` | Matching fixture producer | Same schema; also not a full game loop. |
| `deterministic_trace_compare` / `run_cpp_rust_differential.py` | Frame CRC + RNG-state compare | Grades component-only (`rng_seed`, CRC framing). `full_game_loop` stays false until a real C++ tick producer lands. |

## Smallest C++ adapter that would unblock 9.4

Keep the existing `generals.trace.scenario.v1` → `generals.frame_trace.v2`
envelope. Replace ParityHarness’s fixture state source with a thin Windows
adapter that:

1. Boots the retail GeneralsMD / ZH Windows binary path far enough to own a
   live `GameLogic` (same asset roots the Rust host uses for Lone Eagle).
2. Loads one versioned skirmish scenario (map path, factions, starting cash,
   seeded RNG, optional queued commands).
3. For each logic frame: call `GameLogic::update()`, then emit one
   `generals.frame_trace.v2` frame with live objects, players, commands, and
   the original RNG six-word state (already exposed by
   `original_random_adapter.cpp`).
4. Stops at a declared frame count or end condition; does not require the
   full WW3D present path.

Do **not** invent a second oracle format. Do **not** label a Mac-only
Rust↔Rust or fixture↔fixture pass as the C++ differential.

## Files to touch (C++ side)

- `GeneralsMD/Code/ParityHarness/main.cpp` — swap fixture fill for live-tick
  emission; keep CLI `SCENARIO=` / `generalsmd_frame_trace`.
- `GeneralsMD/Code/ParityHarness/original_random_adapter.cpp` — retain as the
  RNG-state readback; extend only if live `GameLogic` needs an extra hook.
- New small adapter unit (suggested name
  `gamelogic_update_adapter.cpp` / `.h`) that:
  - constructs / borrows the Windows `GameLogic` singleton-or-session the
    retail EXE already uses,
  - loads the scenario map,
  - runs `GameLogic::update()` N times,
  - serializes object/player/command snapshots into the existing v2 writer.
- Link against the Windows GameLogic / GameEngine libs the retail build
  already produces (not the portable harness subset).

## Windows dependencies the portable Mac harness cannot satisfy

The ParityHarness README is explicit: original engine Windows/device
dependencies are unavailable in the portable build. A live tick producer
needs at least:

- Win32 process / CRT host for the GeneralsMD EXE or a console driver that
  links the same GameLogic static/import libs.
- Retail data trees (`Data/*.big`, MapsZH / Lone Eagle) resolved the same way
  as the shipping game. This checkout has retail data and the Lone Eagle map.
- Original Win32 engine build: `GameEngine/GameEngine.dsp` is a Visual
  Studio 6 Win32 static-library project requiring `cl.exe`, its Windows SDK
  and the other original engine libraries. No prebuilt `GameEngine*.lib`
  was found in this checkout. The Rust Windows CI builds Cargo targets, not
  the original engine.
- A Windows host, or a compatible Win32 runtime, for running the linked game.
  The current macOS host has no `cl`, `msbuild`, MinGW compiler or Wine
  on PATH, and no configured SSH build host.
- Real initialized engine services used by `GameLogic::update`, including
  display, game client, script engine, tactical view, terrain, recorder,
  command list and message stream. These cannot be replaced with fixture data
  and still constitute an original-engine full-match trace.

## Rust retail capture

From `GeneralsRust`, set `GENERALS_RETAIL_CONTENT_ROOT` to a Zero Hour install
with the retail INI and Lone Eagle map archives, then run:

```sh
cargo run --locked -p generals_main --bin deterministic_trace_dump -- \
    --scenario lone_eagle.v1 --frames 1000 --output lone-eagle-rust.json
```

This version of the scenario uses the headless skirmish host's USA human in
start slot 0 and medium GLA AI in slot 1, seed 0, and $10,000 starting cash.
It submits no scripted player orders. Captures begin **after** the first
logic update and include every frame through the requested final frame.
Each frame records registered objects, players and the receiving world's six
current RNG words. Positions and health are sampled each frame. Internal AI
commands, individual RNG draws, ordered gameplay events, victory notifications
and Xfer bytes are outside this producer's instrumentation. A full C++ match
requires a corresponding original-engine capture from the same scenario.

## Recorded Rust capture

On December 1, 2026, two independent processes loaded Lone Eagle from the retail
BIG archives and produced byte-identical 1,000-frame traces. The comparator
verified each frame CRC against its fields. Frames 1 and 1,000 contained 163
and 169 registered objects respectively, with five player records each. The
six-word RNG state took 20 distinct values over the run.

| Input or output | SHA-256 |
| --- | --- |
| `Maps/Lone Eagle/Lone Eagle.map` inside `MapsZH.big` | `1aa0b8880fbc7d224b928745e248a94135f8c15ee11338cdb25c9b14b8fa51f1` |
| `INIZH.big` | `1a6d41a7a2cb31e67ad2f868aca9264ad069c275e0074f8a0d970a336071e9a0` |
| Compact JSON capture | `afef063b7cdd772f6859cd81a9d15505fb6c3801ed61f18c2e9d97fa9f0b318a` |

## Comparison

- `deterministic_trace_compare` consumes versioned `generals.frame_trace.v2`
  dumps, checks the scenario name, and reports the first divergent frame and
  field in the RNG state, commands, objects, players, events, Xfer bytes,
  victory state or CRC. Missing diagnostic arrays and empty or unordered
  traces are rejected. RNG state differences do not identify the first draw
  without per-draw instrumentation in the producers.
- Matching dumps alone do not establish their provenance. The portable fixture
  remains fixture-only and must not be treated as a full-match oracle.
- `port_dashboard.py` may flip `full_game_loop` only after the C++ producer
  above exists and the compare is green on a versioned retail scenario.

Until that Windows adapter lands, hq-x1j4u.9.4 stays **BLOCKED**. No fake
Rust-vs-Rust gate.
