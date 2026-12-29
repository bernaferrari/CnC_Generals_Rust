# Movement quality in Traffic Challenge 0.5

Each result includes `outcome.control`. A 100 here means no extra movement penalty. Multiply this number by completion and by the fraction retained after the [ordinary penalties](PROTOCOL.md). Completing no orders cannot earn points from smooth motion alone. Cases without any player orders have no control score and report zero.

For example, one stranded actor among 1,000 can be invisible at p99. One such actor costs four percentage points of control credit for being stuck and three more for losing the clean finish, before any duration, formation or completion effects. Percentiles still reveal slow but successful convoys.

## Reading a case

- **Stuck units.** `stuck_units` counts actors with six or more continuous seconds without progress when the case ends, including actors going in circles. An actor that spends six continuous seconds at a fixed post without ever stopping for half a second also counts, reported separately as `unsettled_at_post`. A scheduled unit that never materializes because the pad stays blocked also counts. `blocked_spawns` reports that subset. A delayed deployment is measured from the scheduled spawn until the actual appearance or case end.
- **Queue recovery.** `worst_stall_s` measures the longest continuous physical stall across all ordered actors. `worst_no_progress_s` measures the longest time without meaningful approach, including the three-second grace period used by the ordinary penalty. A recovered actor retains its measured delay but loses the stuck flag. Pre-release time, vacant slots and service intervals with no active destination cannot accumulate stall time.
- **Arrival delays.** Subtract nominal trip time from release-to-arrival seconds, floor at zero and use the nearest rank across all ordered actors. Use the scheduled deployment tick if later than release. Misses use the end of the case, shuttles use first arrival. `formation_recovery_s` is the largest within-group spread between the earliest and latest such adjusted delays.
- **Nominal time.** Divide required self-propelled distance by the actor's layout speed. Include intermediate orders that receive a tracking sample and their moving segments. If nominal arrival at a leg endpoint is earlier than its expiry, wait there until the order ends. Subsecond clicks provide no extra distance or delay allowance. Count the supply truck's four dock visits and three crossings, the repair bay approach and departure, and the ferry's required outbound and return trips. Add scheduled dwell times. Passengers pay one nominal vehicle crossing and two dwells, with only approach and departure counted as walking. Optional tunnels and overpasses keep the direct reference. Involuntary teleports add no driven distance.
- **Formation cohesion.** Twice a second, compare each active actor's vector from its post to the group's mean vector. A member is detached if the difference exceeds twice the arrival radius plus 1.5 seconds of nominal travel. `detached_fraction` pools detached member samples over all eligible member samples. Singleton groups, shuttles and independent service trips are exempt. Units can compress and reform, but sustained separation costs more.
- **Response.** `response_s` is the mean waiting time per active order before the actor enters tolerance or advances a quarter of its ordinary tolerance toward the current goal. This uses executed displacement projected toward the goal. A target moving closer alone does not qualify outside tolerance. Time up to cancellation or case end counts for unanswered orders. Successive positions of one moving target share one response clock.
- **Stop and go.** A restart crosses 25% of nominal speed after cruising and spending at least 0.2 seconds below 5%. Once per order, forgive a restart if a half-second stall coincided with moving traffic at 25% speed or more in the same or a neighboring 60-unit square. This local flow heuristic cannot waive the delay, a persistent deadlock or subsequent stop-start cycles. The raw count includes those forgiven restarts.
- **Oscillation.** Count opposing heading sweeps of at least 12° within one second. Count route reversals independently when consecutive half-second displacements exceed 120° apart and each covers at least half the ordinary tolerance. A tracked vehicle can reverse course without rotating its hull. Replacing the order resets these comparisons.
- **Arrival stability.** An overshoot requires entering tolerance and leaving by more than a quarter of ordinary tolerance. `idle_drift` averages each actor's largest displacement from its settled position while the same fixed order remains active. Moving targets are exempt. Parked bystanders retain their separate disruption penalties.

## Formula

Start at 100. Each row deducts up to the listed points using `points × x / (x + scale)`, where `x = max(0, measurement − grace)`. Event frequencies divide by the number of observed actor orders, including repeated assignments. The clean-finish deduction is binary.

| Measurement | Grace | Scale | Points |
|---|---:|---:|---:|
| `stuck_units` | 0 | 1 | 8 |
| `worst_spawn_delay_s` | 1 | 4 | 2 |
| `worst_stall_s` | 4 | 8 | 2 |
| `worst_no_progress_s` | 6 | 10 | 2 |
| `p95_delay_s` | 2 | 8 | 1.5 |
| `p99_delay_s` | 2 | 8 | 1.5 |
| `formation_recovery_s` | 3 | 8 | 3 |
| `response_s` | 0.5 | 2 | 3.5 |
| `stop_starts` minus `queue_restarts` per order | 0 | 2 | 2.5 |
| `detached_fraction` | 0 | 0.2 | 3 |
| `heading_reversals` per order | 0 | 3 | 2.5 |
| `route_reversals` per order | 0 | 1 | 2.5 |
| `overshoots` per order | 0 | 1 | 2.5 |
| `idle_drift` | 0.5 | 4 | 2 |

Deduct three more points unless all player and independent orders complete, all required services finish, no actor is stuck, all bystanders end at home, no overlaps remain and no wall penetration occurred. Shuttle completion requires at least one leg per actor. Scripted removals before the horizon are excluded from arrival counts. Incomplete mission objectives, exposure, throughput and deadlines retain their separate scoring rules.

The [implementation](src/evaluation/quality.rs) and [trajectory tests](src/evaluation/quality/tests.rs) specify the exact measurement boundaries. Run `cargo test --release --locked --lib evaluation::quality` to check them.
