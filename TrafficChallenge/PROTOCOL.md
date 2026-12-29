# Traffic Challenge 0.5 evaluation protocol

The report identifies the `traffic-0.5` release, judge and module SHA-256 digests, seed pack, course list, order salts, repeats and host platform. Record the source revision and runner settings alongside it. Compare only identical physics, generation, scoring and runtime versions. Archive source and exact module bytes alongside reports. Public reference scores are development checks.

## Public and held-out evaluations

The main score is the arithmetic mean of all 30 courses crossed with every seed and actor order. The public pack uses seeds 0 and 137, each with order salts 0 and 1. Each of the 120 cases has equal weight. Repetitions only affect timing. The quick suite, tactics, scaling sweep, marathon and individual courses have their own results.

Freeze the judge and announce the workload, timeouts, hardware and budget before receiving entries. Generate a new pack outside contestant checkouts. Publish its printed SHA-256 as a commitment. Keep the exact bytes, results and logs private until entries are frozen. Use distinct filenames and the same trusted runner for every module.

```sh
python3 scripts/bench.py pack ../private.json --layouts 8 --orders 2
python3 scripts/bench.py judge runs/starter.wasm ../entries/*.wasm --pack ../private.json --repeat 3 --reference starter.wasm --out runs/round.json
```

Use [the isolated runner](isolation/README.md) for outside submissions. Retain the hardware model, OS, CPU and memory limits, power settings, machine load, compiler and runtime versions. Publish and retire the pack after the round. A new pack tests unseen configurations of known families. For a transfer round, use `split --blind` before giving agents access to the project and evaluate `--suite field` on the full organizer checkout. Report this result separately. Armor, control, dynamics, logistics, group orders, scale, endurance and local traces each have independent results. The five additional tactical courses use `--suite tactics` and stay outside the main score. The field courses already contribute to the main score. A blind practice checkout has 23 courses and cannot produce the official score. Published generators can be familiar to future entrants. Reserve new families privately for a genuinely unseen test. Never choose exclusions after inspecting contestant results.

### Variation and observations

The lowest three seed bits reflect X, reflect Y and transpose the map. Higher bits select geometry, density, event timing and a single set of physical multipliers for the whole run. Seeds 0–7 use nominal physics. Other layouts scale both hull axes by 0.90–1.00, speed by 0.91–1.09, acceleration by 0.85–1.15, steering by 0.84–1.16 and grip by 0.72–1.00. Multiply acceleration by grip and steering by its square root. Actor indices are permuted once using seed and order salt. Each index is stable from the first tick to the last. The solver sees the current map, dynamics, objectives and actors, including any declared deadlines and pickup window. The future order list, seed and order salt are hidden.

The [schedule](src/evaluation/schedule.rs) applies changes before planning. The first planning tick is 0. A new revision means terrain changed. An occupied closure starts draining immediately. Actors already touching the zone may leave. New entrants are blocked. The entire zone becomes solid once clear. Reopening cancels pending closure of those tiles. A group awaiting release has no goal and its commands are ignored until release. Physical contact can still shift it. Ordinary bystanders can be moved at a cost. Redirected actors must make progress before the order changes and settle at their final posts. Commands for the independent group are replaced with referee steering. Those actors have their own completion measure and are excluded from ordered and parked totals. On shuttle courses a completed leg immediately assigns the opposite post for the next tick. The endurance suite repeats these assignments for 600 seconds on `marathon` and 1,800 seconds on `long-haul`.

Local speed and grip multipliers on mud are 0.38 and 0.50 for cars, 0.68 and 0.72 for tanks, 0.85 and 0.90 for infantry. Grip scales acceleration directly and turn rate by its square root. Sample at the actor center. Entering mud preserves inertia. Exposed ground affects scoring only.

Static checks cover placement, passage clearance and connectivity. The deadline uses the slowest individual's shorter route through either opening, acceleration, braking, settling and a seeded queue allowance. This checks individual reachability. It does not prove that all actors can simultaneously meet the deadline. Reversal changes ramps and demand. The roads have no enforced one-way rule.

### Tactical orders

Player-issued orders can affect only a subset of groups. Each affected actor sees the current assigned post through its usual goal. A moving formation updates those posts at 30 Hz. At an order boundary, a new leg for the same group takes precedence. Otherwise its final destination returns. Actors retain their velocity and heading throughout. Future targets and change times stay private until issued. No weapons or damage simulation is required.

When backing, a tank steers its rear toward the commanded velocity. Its reverse speed limit is 60% of the local forward limit. Changing gear preserves signed longitudinal speed, so the tank must brake first. Hull sweeps, yaw bounds and grip still apply. A car or infantry actor ignores the reverse bit.

## Scoring

The [referee](src/evaluation.rs) runs at 30 Hz. An ordered actor must finish with 15 consecutive ticks inside its post tolerance. Vehicles have a 10-unit tolerance and pedestrians have 5. Speed and actual displacement per second must both be at most 2. Arrival time is the beginning of that final stop. A pass through the post earns no arrival. On shuttle courses the first completed stop determines arrival and each successive stop earns another job. Bystanders never contribute to the number ordered.

Let N be the number ordered. A formation comprises all orders with the same group ID. Let D be an actor's straight-line start-to-post distance floored at its tolerance, F be the required route distance divided by the speed limit plus mandatory waits and A be the time available from release to the end. Completed actors receive progress 1. Others get the fraction of D closed at the end, clamped to [0,1].

```
safe       = sum over settled actors of 1 / (1 + pushed distance / (4 × body length)) / N
base       = 0.10 × fraction settled + 0.40 × safe + 0.20 × mean formation fraction
           + 0.20 × weakest formation fraction + 0.10 × mean progress
throughput = min(1, total jobs / sum over actors of max(1, A / (F + 0.5)))
service    = 0.30 × base + 0.70 × throughput on shuttles, otherwise base
completion = service × (0.20 + 0.80 × order response)
                     × (0.72 + 0.28 × min(1, weakest formation fraction / 0.25))
                     × pickup × (0.70 + 0.30 × independent fraction settled)
                     × (0.55 + 0.45 × first order progress)
                     × (0.45 + 0.55 × unexposed fraction)
                     × (0.65 + 0.35 × priority)
                     × (0.70 + 0.30 × escort)
                     × (0.50 + 0.50 × on_time)
                     × fraction of required facility services completed
score      = control.score × completion × (1 − total penalty)
```

The [movement quality multiplier](CONTROL.md) ranges up to 100. It accounts for individual stranded actors, delays in the tail, order response, heading changes, unresolved stops, cohesion, idle drift and blocked production. One orphan can therefore hurt even a large army. Retired actors leave the arrival denominator. Actors scheduled to spawn but still blocked count as misses. [Group and facility objectives](LOGISTICS.md) define which poses qualify for service or region arrival.

Body length uses the scaled full longitudinal hull dimension, or diameter for a disc. Pushed distance sums contact corrections per actor. Inactive objective factors equal 1. Reports average each special metric over applicable cases only.

* Orders shorter than a second contribute to reaction diagnostics without requiring a full arrival. For each longer intermediate point order, sample the final two seconds. For a moving leg, sample every tick after the first second. Each assigned actor receives max(0, 1 − distance beyond tolerance / (1.5 × layout speed)). Average over actor-ticks per leg, then take the mean of all legs for order response. The recorded leg credits follow the scenario order. Required travel for the detour penalty includes these intermediate posts and moving segments.
* Pickup requires a continuous quorum of the specified group inside the radius through any interval of the required length ending by the closing tick. Success gives 1. Otherwise pickup gives 0.35 plus 0.35 times the best uninterrupted fraction.
* First order progress is measured just before a redirect. Divide the reduction in distance to the initial post by the smaller of the original distance and elapsed seconds times nominal layout speed, floored at one unit. Clamp each result to [0,1], then average.
* Unexposed fraction averages max(0, 1 − seconds on exposed ground / 6) across controlled movers. Exposure is sampled after each step.

The nominal route traverses scored intermediate posts and required service stops. Arrival before an assigned dwell ends gives no extra delay allowance. The [trip budget](src/evaluation/scoring.rs) defines the corresponding travel and compulsory waiting time. Delay is time from release to arrival minus F, divided by A and clamped to [0,1]. Priority averages 1 minus delay over the urgent group with zero credit for misses. Escort measures the fraction of guard-ticks within the specified radius of any leader while the leader group is still unsettled. On-time credit is the fraction of orders that finish the full settling interval by the deadline. Wall penetration at any tick sets the case score to zero and violates the physical budget.

For a row with scale S, the penalty is weight × x / (x + S), where x is the measurement. The penalty grows smoothly beyond S. Direct fractions use weight × x. The [scoring implementation](src/evaluation/scoring.rs) defines the precise arithmetic.

| Measurement x | Weight | S |
|---|---:|---:|
| Sum of completed actors' delays divided by N | 0.12 | direct fraction |
| Mean seconds without progress beyond the grace period | 0.08 | 4 |
| Mean of each actor's longest uninterrupted stall, seconds above 2 | 0.04 | 3 |
| Excess travel, max(0, total travel / total D − 1) | 0.05 | 0.5 |
| Mean accumulated absolute heading change, degrees | 0.06 | 540 |
| Mean magnitude of acceleration change per second, units/s³ | 0.04 | 900 |
| Distance pushed by contact corrections divided by N | 0.06 | 32 |
| Residual overlap pair-seconds divided by N | 0.10 | 6 |
| Final overlapping pairs divided by N | 0.10 | 0.15 |
| Mean peak displacement of bystanders | 0.05 | 16 |
| Fraction of bystanders ending outside home tolerance | 0.05 | direct fraction |

Shuttle distance uses D times the greater of one and completed legs per actor. Jerk uses changes in velocity after driving. Contact displacement is measured independently over both correction passes, including resolved contacts. Residual pair counts use penetration above 0.5 units and include bystanders. Parking penalties vanish when there are no bystanders.

Each order starts a three-second grace period. Reaching the tolerance zone or improving the best recorded distance to the post by at least half the tolerance resets it. While following a moving post, staying within one second of nominal travel beyond the tolerance counts as progress. A moving post update preserves the stall measurement window. After that grace period, every further tick without progress counts even when an actor is circling. The separate stall penalty uses max(0, recovery_s − 2).

A stalled actor ends a half-second sampling window outside its current post tolerance having moved less than 10% of its speed limit times half a second. The `recovery_s` field summarizes longest stalls, including stalls still active at the end. The diagnostic list groups stalled actors by formation and 100-unit square. A cluster lasting at least two seconds is a stall. At three seconds and a peak of at least three actors it is labeled `deadlock`. This is a location hint, not proof of a permanent cycle. Reports retain the earliest incident and up to 31 others prioritized by duration times peak count. Diagnostics never award points.

## Timing and ranking

Run one round on a quiet machine. Submissions run sequentially. Every active entry runs once before the next repeat begins. The lead entry rotates after each repeat, continuing across seed and order changes. A new process handles each repeat of a seed/order pair. Each course creates a fresh guest. A trap, invalid module, nonfinite command, incomplete run, timeout or different outcome or fuel use on repeat invalidates that submission. Other entries continue. A partial round returns a nonzero exit status and retains the failures. The default timeout includes module compilation and applies per suite, seed, order and repeat. It is 120 seconds, or 600 for extreme, surge, scale, endurance, marathon and long-haul.

Tick cost includes guest invocation, data transfer, command validation, speed limits and physics. Tick zero includes instantiation and terrain initialization. Module compilation, event scheduling, scoring, replay recording and drawing are outside tick timing. Host working memory is separate from the reported peak Wasm linear memory. Fuel is a runtime-specific work counter. Each process record includes the seed, order, one-based repeat and wall time. On POSIX hosts the driver also samples child CPU time for that repeat, including compilation and scoring. Older reports group CPU and wall times by seed and order. These process measurements are diagnostic only.

Compute nearest-rank p50, p95 and p99 from each complete run. A tick over 1,000/30 ms counts as late. Count the longest uninterrupted late streak before sorting. For each metric, use the median of repeats of the same case, then check every case. The limits are **33⅓ ms p95, 66⅔ ms p99, 250 ms peak and at most three consecutive late ticks**. These are eligibility gates. A timing failure preserves the measured movement score but removes the rank. See [performance workloads](PERFORMANCE.md) for timing windows and memory growth.

Rank eligible entries by descending unrounded mean score with equal scores tied. The frontier marks eligible entries for which no alternative improves score or worst p95 without worsening the other. Scaling exponents use the change in log p95 divided by change in log population for adjacent sizes. They describe the measured range and include host cost.

The [leaderboard](scripts/leaderboard.py) matches results by course, seed and order. By default the reference is starter.wasm or the first valid submission. An explicit reference that fails has no paired estimate. Differences are entrant minus reference. Wins, ties, losses and worst regression count cases once. Order spread is the range over permutations of one course and seed. It includes the effects of contact accumulation order and referee tie-breaking as well as the planner's decisions. Layout dispersion uses the population standard deviation of layout means.

For four or more distinct layouts, the report uses 2,000 deterministic bootstrap resamples of whole layout IDs (seed shifted right by three), retaining all courses, orientations and orders in each sampled cluster. The middle 95% estimates uncertainty in the case-weighted mean or mean paired difference under layout resampling. With very few clusters treat intervals as exploratory. Orders and repeated timings do not supply independent layouts. A public two-layout leaderboard therefore shows no interval. Judge-produced raw cases are authoritative. Re-rendering checks manifest coverage and recomputes rankings. It cannot authenticate edited JSON.

## Coding agent track

Freeze the prompt, revision, model version, reasoning settings, tools, network access, machine, time and spend limits. Use identical budgets and fresh checkouts. Prefer at least three independent attempts per agent and budget. Freeze the last module submitted before each deadline. Retain patches, transcripts, human interventions, wall time, token use, cost and failures. Judge the unchanged starter and all submitted attempts together on the standard held-out workload.

For a held-out round, add a top-level `pack_sha256` string to the ledger. Copy the 64 lowercase hexadecimal characters from the commitment published before submissions. The tool checks the digest recorded by the judge, requires all 30 standard courses and rejects layouts from the default public pack, including reflections and transpositions. A match verifies consistency with the supplied commitment. It cannot prove when the digest was published, that the pack stayed secret or that the report is authentic. Retain the original pack bytes for independent verification.

Omit the digest for practice. The results distinguish the 23-course practice suite, standard runs using public layouts and standard runs with an unverified pack. Other course lists are rejected. The ledger below illustrates the format without a commitment.

The ledger supplies observations. The tool does not invoke models or monitor their spending. Each submitted filename occurs exactly once. Use null for a missing submission. Optional `budget_usd` requires a `cost_usd` for every attempt. The amounts below are illustrative.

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

Missing, late, over-budget and invalid attempts score zero. The starter must qualify. Report the median gain versus starter, all individual scores, failure and regression rates, worst losses and effort. Gains per hour and dollar use total gain divided by total elapsed hours or spend. The worst course loss is the most negative change in a course mean relative to the starter. Failed attempts have no course comparison. A single best attempt is a poor estimate of repeatability.

## Wasm interface for other languages

ABI 4 uses wasm32 with no imports, including WASI. Export one memory named `memory`. All arguments and return values are i32 except f32 cell size. The [Rust adapter](src/guest.rs) and [byte encoding](src/wire.rs) are executable references.

| Export | Contract |
|---|---|
| create(count, width, height, cell) → handle | Allocate one instance |
| buffer(handle) → offset | Return a stable buffer of at least max(width × height + 176, 40 × count) bytes |
| terrain(handle) | Read the full terrain and metadata at initialization and on each revision, before plan |
| plan_v4(handle, tick) | Read actor records and overwrite the same buffer with 12-byte commands |

The separately scored armor suite requires an additional exported function `armor_v1() -> ()`. Its presence declares support for light and heavy tanks. The judge checks its signature before running the course and never calls it. Older modules can still run the standard suite. Actor records and terrain metadata keep their ABI 4 sizes. The three profile override slots apply only to classes 0–2. Apply the usual scenario multipliers, terrain and reverse rules to the fixed profiles below.

| Kind ID | Tracked class | Half length × half width | Speed (units/s) | Acceleration (units/s²) | Turn (rad/s) |
|---|---|---|---:|---:|---:|
| 0 | Medium | 16 × 10 | 48 | 55 | 1.65 |
| 3 | Light | 11 × 7 | 68 | 88 | 2.45 |
| 4 | Heavy | 22 × 14 | 30 | 32 | 1.05 |

Terrain begins with width × height row-major bytes, 0 for firm, 1 for solid, 2 for mud, 3 for exposed and 4 for draining. Immediately following are 44 little-endian 32-bit words in order. Revision is u32. Size, speed, acceleration, steering and grip are f32 multipliers. Priority group, escort group and leader group are u32. Radius is f32, deadline tick and shuttle flag are u32. Next come the independent and pickup group IDs (u32), pickup center x, y and radius (f32), quorum, required consecutive ticks and closing tick (u32). Optional IDs and deadline use 0xffffffff when absent.

Word 20 is the optional rally radius as f32 (zero disables region arrival). Word 21 is the facility kind as u32 (none 0, supply 1, repair 2, transport 3, tunnel 4, overpass 5). Words 22–26 are entry x/y, exit x/y and radius as f32. Words 27–28 are dwell ticks and capacity as u32. Words 29–43 contain five f32 values per class in tank, car, infantry order. These are half-length, half-width, speed, acceleration and turn rate. Zero half-length selects the default profile. Metadata follows terrain immediately, with no padding.

Each actor occupies ten little-endian 32-bit words. Kind (tank 0, car 1, infantry 2, light tank 3, heavy tank 4) and group are u32. Position x and y, heading, velocity x and y are f32. Goal-present is u32 followed by f32 goal x and y. Group 65535 marks an unoccupied slot. Ignore its pose and write a zero command. Released actors reuse their stable index. A bystander with no goal still has a valid group and a physical hull. Each command is two little-endian f32 velocities followed by a little-endian u32 reverse flag (0 or 1). Write all commands, including zeroes. The versioned plan export prevents judges from silently interpreting the older command format.

The [judge](src/judge.rs) accepts up to 4 MiB of module bytes, one instance, one memory up to 64 MiB and one table of up to 16,384 elements. Initialization through buffer discovery has 100 million Wasmtime fuel units. Terrain and planning together have the greater of 50,000 per actor or a floor of 400 million on tick zero and 100 million thereafter. Peak tick fuel includes initialization. These are guest limits. For public intake, use an updated disposable machine without credentials, apply process limits and verify the isolated runner before accepting submissions. See [Wasmtime security guidance](https://docs.wasmtime.dev/security.html), [Docker resource constraints](https://docs.docker.com/engine/containers/resource_constraints/) and [network isolation](https://docs.docker.com/engine/network/drivers/none/).
