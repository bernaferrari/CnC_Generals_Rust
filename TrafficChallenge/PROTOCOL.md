# Traffic Challenge 0.2 evaluation protocol

A reported result identifies the source revision, judge binary hash, module hash, seed pack, order permutations, repetition count, hardware, OS and Rust toolchain. The machine-readable version is `traffic-0.2`. Treat different physics, generator or scoring revisions as distinct benchmarks. The original five-course pilot used a different scale.

## Public and held-out evaluations

The default development pack is the Cartesian product of seeds 0 and 137 and order salts 0 and 1. There are 48 cases per module. Each course has equal weight and each layout and actor order has equal weight within that course. Repeated measurements of one case count once.

An organizer should freeze the judge checkout, generate a fresh pack and publish its SHA-256 before accepting entries. Store the file outside contestant checkouts. Keep the logs, reports and pack private until entries are frozen. For example, from a clean judge copy run the following commands.

```sh
python3 scripts/bench.py pack ../private-round.json --layouts 4
python3 scripts/bench.py judge runs/starter.wasm ../entries/*.wasm --pack ../private-round.json --repeat 3 --out runs/round.json
```

Use distinct module filenames. Retain the exact bytes of each module, the original pack, the report and the judge revision. Record the CPU, available memory, power settings, machine load and any outer process limits. Publish the pack with the results, then retire it. A pack contains seeds for the public generator. It tests unseen configurations of known tasks. It cannot demonstrate generalization to entirely new task families.

Seeds use the low three bits for reflections and transposition. Higher bits select terrain and event parameters. Crossing maps split 104 open cells between five gaps, including one narrow gap, with 52 cells of intervening terrain. The independent order salt permutes the actors once before tick zero. Their IDs remain stable thereafter. The public gate at seed zero retains the original central opening. In redirect, an initial goal offset disappears at the beginning of the scheduled tick. The final post determines credit.

Static tests sample clearance, connectivity, actor placement and post placement. They do not prove that every convoy can finish by the deadline. Inspect unexpectedly difficult generated cases before committing to a pack. Keep any exclusion rules independent of entrant results.

## Scoring

The simulator and [referee](src/evaluation.rs) run at 30 ticks per second. An actor settles if it finishes with 15 consecutive ticks within 10 units of its assigned vehicle post or 5 of its infantry post. Reported speed and actual movement per second must both be at most 2. A pass through the target earns no arrival. Arrival time is the beginning of that final stop. Parked actors are excluded from arrival counts.

For every case, compute the fraction settled across all orders, the mean and minimum of the formation settlement fractions, and mean fractional progress. A formation is the set of ordered actors with the same group ID. Progress is one minus remaining distance divided by the greater of initial distance and post tolerance, clamped to [0,1].

```
completion = 0.50 × settled + 0.20 × formation_mean
           + 0.20 × weakest_formation + 0.10 × progress
score      = 100 × completion × (1 − total_penalty)
```

Each penalty is its weight times its normalized measurement clamped to [0,1]. The weights sum to 0.65. Wall penetration on any measured tick sets the case score to zero and fails the run's physical budget.

| Penalty | Weight | Measurement before clamping |
|---|---:|---|
| Arrival delay | 0.15 | Sum of nonnegative arrival delay over straight travel at full speed, divided by case duration and order count. Unfinished units contribute zero here |
| Jams | 0.08 | Mean jam seconds divided by 3 |
| Detour | 0.06 | Total distance traveled divided by summed initial distance floors, minus 1 |
| Turning | 0.06 | Mean absolute heading change in degrees divided by 720 |
| Contact duration | 0.10 | Pair-seconds divided by twice the order count |
| Final overlap | 0.10 | Residual pair count divided by order count |
| Parking drift | 0.05 | Mean maximum bystander displacement divided by 32 |
| Lost parking positions | 0.05 | Fraction of bystanders ending beyond their tolerance |

A jam is a nonoverlapping half-second interval with net movement below 10% of top speed and an endpoint outside the current goal tolerance. A contact is a unique pair whose penetration after resolution exceeds 0.5 units. Contact counters include bystanders and infantry. Park penalties are zero when no bystanders exist.

## Timing, ranking and isolation

The judge processes submissions sequentially. Run one competition on one quiet runner and use the same pack and limits for all participants. Each layout and permutation starts in a new process. Each course gets a fresh guest instance. The judge rejects mismatched outcomes on repeats, nonfinite commands, invalid modules and traps. A failed case invalidates that submission. Other entries continue. The default timeout is 120 seconds per layout and order for the chosen suite, including Wasm compilation. A partial report exits nonzero.

For each case use the median of its repeated p95 tick times and the median of its repeated peaks. The slowest case must stay within **33⅓ ms p95 and 250 ms peak**. The tick includes guest invocation and data transfer, command validation, speed limits and physics. Instantiation and terrain initialization are included on tick zero. Judge-side module compilation, scoring, recording and drawing are excluded. Runtime is an eligibility threshold. Rank qualifying entries by unrounded mean score, higher first. Equal scores tie. Report failures and over-budget entries separately. The 10,000-unit stress run and single-course experiments never count toward the standard aggregate.

Organizers accept compiled Wasm binaries only. No host functions or WASI imports are provided. The judge accepts modules up to 4 MiB, with one instance, one memory up to 64 MiB and at most one table with 16,384 entries. Initialization has 100 million Wasmtime fuel units. Each planning call has the greater of 50,000 fuel per actor or a floor of 400 million at tick zero and 100 million subsequently. Fuel is a deterministic guard tied to the runtime version. The wall-clock limit also covers guest compilation and execution.

These limits cover guest execution. For public intake use a disposable, updated runner without credentials, outbound network or access to host files. Apply host CPU, memory and storage limits to the whole process including compilation. Do not run contestant scripts, package manifests or native executables. The local CLI does not provision this infrastructure. See [Wasmtime security guidance](https://docs.wasmtime.dev/security.html).

## Coding agent track

A solver comparison measures submitted code. For agent comparisons additionally freeze the prompt, repository revision, model version, reasoning settings, allowed tools, network access, hardware, time and spend limits. Use equal independent attempts from fresh checkouts. Run at least three attempts per agent and budget. Freeze the last module submitted before each deadline. Retain the patch, transcript, timings, token usage, costs and failures. Record any human intervention separately.

Judge the unchanged starter and every submitted attempt in the same held-out run. Summarize each budget separately with `python3 scripts/trials.py runs/round.json ledger.json`. The ledger is organizer-supplied. The tool does not launch models or police token usage. Use one entry per attempt. A missing module is JSON null. Failed, late and over-budget submissions score zero. The median gain is the median score minus the unchanged starter score. Report the full distribution alongside the best score.

```json
{
  "starter": "starter.wasm",
  "budget_seconds": 3600,
  "trials": [
    {"agent": "example", "module": "attempt-1.wasm", "elapsed_seconds": 3480},
    {"agent": "example", "module": "attempt-2.wasm", "elapsed_seconds": 3599},
    {"agent": "example", "module": null, "elapsed_seconds": 3600}
  ]
}
```

## Wasm interface for other languages

The Rust [guest adapter](src/guest.rs) is the reference. Export a wasm32 memory named `memory` and these functions. Arguments and return values are i32 except the f32 cell size. The judge never reads Rust object layouts.

| Export | Contract |
|---|---|
| create(count, width, height, cell) → handle | Allocate instance state |
| buffer(handle) → offset | Return a stable buffer of at least max(width × height, 40 × count) bytes |
| terrain(handle) | Read one row-major byte per tile. A 1 marks a solid tile |
| plan(handle, tick) | Read actor records and overwrite the same buffer with velocity pairs |

Each input record contains ten little-endian 32-bit words in order. Kind is 0 for tank, 1 for car or 2 for infantry. Then come group ID, x, y, heading, vx, vy, goal-present flag, goal x and goal y. IDs and flags are unsigned integers. Coordinates, headings and velocities are f32. Each output record contains two little-endian f32 velocities, eight bytes per actor. The judge owns the input snapshot and independently validates the reply. Read [the wire implementation](src/wire.rs) and [host](src/judge.rs) for details.
