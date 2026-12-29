# Battlefield courses

These eleven movement tests reproduce common RTS decisions with synthetic geometry, orders and hazards. The referee schedules engagements and casualties. Solvers issue movement commands only. No weapon simulation, game assets or external data are needed.

```sh
cargo run --release --locked -- control --seed 137
cargo run --release --locked -- dynamics --seed 137
cargo run --release --locked -- wreck --seed 137 --replay wreck.html
```

Use the same seed and actor order to compare two recordings. In a replay, select **Movement quality** for the tail delays and steering breakdown. Click a formation or event bookmark to inspect its timing. The congestion map estimates slow movement from sampled positions. Official stall and exposure measurements come from the referee at 30 Hz.

## Control

| Course | Assigned units | Situation |
|---|---:|---|
| `attack-move` | 32 | Two temporary firing lines interrupt eight tanks. Resume the original advance between contacts and after the second one. The infantry keep their initial orders. |
| `command-spam` | 23 | Two bursts of eight clicks hit the cars while the tanks continue. Follow the last sustained order of each burst. |
| `make-room` | 7 | Three idle tanks occupy a narrow street. Move them into the side bays, let the column through, then return them to their original positions. |
| `kite` | 8 | Follow eight connected moving legs around a drifting exposure circle. Cutting the corners risks exposure. |
| `squeeze` | 16 | Compress a wide tank line to pass through a long single-file corridor. Reassemble at the rally line before the final advance. |
| `unreachable` | 12 | The original destination is across a continuous barrier. Approach the reachable bank without oscillating. A later fallback order assigns accessible posts. |

Orders shorter than one second are visible while active and can change the course of a vehicle. They impose no expectation of arrival. The longer holds and moving posts earn the intermediate credit described in [the protocol](PROTOCOL.md). The disconnected order earns initial approach credit before replacement. Only the fallback posts count for final arrivals.

## Dynamics

| Course | Assigned units | Situation |
|---|---:|---|
| `artillery` | 64 | Four infantry sections assemble, scatter three seconds before impact, then regroup. The footprint spreads and shifts before clearing. |
| `reinforcements` | 36 | Two waves join a tank column from opposite map edges, rendezvous and follow it on the march. |
| `wreck` | 15 | A referee-controlled scout is destroyed inside the narrow crossing. Back out and divert the main column around its actual final footprint. |
| `factory-rush` | 40 | Each of two factories produces ten pairs from the same pads. Both streams merge through a shared gate and cross on the way to their posts. |
| `slick` | 32 | The direct road temporarily turns to mud, slowing wheels more than tracks. The firm bypass has nine oncoming referee-controlled cars. |

The actor array keeps stable indices for the entire case. A vacant slot has group `u16::MAX`, is excluded from physics and can later become active. Check `actor.active()` before using its pose. A blocked factory pad delays insertion until its footprint clears. Units that never leave production still count as missed orders. A scripted casualty is excluded from the arrival denominator. Its hull is rasterized using the physics collision tests, and a closure waits for occupants to escape.

A grid revision can change terrain cost or exposure without changing wall occupancy. Replays show the scheduled terrain at each sampled tick. Actors awaiting production, removed from play or traveling inside a transport are absent from the map and heat layers. Selecting a vacant ID keeps the same selection when it appears again.
