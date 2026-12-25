# Switchback

Defend the last radio links across six regions. Build weapons along the road, then **swap two towers during combat** to put the right guns in front of the convoy and briefly double their fire rate. Moving a gun to an empty pad works too.

This is an independent single-player Rust game. The browser renders the battlefield in Three.js and runs the simulation locally in WebAssembly. It uses its own models, campaign, audio and saves. No retail game installation, Generals server, or network connection is needed to play the built game.

## Play

Open **`dist/index.html`** in a WebGL 2 browser after building, or use the standalone HTML release. The whole game travels in that one file. Keep it at a consistent location in the same browser profile to retain progress. File URLs and storage policies vary between browsers. If storage is disabled, the game keeps progress for the current tab and displays a warning.

1. Pick a weapon and click a **+** pad, or choose a pad first. In Copper Bend try a Vulcan inside the first bend and a Railgun covering the middle road.
2. Open **Wave** to inspect the next three convoys. Start the wave when ready. Guns fire automatically. Select a built tower to change its targeting priority, sell it, or upgrade twice and choose a specialization.
3. Swap freely while planning. In combat, Swap boosts both transferred guns for four seconds and recharges in eleven. Strike hits an area instantly and recharges in thirty seconds. Both reset between waves.
4. Pick a supply drop every third wave except the last. These effects last for the current mission. Sales refund every credit before combat starts and normally return 75% afterward.

| Input | Action |
| --- | --- |
| Click or tap | Select a weapon, pad, tower or strike location |
| 1–6 | Select Vulcan, Mortar, Cryo, Railgun, Tesla or Rockets |
| Q | Swap, then choose the source and destination pads |
| E | Strike, then choose the impact point |
| Space | Start a wave, pause combat or resume from pause |
| F | Cycle 1×, 2× and 3× speed |
| I | Inspect incoming convoys and active upgrades |
| Tab / Enter | Focus and activate controls, including build pads |
| Escape / right-click | Cancel an order or go back. Escape also opens pause when idle |

Click the operation name for the campaign map. Each win opens the next mission and unlocks two local challenges. **Rush hour** adds flankers and compresses the spawn schedule. **Siege** adds armor and a boss every third wave. Lose no integrity to earn three stars, at most four for two stars, or survive for one. Each of the 108 encounters tracks its own best rating and checkpoint. Reloading mid-wave or retrying after a loss returns to the most recent planning phase. Restart clears that encounter's checkpoint and preserves stars.

The pause menu includes music, fullscreen where available, the field manual, and a restart option. The speaker button toggles all audio. The game honors the system's reduced-motion preference and pauses active combat when the tab is hidden.

## Build and test

Run from this directory with stable Rust, Node.js 24, npm and wasm-pack. The initial setup downloads dependencies.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked
npm ci
npm run build
```

`npm run dev` rebuilds WebAssembly and serves the client on [localhost:4180](http://localhost:4180). Rebuild WebAssembly with `npm run wasm` after changing Rust. `npm run preview` serves the production build. For a portable build, copy the generated `dist/index.html`. The build embeds third-party notices from the installed packages under **Field manual → Third-party notices**.

```sh
npx playwright install chromium
npm test
cargo run --locked --release --example patrol -- all
cargo run --locked --release --example reachability
```

`npm test` runs Rust tests, builds and type-checks the client, then opens the production HTML with Chromium offline. The browser suite exercises placement, upgrades, live abilities, checkpoint recovery, keyboard access, pause, portrait layout, notices and challenge locks. `npm run format` formats the client.

`patrol` runs one fixed strategy per encounter. Add `--passive` after `all` to withhold active commands. `reachability` tries different choices, then replays winning orders from tick zero through the public simulation API. To replay a smaller search, append `-- 1 101 201` for Copper Bend across all three modes.

## Verification and pacing

A full automated search verified wins for all 36 operations in all three modes. At 30 simulation ticks per second, one successful replay of each encounter took the following combat time.

| Ruleset | Encounters | Simulation ticks | Hours at 1× |
| --- | ---: | ---: | ---: |
| Campaign | 36 | 648,635 | 6.01 |
| Rush hour | 36 | 583,956 | 5.41 |
| Siege | 36 | 774,532 | 7.17 |
| All modes | 108 | 2,007,123 | 18.58 |

The total is about **18 hours 35 minutes of simulated combat** across all modes. The main campaign accounts for about six hours. These measurements exclude planning, menus, losses and retries. Faster settings shorten elapsed time. A separate offline browser playthrough cleared the six waves of Copper Bend with 83 eliminations and no damage, then opened Scissor Pass. Human completion time and difficulty have yet to be measured.

## Code layout

The `src/` crate owns battle state, wave schedules, combat, orders and checkpoints. `web/` owns input, HUD, 3D scenery and effects. The two exchange commands and frame data through wasm-bindgen. `tests/` covers simulation behavior, `browser/` covers the built game, and `examples/` contains balance checks. All build artifacts stay inside this directory.
