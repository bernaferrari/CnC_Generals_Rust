# Measuring real-time traffic

Run one release judge on a quiet host. Collect a short native profile before comparing Wasm submissions. The native profile includes the linked planner and skips Wasm overhead. The ranked judge runs each submission with the same host physics and actor data transfers.

```sh
cargo run --release --locked -- order-burst
python3 scripts/bench.py build runs/starter.wasm
python3 scripts/bench.py judge runs/starter.wasm --suite scale --repeat 3 --out runs/scale.json
python3 scripts/bench.py judge runs/starter.wasm --suite endurance --repeat 3 --out runs/endurance.json
```

Use `--scene idle-city` or another individual course to isolate a problem. Each result includes an offline HTML report and JSON for analysis. The separate `extreme` suite keeps the original fixed-density sweep from 100 to 100,000 moving units. Compare absolute times only on matched hardware, builds and power settings.

## Scale

| Course | Population | Why run it |
|---|---:|---|
| `idle-city` | 100,000 | Only 100 infantry have orders. Check the cost of stationary units, including the host's unavoidable full snapshot and collision work. |
| `shared-front` | 10,000 | One formation receives one rally circle. Find distinct places to stop without collapsing the column into its center. |
| `independent-posts` | 10,000 | Start in the same ranks, with 100 formations and a distinct assigned post for every unit. A seeded permutation changes who must overtake whom. |
| `clusters` | 10,000 | 100 walled districts each have two opposing columns. Distant traffic cannot interact. |
| `local-closure` | 10,000 | Same districts, same traffic. A single 13-cell roadblock closes at 2 seconds and reopens at 8 seconds. Compare against `clusters` with the same seed and order. |
| `order-burst` | 500 | A simultaneous release after 2–4 seconds exposes spikes hidden by steady-state timing. |
| `nearby-orders` | 500 | Eight short successive moves precede the final destination. Observe recomputation on closely spaced orders. |
| `attrition` | 4,000 | Opposing columns lose 20 groups of 100 in staggered bursts. The 2,000 survivors retain stable indices. Removed units disappear from collision tests and arrival denominators. |

Scale courses intentionally vary several aspects of play. The local closure pair isolates the effect of an edit. The two 10,000-unit destination courses also differ in available stopping space. Use the original `extreme` sweep for an estimate of how cost grows with population.

## Endurance

Both courses keep 48 cars running between individual bays. Compare jobs per minute alongside timing. A planner that leaves cars stranded can have very cheap late ticks.

- `marathon` runs 18,000 simulation ticks on a stable road network.
- `long-haul` runs 54,000 ticks (30 simulated minutes). It closes and reopens routes in an aisle between shelves 59 times. Repeated edits stress caches and long-lived state.

## Reading the result

**Inspect runs** includes a timing table for each course. The first and last windows each use the ceiling of 10% of the ticks. Their p95 values include all events in those windows, including first-tick initialization. A change between windows can come from traffic conditions as well as from state growth. Compare cases in the raw JSON when a course contains multiple seeds or permutations.

The planner timer includes guest invocation and data exchange. The tick timer covers planning, command checks and physics. Scoring, scheduled events and replay generation are outside that timer. For qualification, the median repeat of each metric must pass in every case.

| Check | Limit |
|---|---:|
| Tick p95 | 33⅓ ms |
| Tick p99 | 66⅔ ms |
| Peak tick | 250 ms |
| Longest consecutive streak above 33⅓ ms | 3 ticks |
| Wall penetrations | 0 |

Tick percentiles use the nearest rank. The report shows worst-case timings independently for each column. Late tick counts add the per-case medians, which can be fractional with an even number of repeats. Use three or more repeats to reduce sensitivity to unrelated machine load.

**MiB growth** measures peak guest linear memory minus memory immediately after the first plan in the same run. Memory pages can remain allocated after a planner frees data. Growth alone does not establish a leak. Fuel measures Wasmtime work across one deterministic execution of each case and includes startup. It excludes host physics and cannot replace wall-clock timings. CPU seconds, where available, cover the child processes including repeats, compilation and scoring.
