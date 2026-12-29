# Traffic Challenge 0.3 evaluation protocol

A result identifies the `traffic-0.3` release, source revision, judge and module SHA-256 digests, seed pack, course list, order salts, repeats and machine settings. Compare only identical physics, generation, scoring and runtime versions. Archive source and exact module bytes alongside reports. Public reference scores are development checks.

## Public and held-out evaluations

The main score is the arithmetic mean of all 23 courses crossed with every seed and actor order. The public pack uses seeds 0 and 137, each with order salts 0 and 1. Each of the 92 cases has equal weight. Repetitions only affect timing. The quick suite, scaling sweep, marathon and individual courses have their own results.

Freeze the judge and announce the workload, timeouts, hardware and budget before receiving entries. Generate a new pack outside contestant checkouts. Publish its printed SHA-256 as a commitment. Keep the exact bytes, results and logs private until entries are frozen. Use distinct filenames and the same trusted runner for every module.

```sh
python3 scripts/bench.py pack ../private.json --layouts 8 --orders 2
python3 scripts/bench.py judge runs/starter.wasm ../entries/*.wasm --pack ../private.json --repeat 3 --reference starter.wasm --out runs/round.json
```

Use [the isolated runner](isolation/README.md) for outside submissions. Retain the hardware model, OS, CPU and memory limits, power settings, machine load, compiler and runtime versions. Publish and retire the pack after the round. A new pack tests unseen configurations of known families. To study transfer to new families, reserve entire additional course generators separately. Never choose exclusions after inspecting contestant results.

### Variation and observations

The lowest three seed bits reflect X, reflect Y and transpose the map. Higher bits select geometry, density, event timing and a single set of physical multipliers for the whole run. Seeds 0–7 use nominal physics. Other layouts scale both hull axes by 0.90–1.00, speed by 0.91–1.09, acceleration by 0.85–1.15, steering by 0.84–1.16 and grip by 0.72–1.00. Multiply acceleration by grip and steering by its square root. Actor indices are permuted once using seed and order salt. Each index is stable from the first tick to the last. The solver sees the current map, dynamics, objectives and actors, with no future events or identity metadata.

The [schedule](src/evaluation/schedule.rs) applies changes before planning. The first planning tick is 0. A new revision means the blocked map changed. An occupied closure waits for the entire zone to clear. Reopening cancels pending closure of those tiles. A group awaiting release has no goal and its commands are ignored until release. Physical contact can still shift it. Ordinary bystanders can be moved at a cost. Redirected actors are graded against their final posts. On shuttle courses a completed leg immediately assigns the opposite post for the next tick. The endurance course repeats these assignments for 600 seconds.

Static checks cover placement, passage clearance and connectivity. The deadline uses the slowest individual's shorter route through either opening, acceleration, braking, settling and a seeded queue allowance. This checks individual reachability. It does not prove that all actors can simultaneously meet the deadline. Reversal changes ramps and demand. The roads have no enforced one-way rule.

## Scoring

The [referee](src/evaluation.rs) runs at 30 Hz. An ordered actor must finish with 15 consecutive ticks inside its post tolerance. Vehicles have a 10-unit tolerance and pedestrians have 5. Speed and actual displacement per second must both be at most 2. Arrival time is the beginning of that final stop. A pass through the post earns no arrival. On shuttle courses the first completed stop determines arrival and each successive stop earns another job. Bystanders never contribute to the number ordered.

Let N be the number ordered. A formation comprises all orders with the same group ID. Let D be an actor's straight-line start-to-post distance floored at its tolerance, F be D divided by its speed limit and A be the time available from release to the end. Completed actors receive progress 1. Others get the fraction of D closed at the end, clamped to [0,1].

```
base       = 0.50 × fraction settled + 0.20 × mean formation fraction
           + 0.20 × weakest formation fraction + 0.10 × mean progress
throughput = min(1, total jobs / sum over actors of max(1, A / (F + 0.5)))
service    = 0.30 × base + 0.70 × throughput on shuttles, otherwise base
completion = service × (0.65 + 0.35 × priority)
                     × (0.70 + 0.30 × escort)
                     × (0.50 + 0.50 × on_time)
score      = 100 × completion × (1 − total penalty)
```

Inactive objective factors equal 1. Delay is time from release to arrival minus F, divided by A and clamped to [0,1]. Priority averages 1 minus delay over the urgent group with zero credit for misses. Escort measures the fraction of guard-ticks within the specified radius of any leader. On-time credit is the fraction of orders that finish the full settling interval by the deadline. Wall penetration at any tick sets the case score to zero and violates the physical budget.

For a row with scale S, the penalty is weight × x / (x + S), where x is the measurement. The penalty grows smoothly beyond S. Direct fractions use weight × x. The [scoring implementation](src/evaluation/scoring.rs) defines the precise arithmetic.

| Measurement x | Weight | S |
|---|---:|---:|
| Sum of completed actors' delays divided by N | 0.12 | direct fraction |
| Mean stalled seconds | 0.08 | 4 |
| Mean of each actor's longest uninterrupted stall, seconds | 0.04 | 3 |
| Excess travel, max(0, total travel / total D − 1) | 0.05 | 0.5 |
| Mean accumulated absolute heading change, degrees | 0.06 | 540 |
| Mean magnitude of acceleration change per second, units/s³ | 0.04 | 900 |
| Distance pushed by contact corrections divided by N | 0.06 | 32 |
| Residual overlap pair-seconds divided by N | 0.10 | 6 |
| Final overlapping pairs divided by N | 0.10 | 0.15 |
| Mean peak displacement of bystanders | 0.05 | 16 |
| Fraction of bystanders ending outside home tolerance | 0.05 | direct fraction |

Shuttle distance uses D times the greater of one and completed legs per actor. Jerk uses changes in velocity after driving. Contact displacement is measured independently over both correction passes, including resolved contacts. Residual pair counts use penetration above 0.5 units and include bystanders. Parking penalties vanish when there are no bystanders.

A stalled actor ends a half-second sampling window outside its current post tolerance having moved less than 10% of its speed limit times half a second. The `recovery_s` field summarizes longest stalls, including stalls still active at the end. The diagnostic list groups stalled actors by formation and 100-unit square. A cluster lasting at least two seconds is a stall. At three seconds and a peak of at least three actors it is labeled `deadlock`. This is a location hint, not proof of a permanent cycle. Reports retain the earliest incident and up to 31 others prioritized by duration times peak count. Diagnostics never award points.

## Timing and ranking

Run one round on a quiet machine. Submissions run sequentially and the lead entry rotates between seed/order pairs. A new process handles each repeat of a seed/order pair. Each course creates a fresh guest. A trap, invalid module, nonfinite command, incomplete run, timeout or different outcome or fuel use on repeat invalidates that submission. Other entries continue. A partial round returns a nonzero exit status and retains the failures. The default timeout includes module compilation and applies per suite, seed, order and repeat. It is 120 seconds, or 600 for extreme and marathon.

Tick cost includes guest invocation, data transfer, command validation, speed limits and physics. Tick zero includes instantiation and terrain initialization. Module compilation, event scheduling, scoring, replay recording and drawing are outside tick timing. Host working memory is separate from the reported peak Wasm linear memory. Fuel is a runtime-specific work counter. On POSIX hosts the driver also samples total child CPU time for each batch of repeats, including compilation and scoring. These process measurements are diagnostic only.

For each case use the median of the repeated p95 tick times and the median of the repeated peaks. The slowest case must stay within **33⅓ ms p95 and 250 ms peak**. Rank eligible entries by descending unrounded mean score with equal scores tied. The frontier marks eligible entries for which no alternative improves score or worst p95 without worsening the other. Scaling exponents use the change in log p95 divided by change in log population for adjacent sizes. They describe the measured range and include host cost.

The [leaderboard](scripts/leaderboard.py) matches results by course, seed and order. By default the reference is starter.wasm or the first valid submission. An explicit reference that fails has no paired estimate. Differences are entrant minus reference. Wins, ties, losses and worst regression count cases once. Order spread is the range over permutations of one course and seed. Layout dispersion uses the population standard deviation of layout means.

For four or more distinct layouts, the report uses 2,000 deterministic bootstrap resamples of whole layout IDs (seed shifted right by three), retaining all courses, orientations and orders in each sampled cluster. The middle 95% estimates uncertainty in the case-weighted mean or mean paired difference under layout resampling. With very few clusters treat intervals as exploratory. Orders and repeated timings do not supply independent layouts. A public two-layout leaderboard therefore shows no interval. Judge-produced raw cases are authoritative. Re-rendering checks manifest coverage and recomputes rankings. It cannot authenticate edited JSON.

## Coding agent track

Freeze the prompt, revision, model version, reasoning settings, tools, network access, machine, time and spend limits. Use identical budgets and fresh checkouts. Prefer at least three independent attempts per agent and budget. Freeze the last module submitted before each deadline. Retain patches, transcripts, human interventions, wall time, token use, cost and failures. Judge the unchanged starter and all submitted attempts together on the standard held-out workload.

The ledger supplies observations. The tool does not invoke models or monitor their spending. Each submitted filename occurs exactly once. Use null for a missing submission. Optional `budget_usd` requires a `cost_usd` for every attempt. Example ledger with illustrative amounts follows.

```json
{
  "starter": "starter.wasm",
  "budget_seconds": 3600,
  "budget_usd": 12,
  "trials": [
    {"agent": "example", "module": "attempt-1.wasm", "elapsed_seconds": 3480, "cost_usd": 9.7},
    {"agent": "example", "module": "attempt-2.wasm", "elapsed_seconds": 3599, "cost_usd": 10},
    {"agent": "example", "module": null, "elapsed_seconds": 3600, "cost_usd": 12}
  ]
}
```

```sh
python3 scripts/trials.py runs/round.json ledger.json --out runs/agents.json
```

Missing, late, over-budget and invalid attempts score zero. The starter must qualify. Report the median gain versus starter, all individual scores, failure and regression rates, worst losses and effort. Gains per hour and dollar use total gain divided by total elapsed hours or spend. A single best attempt is a poor estimate of repeatability.

## Wasm interface for other languages

ABI 2 uses wasm32 with no imports, including WASI. Export one memory named `memory`. All arguments and return values are i32 except f32 cell size. The [Rust adapter](src/guest.rs) and [byte encoding](src/wire.rs) are executable references.

| Export | Contract |
|---|---|
| create(count, width, height, cell) → handle | Allocate one instance |
| buffer(handle) → offset | Return a stable buffer of at least max(width × height + 48, 40 × count) bytes |
| terrain(handle) | Read the full terrain and metadata at initialization and on each revision, before plan |
| plan(handle, tick) | Read actor records and overwrite the same buffer with command pairs |

Terrain begins with width × height row-major bytes, one for solid and zero for clear. Immediately following are 12 little-endian 32-bit words in order. Revision is u32. Size, speed, acceleration, steering and grip are f32 multipliers. Priority group, escort group and leader group are u32. Radius is f32, deadline tick and shuttle flag are u32. Optional IDs and deadline use 0xffffffff when absent.

Each actor occupies ten little-endian 32-bit words. Kind (tank 0, car 1, infantry 2) and group are u32. Position x and y, heading, velocity x and y are f32. Goal-present is u32 followed by f32 goal x and y. Each command is a pair of little-endian f32 velocities. Write all commands, including zeroes.

The [judge](src/judge.rs) accepts up to 4 MiB of module bytes, one instance, one memory up to 64 MiB and one table of up to 16,384 elements. Initialization through buffer discovery has 100 million Wasmtime fuel units. Terrain and planning together have the greater of 50,000 per actor or a floor of 400 million on tick zero and 100 million thereafter. Peak tick fuel includes initialization. These are guest limits. For public intake, use an updated disposable machine without credentials, apply process limits and verify the isolated runner before accepting submissions. See [Wasmtime security guidance](https://docs.wasmtime.dev/security.html), [Docker resource constraints](https://docs.docker.com/engine/containers/resource_constraints/) and [network isolation](https://docs.docker.com/engine/network/drivers/none/).
