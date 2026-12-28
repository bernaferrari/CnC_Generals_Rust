# Balance Lab

Run AI skirmishes from a local web dashboard. The worker uses the existing Rust simulation, the installed retail data and the standard headless skirmish rules. The lab reads the game’s outcome after every tick. It has no balance overrides, scripted player orders or changes to the normal game launch path.

## Start

From the repository root, with the Rust workspace prerequisites, Python 3.10+ and the base game and Zero Hour installed, run

```sh
./BalanceLab/play.command
```

The launcher builds the worker and opens [the dashboard](http://127.0.0.1:4188). If install discovery fails, set `GENERALS_RETAIL_CONTENT_ROOT` to the Zero Hour installation directory. The server binds to loopback. Use `--no-open`, `--port 4190` or `--workers 1` to customize startup. The default is up to four independent worker processes. Each worker loads retail definitions once and creates a fresh world for each game.

On other platforms, build from `GeneralsRust` with `cargo build --locked -p generals_main --bin balance_lab`, then run `python3 ../BalanceLab/lab.py`. The launcher expects the workspace’s default debug target directory.

## Run and inspect

Choose **New run**, then select all generals or a single matchup. Select Tournament Desert or Lone Eagle, the common AI difficulty, the first seed, the number of seeds and the in-game time limit. A six-second check exercises AI startup. Longer limits give the sides time to fight.

Each seed covers all 36 distinct pairs twice, or two games for a single pair. Both games use the same seed and swap generals between the two fixed starting slots. Seeds increment after each round. The lab validates both exact player templates, starting buildings and AI controllers after map load.

The dashboard counts game time at 30 logic frames per second. The live strip follows the earliest scheduled game still running. The log shows completed games in reverse completion order and keeps their original schedule numbers. Closing the browser leaves the tournament running. **Stop run** discards in-flight games and retains completed ones. Ctrl+C shuts down the server.

- **Win rate** shows the row general’s wins divided by wins plus losses. Draws, timeouts and errors are excluded. A dash means there are no decided games. Click a populated cell to see the underlying match log.
- **Games played** includes timeouts and draws. **AI actions** shows the average per-game activity counter for each controller. This counter includes production and other AI decisions.
- **Details** shows each slot’s final cash, production, economy and combat counters. The review filter finds wins where neither side received credit for destroying buildings. New runs record which action first eliminated each player, the logic frame and how many buildings were alive just before cleanup. Only structures flagged `MP_COUNT_FOR_VICTORY` count toward the skirmish victory rule. A direct `PLAYER_KILL` script order can remove an intact base without awarding a building kill to the opponent. Older runs lack this evidence.
- **Export JSON** downloads the selected run including the roster. The left and right fields are zero-based roster indices for starting slots one and two. A result of `left` or `right` identifies the winning slot. The local history lives in the ignored `BalanceLab/.runs/` directory. An interrupted run retains its last saved results.

Interpret these as observations of the current Rust AI and scorekeeping on the selected map. A single seed gives at most two decisions per pair. Compare several seeds, inspect timeouts and check anomalous games before drawing balance conclusions.

## Verification

Run the coordinator tests from the repository root with `python3 -m unittest discover -s BalanceLab`. The following test also requires the retail install. It exercises two active AI slots, a timeout, victories by either side and simultaneous elimination. Only the test removes starting objects to force those outcomes.

```sh
cd GeneralsRust
cargo test --locked -p generals_main --bin balance_lab -- --ignored --nocapture
```

For an end-to-end check after building the worker, run `BALANCE_LAB_RETAIL_TESTS=1 python3 -m unittest discover -s BalanceLab` from the repository root. This uses a temporary history, two worker processes and a six-second limit. It checks all 72 ordered pairs, both AI activity counters, saved results and overlapping run rejection.
