# Traffic Challenge blind pilot

Six independent coding attempts took place in two rounds. The most useful result came from the second round. The planner with the best practice score, Maple, finished last on unfamiliar field missions and first on the later tactical orders test. Performance on familiar road layouts predicted only part of the task.

## Round one, release 0.3

Three fresh sessions of the same model received separate source trees, a five-minute budget and no access by instruction to other entries, the network or the private pack. The reference solvers were available. The organizer generated a pack before the competition and froze the submitted modules and solver sources at the deadlines. Each module faced four new layouts, two actor orders and 23 courses, for 184 cases. Each case ran once.

| Planner | Public score | Unseen score | Settled out of 36,496 | Cases with a starved group |
|---|---:|---:|---:|---:|
| Indigo | 76.79 | 77.92 | 30,339 | 0 |
| Copper | 73.49 | 74.87 | 28,173 | 2 |
| Jade | 71.82 | 73.56 | 28,500 | 8 |
| Starter | 57.41 | 59.64 | 21,292 | 24 |

Indigo and Copper independently exploited the unobstructed perimeter of the street grid. In one public case Indigo delivered 64 of 64 units for 90.85 points while avoiding the interior. Indigo also reported 87.06 points on an evacuation with 196 units of contact correction per actor. Jade found the deadline summary showed 96.44% while only 18.13% of orders met the actual deadline. The other 22 courses were contributing perfect scores to that metric.

Several attempts reused public parking or pathfinding logic. All three flagged the lack of conflict in the 100,000-person workload. Congestion, pushing, changing orders and private course families needed independent tests.

## Changes driven by the pilot

* The city now includes interior posts and breaks in the outer through-roads. New arrivals lose credit in proportion to how far the contact solver had to push each actor. A stranded group also reduces the formation score.
* A short queue gets time to clear. Circling without approaching the current goal eventually costs points. A closing road denies new entrants as occupants leave.
* Objective summaries use the cases in which each task exists. Redirects reward the first order as well as the final stop. Escort credit covers the time the leader is moving or unsettled.
* The open-ground sweep remains a scaling control. A separate 50,000-person surge includes two-way flows and obstacles.
* Blind checkouts omit the alternative planners and the field and tactics generators before the first Git commit.

The original solver sources were rebuilt against a development judge for seven new field missions. Early measurements showed all five tested policies around 96.8 on the ford and single-digit scores in the vehicle yards. The revised layouts sent traffic in opposite directions and varied exit width. On six fresh layouts with two orders each, the starter scored 62.34, Jade 61.73, Indigo 60.30, Copper 59.77 and Hybrid 54.12. All submissions had already frozen. These results informed development and are unsuitable for independent validation.

## Round two, withheld field missions

Three fresh sessions had roughly four minutes each, the starter and 23 practice courses. Their checkouts exposed the rules and terrain interface, with no reference implementations or field layouts. A full organizer judge ran 30 courses × two private layouts × two orders once. A separate pack tested the seven unfamiliar courses on six other layouts and two orders, twice per case. The repeat verified deterministic results and supplied timing samples.

| Planner | Practice | Full private score | Unseen field score | Field cases with a starved group |
|---|---:|---:|---:|---:|
| Birch | 60.33 | 67.92 | 75.02 | 0 |
| Cedar | 59.52 | 61.20 | 62.72 | 13 |
| Maple | 62.52 | 62.01 | 49.91 | 20 |
| Starter | 47.98 | 54.12* | 61.18 | 10 |

\* The starter exceeded the full private run's tick budget at 39.55 ms worst p95. Its quality score is diagnostic. All three entries qualified. This was a shared machine with other workloads running, so timings should be remeasured on a dedicated runner.

Birch averaged 72.2 on motor-pool deployment against 14.1 for the starter. Cedar scored 86.1 on exposure avoidance against 42.1. Maple averaged 9.2 on the muddy crossing against 77.0. The estimated paired gain over the starter across the seven missions was +13.84 for Birch, with a 95% whole-layout bootstrap interval from +12.94 to +14.70. Cedar's interval ran from −0.60 to +3.92. Six layouts give limited precision.

## Tactical orders after both rounds

The five additional courses draw on common RTS movement mechanics. They use a moving screen, successive checkpoints, dispersion and regrouping, a partial change of orders, and a tracked vehicle withdrawal. In the first trial nearly all entries handled open-ground dispersion and the moving screen identically. The final tasks add a contested crossing and cover with limited exits. A replay check also found continuous goal updates could reset the jam detector, now covered by a regression test.

The final tactical evaluation crossed five courses with six fresh layouts and two orders. Each of the 60 cases per solver ran twice. All entries qualified.

| Planner | Score | Settled out of 1,776 | Mean intermediate order credit |
|---|---:|---:|---:|
| Maple | 73.94 | 1,771 | 86.4% |
| Cedar | 71.34 | 1,768 | 84.8% |
| Birch | 69.50 | 1,759 | 83.3% |
| Copper | 68.42 | 1,766 | 84.8% |
| Starter | 67.28 | 1,669 | 84.8% |
| Indigo | 66.33 | 1,738 | 82.1% |
| Hybrid | 64.62 | 1,732 | 81.1% |
| Jade | 63.51 | 1,724 | 80.7% |
| Direct | 37.04 | 1,158 | 65.3% |

The organizer rebuilt each frozen solver with the release adapter for this test. The new reverse control defaults to off. None of the six entries were written with that option available. A planner can achieve high final arrivals by ignoring the withdrawal, so the referee grades intermediate legs independently.

## Interpretation

These are development experiments with one model, separate directories and a shared host. Isolation was by instructions and independent context. No OS sandbox separated the agents. Time limits were enforced on submitted files. Model costs, token budgets and different agent models were outside this experiment. Scores across different judges or packs should be read separately.

The seven field courses and five tactical courses are now public. Fresh seeds change geometry, orders and dynamics. For a claim of generalization to completely new tasks, keep additional generators private and freeze them before accepting entries. A strong external test would include independent authors, more layouts, several model families and a controlled timing machine. The benchmark measures movement planning under RTS conditions. Full combat, hidden enemies, economy and human input skill remain outside its scope.
