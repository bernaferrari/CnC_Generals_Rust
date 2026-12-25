# Instance binding model

## Goal

Multiple game instances can live in one process. Mutable simulation and
presentation state must not sit in process-wide `static` / `OnceLock` / `LazyLock`
cells. Each instance owns its mutable state. Existing free-function bridges
resolve scoped services while callers migrate to explicit owner borrows;
scoped publication alone does not establish instance isolation.

## Native match ownership

Each engine has a [MatchOwner](../Code/Main/src/cnc_game_engine/match_owner.rs).
The 30 Hz simulation and the host take turns with one boxed `GameLogic`.
The box keeps its address through handoffs. An epoch identifies the admitted
match within an engine. The identity of its `WorldServices` distinguishes two
engines that happen to have the same epoch, frame number and object IDs.

| Operation | Source of data | When the worker is busy |
| --- | --- | --- |
| Draw, pick a view, show a tooltip, poll status | Completed presentation and its matching metadata, plus the displayed camera and HUD | Keep drawing the published frame |
| Native GPUI battlefield input | Per-window [input queue](../Code/Main/src/cnc_game_engine/gpui_single_host/battlefield_input.rs) | Reserve the next handoff and return from the callback |
| HUD command, pause, resize or focus change | Host with earlier input drained | Wait for the handoff before changing interaction state |
| Save, restore, reset or replace the match | Host with the requested epoch | Acquire the match and reject stale requests |
| Shutdown | Returned world and exclusive scene tokens | Join the worker without resuming commands or replaying effects |

During a tick the host has a `DisplayedMatch`. Code that can run in both
phases uses `displayed()` or `try_host()`. Direct gameplay access through
`host()`, `host_mut()` or the synchronous dereference adapter requires a
host phase. Calling those accessors from a paint callback can panic.

A late draw may skip visual frames. The [worker](../Code/Main/src/cnc_game_engine/sim_worker.rs)
retains ordered effects until collection. It checks reservations before
starting a catch-up tick. GPUI drains waiting gestures before the next
submission and discards old gestures on an epoch change. Ctrl+Shift+P shows
queue delay from receipt to dispatch alongside simulation and frame costs.
That interval ends before any subsequent tick or display refresh.

With retail content installed, run the [native handoff check](../scripts/check_match_handoff.py)
from `GeneralsRust` after a GPUI debug build. It uses a temporary user profile,
drags the camera, orders a unit to move, pauses, resumes, saves, advances
the match and checks that the restored simulation runs again.

```sh
python3 scripts/check_match_handoff.py --binary target/debug/generals
```

## The three scoped stacks

| Stack | Crate | Type | Publish API |
|-------|-------|------|-------------|
| `ACTIVE_STACK` | Common | `Arc<CommonServices>` | `with_common_services` / `install_common_services` |
| `ACTIVE_STACK` | Main | `Arc<MainServices>` | `with_main_services` / `install_main_services` |
| `SCOPED_ACTIVE` | GameLogic | `PublishedOwner` (`Core(EngineStores)` or `Services(WorldServices)`) | `with_active_stores` / `with_world_services` / `install_*` |

Each is a `thread_local!` `RefCell<Vec<…>>` nestable stack. Push on enter, pop on
exit (including unwind). Innermost entry wins for `active_*()` / `try_*()`.

These three TLS stacks are the **only** allowlisted process-adjacent bindings
in `scripts/count_globals.sh`. They hold `Arc` handles to instance bags, not
the game state itself. Gameplay fields live **on** those bags
(`WorldServices`, `CommonServices`, `MainServices`, `GameClient`,
`AudioManager`, …).

## Isolation rules

1. **Two instances on one thread** — nest or switch publish scopes. Outer
   instance is restored when the inner scope ends. Do not leave an instance
   published across unrelated work on that thread if another instance may run.
2. **Across threads** — each thread has its own stack. Publishing on thread A
   never makes that bag visible to thread B. Share state only by passing
   `Arc<…Services>` explicitly.
3. **No process fallback bag** — unscoped `active()` / `active_services()` /
   `common_services()` panic. Constructing a world must not publish a process
   singleton.
4. **Live GameClient** — pass the receiving client or a narrower owner
   explicitly. The former raw live-client snapshot slot has been removed;
   this alone does not establish isolation of every presentation callback.

## Application channels

C++ creates `TheMessageStream`, `TheCommandList` and `TheFileSystem` once in
`GameEngine::init` and never resets them per match. In Rust they live in
`CommonServices::application` (`ApplicationChannels`). The application's boot
bag creates the channels; every bag derived inside that application (each
world's fresh Common bag, worker publications) shares the same `Arc`, so
messages appended under one published bag are read under another exactly as
with the C++ singleton, while a second game instance in the process has its
own channels. GameClient-level singletons use `ApplicationChannels::extension`.

## Multi-instance host

`cnc_game_engine::multi_instance` (binary `generals_multi`) boots N complete
`CnCGameEngine`s, one per thread. Each thread publishes its own
`MainServices` / `CommonServices` scope for its whole life; the only shared
object is one host-owned wgpu device that every engine adopts through its own
`DeviceAuthority` (`ww3d_engine::HostGpu`, `Engine::new_headless_on`). Each
engine renders into its own headless target, copies it into a grid tile on
that device, and the host composites the tiles into one labelled window or an
off-screen grid for PNG dumps.

## Budget gate

`scripts/globals_baseline.json` records current ceilings, not a claim that
the codebase has reached zero globals. `scripts/count_globals.sh --compare`
(via `GameClient/tests/globals_budget.rs`) **fails if any crate count rises**.
Lower the baseline only when a global is deleted; never raise it to hide a new static.

## Prefer explicit ownership

Long-term, delete SCOPED_ACTIVE / ACTIVE_STACK call sites by passing
`&WorldServices` / `&CommonServices` / `&mut GameLogic` down the stack (C++
ownership-through-the-engine). Until then, publish for the duration of a call
batch with `with_*` helpers.

Main pose changes pass the receiving pathfinder through movement, containment,
creation and restore callbacks. Position occupancy is updated at the original
integer trigger-position transition; an enclosed garrison passenger is held
before its center-position callback. Same-ID worlds are exercised across
creation, movement, containment, deferred destruction and save/load. This does
not establish complete pathfinder-event or save/load parity.

Main path searches return owned raw nodes with optimized links and per-node
layers. Movement uses a validated raw-node cursor and the raw predecessor for
bridge transitions; snapshot transfer retains both route and cursor. Batched
repaths and waypoint chains carry their own routes rather than reading the last
search's metadata.
Quick-path queries compare the receiving world's endpoint layers, including a
bridge deck above impassable ground. The query uses non-crusher connectivity,
as in C++.

The Core construction manager lives directly in its world manager bundle;
construction ticks borrow it mutably and release the lock before callbacks.
The lock and scoped world selection remain until the scheduler can loan the
driving instance directly. Superweapon completion alerts select the local player
from the structure's world. Parent AI reentry, task admission, owner-bound path
queues, other completion effects and ordered wall-fall callbacks remain.

Projectile flight begins at the selected draw launch transform; scaled shell
speed uses that position and the target geometry center. Retail Superweapon
General Patriot launch and same-ID two-world flight are exercised against the
Zero Hour archive. Vanilla Patriot model verification requires a nonempty
base-game W3D archive. Missile ignition, fuel expiration and ground contact use
the original update ordering; detonated missiles hide their model and retain
their trail until delayed removal, including across save/load. Zero-weapon-speed
Tomahawks retain their tracked target. Synthetic fallback and non-THRUST
motion gaps remain.

Remote C4 placement requires the receiving world's authored sticky-bomb object;
its final SlowDeath phase dispatches FX before the authored weapon. Car bombs
fire their selected weapon instead of a fabricated explosion. Pilot loss
preserves independent disable timers and checks object birth across callbacks.

Core OCL delivery resolves an existing transport through its creation context
and dispatches through the borrowed AI without reacquiring it. Special-power
dispatch releases the owner's read guard before movement initialization.
Location-targeted OCL delivery uses the C++ angle overload, which creates a
transport; no-target delivery reuses the owner. Scheduled native Core payload
delivery and specialized-AI birth remain separate gaps.

## Client presentation migrations

Contained-selection flashes are queued and drained by the receiving
`GameClient`; selecting the same object ID in another client does not drain
that queue. Selection transitions are captured during owned presentation
synchronization.

Control-group membership is observed from that client's `SelectionTranslator`.
Indicator drawing receives its group style, tactical view and display-string
manager explicitly. Move/drop and same-ID membership regressions cover these
loans, not the whole drawing pipeline: standalone visual facts still consult
`OBJECT_REGISTRY`, and font resolution still reaches the legacy live-client
adapter. Legacy squad writes remain for the unmigrated gameplay consumers.
