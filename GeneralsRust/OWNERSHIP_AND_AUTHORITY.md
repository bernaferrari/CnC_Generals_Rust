# Ownership and Authority Policy

> Borrow first, stable IDs second, `Arc` only at real sharing boundaries.

Preserve C++ **behavior**. Do not preserve C++ **pointer ownership**.

## Authoritative Simulation Owners

| Layer | Path | Status & Role |
|-------|------|---------------|
| Live match simulation | `Code/Main/src/game_logic/` | **Authoritative** host for native match simulation (objects, players, tick loop, combat, production, movement, scripts, save/load). |
| Pure deterministic kernels | `Code/GameEngine/Sim/` | **Authoritative** pure simulation rules and deterministic kernels reused by `Main` (no ambient globals or engine singletons). |
| Transitional compatibility + `ModuleFactory` data layer | `Code/GameEngine/GameLogic/` | **Non-authoritative** for native match simulation; supplies shared types, `ModuleFactory`/module-data registration, and compatibility adapters. Its `ai/`, `path/`, `formation/`, `state_machine/`, and `supply_system/` subdirectories are legacy/non-authoritative for native matches. |

Sealed modules inside `Code/GameEngine/GameLogic/` (do not edit without explicit `Unseal:` per `sealed_modules.toml`):
- `Code/GameEngine/GameLogic/src/resource.rs`
- `Code/GameEngine/GameLogic/src/system/radar_notifier.rs`
- `Code/GameEngine/GameLogic/src/system/world_logic_managers.rs`

## Runtime interfaces and original-game comparisons

The application owns mounted content and command channels. A match receives
those channels explicitly and owns its objects, players, rules, clocks, RNG,
and pending commands. Creation, ordinary updates, and restore should use
the same owners. Pass a narrow mutable borrow during the 30 Hz simulation
step. Keep synchronization at actual sharing points such as asset workers
and audio playback. Preserve the original order of callbacks and effects.

Here is the dependency direction for the remaining migrations.

```text
Input -> typed game commands -> match
Match -> completed presentation facts -> UI / world renderer / audio
Match -> subsystem save continuations
```

The native `CnCGameEngine` and headless shell smoke gate publish
`PresentationFrame` from the receiving `GameLogic` with `try_publish`.
Registered objects supply the roster for match start, hint initialization,
and frames published after simulation steps. The engine and renderer share
the completed frame. The smoke gate checks each frame number and the
selection shown by the UI consumers.

`try_build_from_logic` uses the same frame builder for queries and leaves
accepted weapon discharges pending for publication. Both entry points sample
camera fade from the receiving interpreter before consuming frame receipts.
Unit tests exercise creation, retirement, containment, production, and combat
through the receiving simulation and its completed frames.

Move WGPU, model, texture, and widget handles into their consumers as the
presentation interface is narrowed. A pixel renderer or a different UI
should consume the same completed facts and submit the same commands.
Where a synchronous callback needs presentation data, pass that capability
at the call site and keep the original timing. Save continuations belong
to the subsystems that resume them. The world restore path validates
identities and installs those continuations in dependency order.

Native save admission prepares a separate match through reset, map
foundation, snapshot restoration, and post-processing. This follows the
phase order of C++ `GameState::loadGame` while keeping the running match
intact during validation. A candidate's team factory captures any legacy
Core script callbacks. Preflight checks the candidate's world identity
and rejects unexpected callbacks before retirement of the live match.
The host publishes the replacement's compatibility binding at commit.

Match original C++ symbols to their reachable Rust owners in
`PORT_PROVENANCE_REVIEWED.json`. One C++ symbol can have several Rust owners,
and several original symbols can use one Rust implementation. Record an
accepted substitution on the applicable assignment. The provenance check
flags missing or stale mappings, while `PORT_BEHAVIOR_EVIDENCE.json` pins
the scenario, observed output, and executable comparison. Use the same
ordered observations for both implementations. Good witnesses include
logic-frame transitions, RNG state, damage and FX events, save continuation,
and presentation facts. Use a declared tolerance for backend output when
the comparison requires one. A bounded test proves its tested behavior.

From the repository root, look up the original symbols and evidence behind
the allocation-free circle iterator.

```sh
python3 GeneralsRust/Code/Main/scripts/generate_port_provenance.py \
  --repo-root . \
  --lookup GeneralsRust/Code/GameEngine/Common/src/common/discrete_circle.rs \
  --symbol upper_spans
```

The same command accepts the original C++ path and qualified symbol.
The result includes current blockers and the replay command when executable
evidence exists. Run that command before refreshing a changed source pin.
Keep the port comparable by testing behavior at the interface even when the
Rust owner, algorithm, or file layout changes.

`Code/Main/scripts/verify_ocl_force_parity.py` compares the original C++
matrix force calculation with Rust's shared OCL helper. It checks the
order and bounds of RNG requests and compares force vectors within a
declared rounding tolerance. Main's authored death tests exercise the
same helper through object creation and SlowDeath callbacks.

Armor and object-creation-list fallback initialization is once per world;
GameLogic audio resolver registration is once per CommonServices owner.
Each VideoPlayer owns its provider registration. These changes prevent one
instance's initialization from skipping a peer, but the ambient audio and
live-client movie access paths still require explicit owner migration.
Client reset and destruction borrow the receiving client's light state directly;
ray and tracer cleanup still uses live-slot-gated global streams.
The standalone Core display and loading-screen pump borrow the receiving
client's decals and projected decals. Main's native render path is separate.
Core ghost capture carries recoil from its receiving client into the render
bridge; it no longer re-enters the live-client slot for that recoil.
Particle-manager initialization installs into the receiving GameClient; the
GameLogic particle bridge and INI overlay still use ambient client access.
Terrain class art admitted by a receiving virtual reader is registered with
that visual's texture manager; reload invalidates its GPU texture cache.
Texture batching beyond 16 visible classes remains a separate parity gap.
Wasm GPU context and shared-device handles no longer assert Send/Sync; the
shared engine uses a thread-affine Rc on wasm while native retains its
thread-safe owner. Other wasm renderer wrappers still assert Send/Sync and
require migration; browser execution is not verified.
Decal generators hold exclusive mesh borrows until cleanup rather than raw
mesh pointers. The mesh behavior test does not prove rendered decal pixels.
WWMath plane and sphere edge arithmetic follows the compared C++ exact-zero,
inclusive-segment and double-intermediate behavior; these leaves are unsealed.
AABox and line-segment arithmetic follows the compared C++ boundaries and
transform order; random initialization advances a caller-owned stream.
The optional W3D device surface owns its window through wgpu's safe surface
API. Its unused raw-pointer draw adapter was removed; the remaining primitive
API accepts borrowed slices and currently records statistics rather than drawing.
The BIG archive reader keeps an open file and reads bounded entries on demand,
so external truncation produces an I/O error rather than invalidating a mapping.
Windows audio callbacks retain a shared context for the duration of each
invocation; Windows execution remains unverified on this macOS host.
Possible-destination queries have an interleaved ground, aircraft and ignored
obstacle regression across independent worlds and snapshot restore. Core path
search still has ambient registry fallbacks for other obstacle observations.
Direct deletion of an authored required spawner destroys each still-live child
in roster order without invoking its death behavior; optional children survive.
An initial-burst budding spawn invokes its structure producer's exit callback
even when reservation finds no door, then restores the parent producer and
consumes the burst. Weapon continuation queries the receiving partition and
excludes targets exactly at the authored range boundary.
Garrison fire excludes targets inside enclosing containers, matching the
WeaponSet direct-target guard; the enclosing building remains targetable.
Transport passengers select an eligible authored weapon slot per target before
range checks and discharge. Area damage visits the larger authored damage
radius even when secondary health damage is zero, allowing outer shockwaves.
WWAudio device channel creation exclusively borrows its AudioSystem instead of
retaining a raw parent pointer; the streamer retains the resulting channel,
not the system borrow. Native-endian decoded PCM bytes remain unchanged.
WWLib surface writes use an exclusive mutable borrow, including blits and
font rendering; the lock exposes bounded slices rather than mutable pointers.
WWLib vector pointer lookup validates addresses and alignment without computing
an offset between unrelated pointers; zero-sized elements resolve to index zero.
Windows resource files copy bytes while their resource-only module is owned,
then release it; arbitrary raw module handles are no longer accepted. The
Windows module was cross-checked but not run on a Windows host.
The Common game entrypoint owns its argument vector before the async future
is polled; no caller-supplied raw pointer array or separate count is accepted.

The legacy byte pool checks allocation-size arithmetic and tracks live slots
before freeing them. Its address-only interface still cannot distinguish a
stale pointer from a later allocation at the same address; replacing that seam
requires owner-scoped identities and borrowed access.
Typed pool handles access objects only through lock-scoped closures. Explicit
free releases its pool ownership, and validity checks both occupancy and the
generation while holding the same lock; generation wrap can still admit ABA.

## Authored stealth and weapon continuation

StealthUpdate reads the admitted authored module and owns its enabled state,
scheduler wake state, remaining granted update count, and detection and cloak
deadlines on the live Object. The frame-counted grant pauses while its update
does not execute. Construction consumes one draw from the receiving session's
client RNG for the initial opacity phase; weapon slots retain their own
last-shot frames. Replacing a selected authored weapon row creates fresh slot
runtime. StealthUpdate.cpp and Weapon.cpp define the timing and serialization.
Primary weapons are created only from explicitly authored weapon data or a
resolved authored weapon template; a unit's kind does not imply a default gun.

Startup admits an owned ordered object, weapon, science, and action content
bundle; NewGame rejects missing admitted content rather than reconstructing it
from the raw asset snapshot. Session control returns `Result<bool, String>`:
errors propagate admission failures, `false` preserves rejected PlayerTemplate
binding, and `true` reports acceptance. Faction and template wrappers propagate
that result. Standalone startup callers load their own ordered bundle.
Authored detection EVA names pass through the ordered match owner to the
recipient speaker.

The live host Object owns native-indexed weapon condition bits, including
RiderChange flags that overlap other writers. Each native set or clear updates
the selected weapon row immediately; slot runtime survives when the row does
not change. Rust world schema 42 rejects older positional layouts; WS5 carries
weapon-slot continuation and WSFL v3 carries the complete condition bitset,
its model state, and rider state. This is a Rust snapshot cutover,
not original-executable save interoperability. Before merging rider changes,
the stealth-filtered run passed 223 tests with 10 baseline failures.

## Delayed strike delivery

Each queued artillery, Scud, or carpet-bomb delivery retains its own committed
identity and is applied separately. Overlapping damage is not collapsed into a
formation prefix. Rust snapshots preserve delivery identities and queue-time
draws. Equal-frame ordering uses formation index; equivalence to the original
native scheduler's heap order remains unverified.
Live carpet-bomb delivery ownership survives snapshot restoration; live payload
flights retire before damage callbacks to prevent duplicate impact on re-entry.
Exact live-strike attribution, callback-error recovery and Scud/artillery flight
continuation remain open.

## Authored point defense

Each carrier owns a separate clock and target for each authored
PointDefenseLaserUpdate module. The receiving world resolves its weapon and
target relationships; carrier names do not install point defense. Scan,
cooldown, target and in-range state survive Rust save/load. Native module
timing and target selection follow PointDefenseLaserUpdate.cpp; full original
Xfer byte compatibility has not been verified.

## Authored death weapons

Each object's authored FireWeaponWhenDead modules dispatch through its receiving
world's weapon and OCL content; Bomb Truck names no longer select a detonation.
FireWeaponUpdate cadence belongs to the live object's lifecycle state and
survives Rust save/load. HE/Bio coverage exercises blast, field creation, and
resumed poison damage; original Xfer byte parity remains unverified.
Native UndeadBody ordinary damage uses the receiving world; its first-death
transition remains unsupported until the owned slow-death and OCL continuation
can execute in original callback order.

## Authored radar and cash bounty

Radar contributions come from the receiving object's authored RadarUpgrade
modules and their actual upgrade state, not command-center or vehicle names.
GrantUpgradeCreate and research take the same module-admission path, including
authored RadarUpdate extension timing. CashBountyPower retains each module's
authored Bounty percentage; object creation checks its required science and
adding a science wakes only modules requiring that science. Both paths only
raise the controlling player's existing bounty. C++ references are
RadarUpgrade.cpp, CashBountyPower.cpp and Player.cpp::addScience.

## Authored Overlord and Helix riders

ObjectCreationUpgrade and its receiving OCL create the actual portable object;
the hull no longer synthesizes a bunker, weapon or propaganda source from an
upgrade name. Overlord contain queries redirect to the contained rider's real
module, including presentation capacity and roster. The rider owns its weapon,
propaganda behavior and body damage. Helix keeps its portable rider separate
from its passenger roster; authored initial payloads enter their receiving
contain module, including Overlord redirection through an installed rider.
The portable rider may fire, while nested containment forbids firing.
PassengersFireUpgrade participates in authored UpgradeMux order and its
execution marker persists with the object's upgrade snapshot. The lifecycle
record carries the physical rider identity and redirection phase and rejects
the former boolean-based payload. C++ references are OverlordContain.cpp,
HelixContain.cpp, PassengersFireUpgrade.cpp and Object.cpp::isAbleToAttack.

## Accepted shots and delayed-damage ownership (2026-10-04)

The driving `GameLogic.combat_system` owns accepted shots and materialized
projectileless delayed damage in two private vectors. Every existing host fire
producer receives that same combat owner, and both existing due phases borrow
it. Construction creates empty queues; the actual GameLogic reset clears only
its queues before ObjectId reuse. The global `PENDING_PROJECTILES` and
`LIVE_PROJECTILELESS_DELAYED` mutexes and their five production acquisition sites
are removed (hq-rag5i, hq-s5j7c).

Acceptance retains lifecycle stamping before the existing authority gate. The
ordinary drain takes its own accepted batch in the existing order. The accepted
record moves into the delayed queue instead of being cloned. Source/target
identity, frozen launch effects, travel calculation and selection/application
order remain unchanged. Actual normal attack tests check ammo consumption and
discharge recording before testing foreign drains, reset/reused IDs, FIFO
repeated shots and frozen source data after source destruction. Separate actual
materialization tests cover delayed damage across interleaved worlds.

Moving projectiles retain launch-time weapon conditions and their own authored
upgrade state. Research completed in flight updates only projectiles belonging
to that player; impact combines the captured and current conditions before
applying the authored weapon bonus. Both survive Rust snapshot restoration.
`DumbProjectileBehavior.cpp` defines the original condition lifetime.

MissileAI flights now create a real projectile Object in the receiving world;
the combat record retains flight-state metadata while locomotor, physics and
pose live on that Object. Retirement checks the Object's birth identity and
native snapshots retain both the Object and flight continuation. Ten projectile
admission cases, seven retail battery cases and eight retail flight cases passed
before the latest snapshot-validation hardening. Ten pending-shot snapshot cases,
encoded pose boundaries and non-finite transform controls pass. Native world
snapshot version 49 rejects earlier versions; C++ save compatibility,
original-executable timing and sleepy-update ordering are not verified. Other
projectile families still use combat-record ownership.

Unsigned deadlines use `wrapping_add`, following C++ `Weapon.cpp:1057`. The
existing raw current-frame comparison is retained: an overflowing deadline can
already be due during the current high frame. Actual materialization tests
cover this C++ behavior, normal waiting and once-only application (hq-8h16h).
The two old Object fire characterizations now inspect actual materialization,
Gattling damage classification, exact damage and absence of flying projectiles.
The stealth characterization includes the firing-forbidden update phase before
testing the allowed recloak deadline; production stealth timing is unchanged
(hq-3npwv, hq-pn6xi).

The coupled shadow fire log, native WeaponStore mirror, lifecycle rules catalog
and bootstrap remain ambient dependencies. Rust still extracts due shots before
callbacks, while C++ invokes a damage callback before erasing its current entry
(hq-lzrdp). Current Rust world schema 23 captures both bridge queues as a required
`PendingCombatSnapshot`. Capture is observational; restore replaces both queues,
including empty state, after roster and lifecycle fixups. Frozen launch facts,
FIFO order and absolute deadlines survive source retirement and restore. This
is Rust bridge persistence, not an invented C++ WeaponStore Snapshot chunk
(hq-wg88t); other pending-shot lifetime and effect-state gaps remain hq-nkg0x.

The current decoder validates the version before reading the positional body
and checks the actual bincode 2 legacy decoder's consumed byte count. Direct
Xfer frames the typed queue payload and commits it only after successful exact
decoding. Historical Rust layouts 1–22 and the private GZHS/header/raw fallback
family are retired. C++ named chunks and module Xfer versions remain; original
save interoperability is a separate contract. This is not universal hostile-save
validation or transactional in-place restoration of every subsystem.

These controls establish neither full match isolation nor retail playability,
original-executable differential agreement or a frame-rate gain.

Accepted Object firing now receives its driving unsigned logic frame separately
from floating-point readiness time. Visual capture, sound/autoreload deadlines
and last-fire bookkeeping use that scalar, removing three compatibility-clock
acquisitions per reached firing path. Both ordinary GameLogic producers pass
their own frame and combat owner. Actual same-ID worlds at frames 100 and 300
exercise normal firing after foreign and own drains, with exact ammo, discharge,
damage and timestamp controls. The compatibility clock and its remaining native
consumers are still open under hq-vrkh8 (hq-9crla). Materialized direct and area
impacts also pass the driving frame through damage, healing, status, ignition,
hive respawn and Battle Bus transitions. Compatibility wrappers still obtain
an ambient frame for callers that have not migrated (hq-xciln).

Host weapon bootstrap readiness is private metadata on the exact native
`WeaponStore`, cleared on its actual construction/reset. Two process AtomicBool
memos are removed. Steady host queries inspect readiness and the requested rule
in the same existing catalog borrow; cold admission drops that borrow before
parser/registration callbacks. The native/Common catalogs themselves remain
ambient (hq-hr1dt, hq-mw2kh). Stream selection uses the accepted weapon's exact
rule: a defined empty value does not inherit another slot or a guessed stream.
Per-Weapon stream lifetime and creation order remain separate (hq-ht3rj,
hq-9q13s).

The combat pass is a synchronous coordinator over private admission, object
and ground targeting, hit effects and discharge modules. Its input contains
only the original stack facts, and a typed shot result preserves the original
acceptance point and commit ordering. No second scheduler, world or saved state
is introduced (hq-py43j).

The vision update, visibility snapshot and radar refresh borrow their existing
shroud handles rather than cloning three temporary Arcs. Manager identity,
locking, callback release/reacquisition, reset and snapshot data are unchanged;
the shared manager locks remain. The containing visibility controls retain six
failures independently reproduced at the starting revision and tracked under
hq-972tr (hq-va85k). The healing characterization now preserves the medic source
and HEALING type, matching ActiveBody and Guard retaliation; water damage and
health assertions remain intact (hq-mkwhn). Remaining Object/shadow and visibility
failures are tracked separately (hq-xi5wa, hq-972tr).

## Core Drawable update timing

Core Drawable updates no longer suppress repeated or frozen client-frame
updates through a Rust-only frequency gate. Decal and expiration order follows
Drawable.cpp. Core ClientUpdate callbacks and retirement still require a
receiving-world runtime; this timing cutover does not establish their ownership.

## Death completion and ambient retry ownership (2026-10-04)

Ambient sound retry pacing belongs to the driving GameLogic and reads its
logic frame. Construction is inert; reset and in-place object clearing remove
only that instance's retry state. The former TLS retry map is removed. Existing
shared AudioManager playback queries and the configured 30-frame retry policy
remain separate boundaries; C++ retries per Drawable update (hq-ul1zi,
hq-rei1p). Radius decal presentation likewise receives the driving frame,
including zero; its remaining definition/player/presentation services are
still ambient (hq-ly80h).

C++ SlowDeath, JetSlowDeath and HelicopterSlowDeath final phases call
GameLogic::destroyObject independently of Object::onDie. Rust final completion
now admits the existing destruction event without repeating death-start
callbacks. Explicit final deletion deduplicates against the actual pending
queue, including when a timer already stamped destroyed. Initial HeightDie,
Topple and structure policy are not reclassified. With default authority the
host keeps its three slow-death timers; only active movement authority peels
those timers into their existing shadow completion consumer. Local deadline
execution and post-host shadow completion retain their existing observation
boundaries (hq-zcrmm, hq-ownwz).

Slow/Jet/Helicopter final-death completion vectors now belong to their driving
GameWorld. A typed channel selects the existing Jet → Helicopter → Slow
consumption order. Disabled timer/session work discards diagnostic deliveries;
clear/reset/drop retire only that owner. Three TLS RefCell queues are removed.
The exact clear-entities boundary lives beside the delivery owner and keeps its
previous clearing order (hq-du7d8). Same-ID native timer/consumer tests exercise
interleaving, constructors, resets and authority changes; these fixtures are
not full lethal/onDie asset admission or original flight traces. Authority
publication and the other completion channels remain separate dependencies.

Lifetime and PoisonDoT retain one Object-owned runtime and execute on the
ordinary host frame even when movement authority is enabled. Their duplicate
shadow timer writers, timer writebacks, two TLS queues and obsolete PoisonDot
adapter are removed. Shadow fields are observational copies. Lifetime consumes
one wake, retaining its deadline, matching C++ UPDATE_SLEEP_FOREVER. Poison
passes the driving frame into the existing typed damage kernel, avoiding that
wrapper's compatibility-clock acquisition. CPP interval, dose replacement,
reinfection deadline and initial kill/final destroy distinction stay explicit
(hq-icnfg, hq-e2l4l). Two obsolete source-scanner packs and their four synthetic
atomics retire with the duplicate paths; their twelve scanner tests are not
relabeled gameplay passes. Arbitrary authored timer configuration, frame-zero
poison anchors, post-lethal tint stopping and downstream DamageFX clock access
still need independent evidence.

OXFR runtime payload version 3 preserves exact retained-death status and the
owned KeepObject state separately from the functional Rust death-start latch.
The five earlier vectors keep their byte order; world body schema 23 and
original C++ Xfer remain unchanged. C++ intentionally omits debug-only
m_hasDiedAlready, and KeepObjectDie::xfer adds no custom retained fields: these
are required Rust runtime continuation records. Object/private status and
ActiveBody rubble Xfer provide the original behavior references. Versions 1/2
are rejected before OXFR domain application; whole-world in-place restoration
is not transactional (hq-22x2v, hq-btakc). Actual SaveFileManager disk and
SnapshotBuilder controls exercise retained husks, healing rejection, bridge
revival, live and zero-HP-without-onDie cases. Neither this nor the parsed lethal
continuation controls establishes original-save interoperability or full asset
factory integration. Structural OXFR framing remains separate (hq-c7md7).

Object snapshot metadata now records the explicit controlling player when one
exists, matching C++ ownership through an actual team instance rather than a
faction ordinal. The optional collector owner was already preserved and remains
authoritative; unowned records retain their existing scalar padding. This fixes
the exported player ID without changing the current wire layout (hq-zmivr).

Alive direct destruction still uses the older callback adapter. Initial killer
credit, structure deletion selectors, the remaining coupling-only timer peels,
and the remaining TLS completion channels need separate contracts. The bounded
Slow/Jet/Heli delivery migration does not isolate the other diagnostic channels
or prove full match isolation (hq-2ft52, hq-w772n, hq-ilhlj).

Terrain decal opacity now advances once per ordinary host frame; its duplicate
per-object update call is removed. CPP Drawable.cpp:1174–1204 is the reference.
Bare/default-coupled and clamp/clear controls exercise the actual admitted host
object; original client presentation cadence and retail crate spawning remain
separate claims (hq-clgda). These ownership and cadence changes add no Arc,
Mutex, RefCell, unsafe block or new ambient state. No FPS gain is asserted.

## Authored range and locomotor identity (2026-10-04)

Main Weapon stores authored maximum and minimum ranges. The runtime applies
RANGE before deducting one quarter of a pathfinding cell, matching C++
Weapon.cpp:437-462. Pre-reducing the converted definition deducted twice and
multiplied the first deduction by range bonuses. Actual parsed rules and normal
object admission exercise short-range, minimum-range and bonus boundaries;
the native 2.5, 97.5, 7.5 and 197.5 yardsticks remain intact (hq-qh13p).
Direct garrison, transport, drone and base-defense acquisition also derive their
runtime ranges after conversion. Slot-qualified bonus queries select the actual
weapon definition without changing the selected slot; an unnamed secondary does
not inherit primary template extras. Existing active-slot wrapper behavior remains
separate. Parsed A/B rules and normal defense dispatch retain the selected slot
while checking native range boundaries. Existing AI distance multipliers and the
host range-snap movement shortcut remain fidelity work (hq-ojec2).
The range fix retains its field representation. Current world schema 23 rejects
older Rust snapshots whose pre-reduced named values do not establish these new
semantics; original C++ save interoperability remains a separate contract.

Common LocomotorStore resolves the exact case-sensitive admission name to one
canonical definition. Captured numeric keys preserve existing traversal order;
a private admission ordinal distinguishes formerly corrupt cross-thread key
collisions. Overrides retain the first slot. Existing name-key allocation side
effects and name-based LocomotorSet Xfer remain unchanged. Real cross-thread
catalog tests expose wrong lookup, unrelated overwrite and wrong override in
the old implementation, with numeric-order, case and allocation controls
(hq-qy3pw). The process-wide catalog, thread-local name generator, mutable
template-name surface and GameLogic definition cache still require ownership
consolidation; this is not a shared owned RulesDb or complete match isolation.

Command source checks delimit actual methods and delegation paths rather than
fixed byte prefixes (hq-a7qgj). AI command characterizations assert the immediate
host result before constructing a diagnostic shadow, then separately exercise
writeback (hq-th83c). Camouflage research advances through real fixed logic
frames before checking the upgrade and stealth behavior (hq-85nu7). These
fixture corrections do not add production timing shortcuts or original-C++
executable evidence.

## Owned query state and driving visibility (2026-10-04)

The Pathfinder directly owns its ObjectId request ring. Admission requires its
mutable borrow; UnitAI releases the existing outer Pathfinder guard before
clearing the due timer. Queue slots, FIFO admission, deduplication, capacity,
reset, CRC and version-only Xfer are preserved. The older callback head-advance
ordering difference remains separately tracked under hq-pjy2v (hq-a7lv9).

AutoHeal directly owns its lazy upgrade-mask cache. Eligibility queries receive
the same mutable module borrow used for application. Resolution still occurs on
first query, then retains the pair. An interrupted resolver retains the old
caught-unwind zero-mask outcome without another lock. Execution, wake, particle,
CRC and Xfer state are unchanged; shared definitions and catalog lookup remain
at their existing boundaries (hq-kuvjt).

Live ghost visibility reads the driving GameLogic partition grid through explicit
borrows. It no longer acquires the global partition manager or tries to rediscover
an already-held GameLogic. Query-time seen history and visibility equations are
retained. Orphan routing, player relationships, renderer capture, cache invalidation
and the history atomics still need their own ownership work (hq-urpaf, hq-px0a8).

W3D definition-cache CRC borrows fields rather than cloning the whole definition.
Transfer call boundaries and cache order are retained; owned Save/Load remains
unchanged. The sorted-key allocation remains, and the unsafe shared factory Xfer
boundary is still unresolved. CPU codec controls do not establish shared runtime
cache restoration or a frame-rate gain (hq-14d7v, hq-x1j4u.1.47).

## Definition and runtime snapshot boundary (2026-10-04)

`BaseModuleData` and `ActiveBodyModuleData` contain authored definitions. Their
snapshot hooks are empty, following `Module.h:102-104` and the actual
BehaviorModuleData → BodyModuleData → ActiveBodyModuleData inheritance chain.
Runtime `Module` and `ActiveBody` keep their own version headers and health,
subdual damage, armor flags and particle state. The removed definition payload
was specific to earlier Rust implementations; those extra bytes are not an
original C++ save contract. No factory chunk is added to ordinary saves.

Empty definition snapshots are not a blanket rule for all module data.
`W3DModelDrawModuleData` snapshots mutable validation and bone/weapon caches.
The factory retains an ordered list of shared module-data handles; migrated
template and module readers borrow the same definition through read guards, and
transfer obtains an exclusive write guard for each entry. Session forks remap
the definitions while preserving aliases within each session. Admission stages
changes and publishes only modified definitions after successful parsing.
The factory's C++ version and entry order are unchanged. Original-executable
save interoperability and the complete native runtime remain unverified.

Installed object modules still retain the proxy and interface handles required
by their existing scheduler and callback lifetimes. Installation borrows the
module list and authored update indices rather than constructing extra Arc
snapshots; creation callbacks keep their separate snapshot after releasing the
Object write guard. Cached armor reads borrow the actual owned Armor, while
dirty resolution returns a temporary owned value. These changes remove
temporary allocations and refcounts; they do not remove the outer Object/module
locks or establish a frame-rate gain (hq-y3mna, hq-s2dbc).

## Ordinary owned-match AI execution (2026-10-03)

The default Main driver now has one explicit `update_match_ai` phase. It drains
that match's queued movement requests after object updates and before its owned
AI players, following `AI.cpp:332-343` and `GameLogic.cpp:3699-3743`. Ordinary
updates no longer use compatibility registry contents to decide whether to tick
ambient AI or the independent integration manager. A frozen step does not reissue
or drain movement requests. Initial sleepy-module wake remains frame 1, matching
C++ registration; scheduling compares the actual frame instead of clamping both
initial frames to 1. The player map is borrowed through the synchronous AI pass without constructing
a replacement manager and TeamFactory each frame. Numeric slot order is retained
in a BTreeMap, eliminating per-frame player sorting from updates and saves.

`GrantStealthBehavior` retains its own initial wake until installation rather
than rescheduling already-installed modules with the same class name. The
constructor regression covers distinct tags and a same-ID peer world. Other
class-name wake callbacks still require exact installed-module identity.

Skirmish setup initializes the driving EngineStores definitions and leaves an
independent compatibility AI manager intact. Path repulsion and wall fallback
height read the driving match's rules; wall geometry retains priority. These
catalogs remain behind their existing store locks. Canonical Unit scheduling,
PlayerList synchronization, shadow authority switches, RNG publication and
ambient helpers elsewhere remain separate migration work (hq-ox5hg). This is
consolidation of the production driver, not proof that the complete port has one
state representation. Owned player callbacks and their peer-target enumeration
follow ascending player index, matching C++ PlayerList. Two worlds built in opposite insertion
orders exercise real repair requests, queued commands and command application;
scheduling adds no RNG draws (hq-9crv1).

The owned Chinook flight state machine observes its Object's locomotor pose and
publishes explicit takeoff/landing goals or movement paths. Its synthetic motion
integrator and second pose write are removed. Existing canonical pure flight
predicates are reused; no additional runtime representation is introduced. Idle
contain policy requires an idle flight state rather than just an empty path,
following `ChinookAIUpdate.cpp:1069-1091`. Actual authored command/full-frame
regressions exercise movement ownership, two same-ID worlds, pending evacuation,
and vertical takeoff/landing. Evacuation emits a value-only request; the game
removes actual passengers through the existing contain domain before committing
takeoff. This preserves immediate removeAllContained(FALSE), rather than normal
exit delay/stealth exposure policy. The regression separately checks approach to
the requested destination, C++-permitted landing adjustment, and same-frame
removal of two actual passengers despite an ordinary exit-busy timer.

Helipad takeoff/landing similarly observes movement and issues the current leg's
explicit goal before its inclusive squared-distance-nine check, matching
JetAIUpdate.cpp:1030-1084. The disabled C++ interpolation and terminal helipad
pose snap are not executed. Actual authored full-frame fixtures cover movement,
interleaved same-ID owners, terminal arrival and airborne targeting.

Locomotor appearance maintenance is separated from altitude application. The
live driver applies altitude once, preserves explicit vertical goals, and keeps
idle Wings circling horizontal (Locomotor.cpp:2420-2524). Host fields and
serialization layout are unchanged;
full original-base Xfer/CRC and canonical scheduler integration remain separate
contracts (hq-a73v8, hq-zclf8, hq-ox5hg).

These source contracts and Rust scenarios do not establish original-executable
trace agreement, complete retail playthrough coverage, or measured speed gains.
The broader Main movement/AI suites retain baseline failures independently
verified against 8373090ca and tracked in hq-ecex1. Remaining team selection,
strategic definitions and mission-script callbacks still need explicit owners
(hq-tctn5, hq-uxmwy, hq-4p04q); aircraft-goal compatibility publication and
canonical layer/RIDER8 behavior remain separate migration contracts.

## Driving upgrade rules and canonical physics access (2026-10-03)

Main upgrade operations select definitions through the driving `GameLogic`:
command cost/time and type gates, AI producer gates and queues, upgrade grants,
completion sound selection, restored research duration and completed-name
persistence. Player queue/completion transitions receive the authored
`UpgradeType` explicitly. Immutable template sharing remains intentional.
AI research now uses authored cost/time instead of the retail fallback when a
world definition exists, including an authored zero cost in automatic research.
Queue order, payment/refund rules and logic-frame conversion remain at their
existing execution sites. Command zero-cost fallback, zero-time handling and
fractional frame truncation remain hq-ax77l. The rules lookup still
borrows the world's locked catalog; this is an explicit-dependency migration,
not removal of the five EngineStores store locks or its active publication.
Legacy PlayerList/AcademyStats/score synchronization remains ambient.
See hq-4wlqk and hq-lfke6.

BodyModule, ActiveBody, StructureBody and UndeadBody directly own four private
configuration values which never exported shared handles. Actual body module
identity, mutable state and Xfer routing are unchanged (hq-0lkyu). Delivering
skipped damage callbacks requires more than passing sibling handles: AutoHeal
wake scheduling and Bridge/BridgeTower owner/body propagation can re-enter
locked state. The rejected callback prototype was removed. The explicit
scheduler/callback prerequisites remain hq-9e2jo and hq-zi4dr.

Physics preserves its exact construction owner, rather than rediscovering it
through a reused numeric ObjectId. The existing weak relationship prevents a
strong owner/module cycle; it is not the final world-borrowing architecture.
The canonical physics state remains inside PhysicsBehaviorUpdate. Object now
owns an interface descriptor whose lease borrows that same installed module.
This deletes the separate PhysicsModuleView allocation and outer Arc/mutex,
including its 42-method forwarding implementation. Consumers acquire the actual
module state directly; they release it before AI/owner/sibling re-entry. Original
independently shared Railroad and injected test physics retain their real storage
through an explicit variant. No copied physics state is introduced (hq-ehln2).
Module containers, scheduler handles and callback contexts remain shared; the
factory and cross-object ambient services remain hq-lc33w. Scheduler ownership
is the next prerequisite (hq-ve7qn): retain one instance-qualified registration
through wake, execution and destruction, and preserve C++ immediate rebalancing
and destroy-before-next-callback visibility. Changing only a Weak pointer would
leave the same global scheduler discovery and shared module ownership.

Main snapshots now preserve the mapped PhysicsBehavior continuation in the
object lifecycle payload; movement velocity and geometry retain their existing
owners. OXFR no longer owns a duplicate stun value. Validation happens before
restoring module state. The source contract is PhysicsUpdate.cpp:1812–1883;
world collision, bounce and callback-order regressions cover continuation.
Motive force uses the original absolute logic-frame expiry and unsigned
comparison, including while physics integration is skipped. State transitions
and visual sampling borrow the driving frame explicitly; the shadow no longer
owns a duplicate motive value. Rust world snapshot version 45 requires a
validated physics continuation before replacing a live world and rejects
older snapshots. Held ground contact uses zero active vertical impact velocity.

The ray-effect pool rejects a 129th insertion and preserves all live drawables,
matching C++ first-free allocation. Its global store still requires explicit FX
execution and renderer snapshot inputs (hq-1y3ry, hq-pvayo); this parity fix does
not claim ray-store ownership or mutex elimination.

Four existing upgrade fixtures now provide their own authored rules and exercise
899 pending logic ticks followed by completion at tick 900, instead of treating
one 30-second wall-time submission as 900 updates (hq-hv41j). No simulation timing
policy changed. The capture scenario also exposed an actual locomotor regression:
clearing the approach path retained its locomotor goal, causing the next tick to
cancel unpacking as movement. Capture unpack/preparation now clear that goal,
matching C++ startFacing/startPreparation aiIdle transitions; deliberate movement
still cancels capture (hq-7y9v4). The ray-capacity regression fails against the original Rust
production code; the corrected containing ray suite passes all three tests.

These source contracts and Rust scenarios do not establish original-executable
trace agreement, retail playthrough coverage, or measured frame-rate gains.

## Map, particle, UI, image, AI and mission interfaces (2026-10-03)

`generals_map` owns the checked byte reader, TOC and chunk traversal. Main owns
file resolution, decompression and engine-specific records. A live map load
retains one decoded document through terrain, objects and mission initialization;
there is no process-wide last-map Mutex or thread-local decode counter. Separate
loads reread a changed file at the same path. Chunk payloads borrow that document
instead of cloning their bytes. This establishes document ownership, not full
terrain or script-engine instance isolation.

`generals_particles` owns the production GameClient particle schema and pure
motion/emission kernels. RNG is supplied explicitly to kernels. GameClient keeps
its runtime manager, Snapshot adapters and callback services; Main's simplified
particles and the WW3D backend are not substituted for that runtime. Original
update/Xfer gaps remain hq-kvtl7 and hq-lvejf.

`generals_ui` owns the existing shell animation policy and ordered manager. Its
only target dependency is synchronous position/size access. GameClient adapts
its existing windows; layout, focus, gadgets and input remain there. This creates
a replaceable policy boundary without introducing another UI implementation.
Original animation disposal/reverse/rounding differences remain hq-x4p78.

The existing `ww3d-assets::image` module now owns DDS/TGA/DXT CPU decoding and
GPU-independent format/error types. Renderer adapters translate these into wgpu
formats; Main imports CPU decoding directly. Archive resolution, material and
bone identity are unchanged. The overall assets crate still contains GPU-bearing
modules. Cube/volume and malformed-header auditing remains hq-qc385.

`GameLogic::ai::config` separates authored definitions, conversion and Snapshot
from AI orchestration. Explicit authored initialization installs owned rules;
the existing startup adapter still discovers the active INI store. C++ TAiData
defaults correct scan intervals to 15/30 logic frames, defense extra distance to
zero and rebuild delay to ten seconds. CRC follows the original field order and
excludes wall height; authored Xfer remains version-only.

The unused alternate mission and trigger schedulers are retired. The installed
SCB program runs through `generals-sim` for normal and sequential scripts.
Standalone team hooks now evaluate conditions with the receiving interpreter.
The legacy factory still supplies team facts and stages callbacks after unlocking.
Unused ScriptEngine VTune and skate-debug facades no longer maintain duplicate
process-wide state. The live debug commands retain their UI-owned state; this
does not migrate the ambient interpreter or named-object tracker.
Core's explicitly driven script phase reads and clears freeze state on its
borrowed interpreter, including the clear-game escape; the undriven Core path
still uses the ambient interpreter. C++ order: GameLogic.cpp:3598–3616.
A rejected borrowed script phase releases Core's update latch so the next
tick can run; C++ uses `LatchRestore` at GameLogic.cpp:3552.
The unused alternate Rhai interpreter, its always-empty Main owner, unreachable
event converter and unused scripting compatibility re-exports are removed. The
live SCB interpreter is unchanged.

The bounded extraction records are hq-nuwyh, hq-8ur0z, hq-mltxr, hq-8dkja,
hq-9707l and hq-g7bxq. Regression fixtures establish Rust behavior and source
contracts; they do not establish original-executable, retail playthrough or FPS
parity. No authoritative gameplay ownership was moved into presentation.

## Shared FX rules and bounded queue ownership (2026-10-03)

`generals_fx` owns the authored nugget schema, pure parsing and owned catalog.
Common supplies INI conversions and the canonical parsed definitions; both
headless and client loading use that parser. GameClient's catalog contains
compiled backend effects. GameLogic now retains immutable names rather than
Arc-wrapped named references, and consults Common instead of maintaining its own
global name catalog. Exact names and the case-insensitive None sentinel follow
C++ FXList.cpp; client callbacks run after releasing the catalog read guard.
Startup/global runtime adapters remain, including object, audio, particle and
view services. The crate does not establish full FX instance isolation. See
hq-vgz36 and hq-kheus, and FX/README.md for source contracts and executable gates.

The classic Pathfinder now directly owns its residual PathRequest VecDeque.
Enqueue requires the driving mutable Pathfinder, and UnitAI finishes its request
snapshot before taking that borrow. This removes one Mutex and two Arc wrappers
per Pathfinder. The ObjectID ring keeps its Mutex for shared-borrow callback
admission, without an unnecessary Arc. Original ring callback timing, outer AI
ownership and ambient lookup remain hq-1tq1l dependencies. See hq-0jjac for
same-ID owner isolation, reset, deduplication/capacity and version-only Xfer tests.

Partition range queries use C++ calcMinRadius's minimum cell-footprint distance,
including adjacent cells at radius zero. Threat/cash accumulation continues to
use its distinct DiscreteCircle rasterizer and original integer truncation.
Owned partition records no longer require an unrelated global registry to be
nonempty for unfiltered queries. Filter-specific registry access and custom
origin/cell-size generalization remain separate dependencies (hq-ng6yv).

## Classic Object views and pathfinding stores (2026-10-02)

The classic Object's ordered behavior list owns helper/template descriptors.
These views contain immutable metadata, and borrowed interface access requires
an explicit mutable handle. Helpers allocate no shared wrapper. A template view
retains the existing authoritative `ModuleEntry`; detached callback snapshots
keep that same entry alive after the Object borrow ends. They do not copy module
state, resolve a reused ObjectId, or expose additional interfaces. Shared test
behavior injection remains gated by test/internal configuration. Its actual
mutex keeps its original busy/poison policy. See hq-kttbn.

This removes one wrapper Arc and mutex per helper or template module. The
authoritative module, body/interface aliases, and scheduler registrations still
have shared ownership. Immutable receiver queries may clone an entry handle to
borrow its view; metadata name matching and compatible mutable loops avoid
those clones. Removing the remaining module locks requires explicit owner and
sibling access during immediate callbacks. Damage callback owner rediscovery
and lifetime/deletion scheduler cycles are tracked in hq-zi4dr and hq-ve7qn.

The classic `Pathfinder.inner` now directly owns its A* core, goal grid, path
cache, zones, unit goal/position maps, and wall cells. Mutating operations require
the driving pathfinder's mutable borrow. Search guards end before installing a
path or invoking a fallback that accesses that pathfinder again. This removes
seven allocated Arc/mutex pairs and 125 production field acquisition sites;
the ObjectID ring lock, outer AI ownership, and ambient registry
access remain separate dependencies. The cumulative counter and residual request
queue are now owned scalars/storage. See hq-e5hpo and hq-1tq1l. Queue scheduling
and version-only Xfer are unchanged by this storage migration.

Main destination adjustment borrows the receiving world's live goal objects
and directional team/player relationships for each query. A restored session
reconstructs its own reservations and relationship context. Classic fallback
entrypoints without object observations still resolve through the registry;
this change does not establish full pathfinder isolation.

These are classic GameLogic changes. The default Main host already has owned
Object storage and a separate pathfinder. This work establishes neither full
classic world isolation nor a measured Main frame-rate gain.

## Ownership review boundary (2026-10-02)

The primary branch already owns `Object` experience trackers, partition data,
and radar records. Experience mutation belongs to the borrowed `Object`: it
reads trainability and thresholds from its own template, updates its tracker,
and fires the owner's promotion effects. A sink transfer enters the sink's
Object operation and uses that Object's template. It must not rediscover a
write-locked owner to decide whether XP is accepted. Source and sink scalars
retain the C++ order, including unconditional source scaling when forwarding.
Promotion audio receives the borrowed owner's player index at submission,
without re-locking that Object. Its queued event retains its object identity
and dynamic position resolution; filename/RNG, locality, limits, and queue
ordering stay in the existing audio pipeline. The chained-sink regression
reproduced the old audio self-read deadlock (hq-juitw).
Explicit level setting and crate level gains also use the owner's thresholds;
the degraded tracker table is not an authored-game default. Xfer fields and
ordering remain unchanged.

Review of parallel branch `3fcbc7394` rejected its registry checkout as a
production ownership boundary. Its read callbacks remove the Object from the
ID map, hiding it from nested lookup and iteration. Unconditional reinsertion
also resurrects an Object unregistered or cleared by a callback, and can
replace a newly registered same-ID Object with the old value. A source probe
reproduces all four outcomes; C++ `GameLogic::findObjectByID` keeps the live
Object in its vector during ordinary access. These are integration blockers
tracked in hq-7ax3s. Compilation cannot establish these lifecycle contracts.
That branch also retains locked experience and partition fields; merging it
wholesale would not simply advance the primary ownership model.

The next structural boundary is explicit match access, not a process-global
checkout façade. A driving match owns objects and mutable AI/shroud/module
state; operations receive its relevant borrows and resolve relationships by
IDs. Module interfaces must address one owned module instance, with the C++
execution order and immediate effects preserved. Immutable authored definitions
may be shared after loading. A parser's mutable loading state and a match's
mutable runtime state need distinct owners. Remove active-slot/TLS discovery
as callers acquire explicit contexts; replacing its locks with RefCell would
retain the hidden dependency.

Partition seen history still uses atomics because Object has shared outer
handles. The status array was write-only and has been removed: this deletes
16 AtomicU8 cells per PartitionData and the status stores without changing
query results or serialized fields. Footprint queries now borrow registered
COIs instead of copying them, and acquire the primary partition guard once.
A private synchronous adapter attempts the live fallback at most once for
missing cells; known primary cells remain authoritative, even when shrouded.
Its enum distinguishes unqueried, unavailable, and borrowed fallback state.
No player/object callbacks or caller-supplied iterators run under these guards.
The pure grid count operation takes an explicit borrow and keeps no cache.
The native host uses the same batched adapter in its object-visibility pass.

These changes preserve the existing two-grid selection, reset gate, cell mix,
and per-player seen-history rules; they do not consolidate partition authority.
The query still recomputes on every call, whereas C++ caches until partition
invalidation. Restoring that optimization requires wiring invalidation and
previous/ghost state, not just adding a cached return. See hq-px0a8 for the
remaining partition contract, hq-5ayhx for footprint-query evidence, and
hq-bt4ex for bounded XP evidence. The manual footprint comparison exercises
actual adapters, but is not a whole-game or frame-rate benchmark.

The script-hook queue consolidation now initializes only its canonical
notification/completion owners. Old per-queue constructor fields and two stale
queue accesses have been removed, and completion tests use the existing owned
maps under their guard. This finishes the already-selected consolidation;
it does not establish a cross-thread need for its remaining hook locks.
See hq-0qygm. Queued safe flee paths also preserve the C++ early-return
locomotor goal after installation (AIUpdate.cpp:379-403); the failing
safe-queue assertion is unchanged and now passes (hq-nluyy). Broader checks
exposed separate body/module Xfer, authored end-screen loading, path-install
mode/fixture, and full-host WASM callback-boundary gaps. They remain tracked,
and neither the full host test suite nor the full WASM host is claimed green.
No whole-match isolation, retail playthrough, C++ executable differential,
or frame-rate improvement is inferred from this review.

## Production ownership as of 2026-09-30

The default Main host owns its objects and player runtime. The eleven authority
switches in `Code/Main/src/game_logic/game_logic/gameworld_authority.rs` default
to false. Enabling them is an experimental ownership change, not a completed
migration. The shadow still receives host events and maintains copied state;
its coupling and remaining writeback paths are migration dependencies.

```
OS input → normalized commands → Main GameLogic (30 Hz host simulation)
  → host event logs → scoped GameWorldShadow integration
  → completed PresentationFrame → GameClient / audio / renderer
```

At that point the renderer consumed completed presentation data. The scoped
shadow callback borrowed the owner exclusively, restored the previous scope on
return or unwind, and rejected reentrant ambient borrows. A Miri harness
exercised the lifetime and aliasing rules of that callback.

Player special-power timers and base/crate collision bookkeeping are owned
runtime values, with explicit mutable access. Shared module interface wrappers
and engine stores remain separate migration boundaries. GPU upload structures
use compiler-checked Pod/Zeroable derives; this removes handwritten layout
assertions without changing their C representations.

The current reduction batches remove 47 synchronization fields and 40
mutable-state/configuration `Arc` allocations across the migrated constructors:
guard records (13 mutex fields to 3), player timers, collision bookkeeping,
minefields, ten sabotage/conversion definitions, flight-deck state, three Object
ctor helpers, the AI crate marker, economy event history, and armor/max-health
upgrade state, warehouse heal clocks, the private death-weapon definition,
fallback AI controllers, and two immutable upgrade identity records.
The selected parallel-worktree changes additionally own six Object helpers
(weapon status, status/subdual damage, temporary weapon bonus, firing tracker,
and held state), the renderer's texture-view and warning caches, and immutable
audio-environment definitions. Localization and validation retain their shared
manager boundaries and existing locks, but no longer allocate ten private
`Arc` wrappers. The offline metadata store drops a write-only cache: its reads
already come from disk. No global or thread-local replacement was introduced.
These are constructor/field counts, not process-wide live lock
counts or a measured frame-rate result. Outer shared interfaces remain.
Frame FX pose publication now acquires one map write lock rather than one per
object plus a retain lock, and reuses the map allocation. Its global ownership
remains a migration dependency. Physics presentation samples its enable option
lazily once per frozen frame rather than reading global data per object.
Warehouse clocks belong to `GameLogic`; its script values use an instance-owned
hook queue with synchronization at the shared callback boundary. Fresh admission
clears reused-ID clocks; temporary removal/reinsertion keeps the same identity.
The inactive FireWeapon duplicate and its source-only diagnostic machinery were
retired. Its deletion is excluded from production allocation savings.
The fallback AI controller belongs to its bridge; it is a Rust fallback rather
than evidence of C++ AIUpdate equivalence. Passenger-fire and status-bit upgrade
identity records retain immutable `Arc`/`Weak` sharing without an inner mutex;
their global registries remain a separate migration dependency.

Object creation, movement notification, and pathfinder destruction cleanup use
already-borrowed object facts instead of reading the same write-locked object.
Destruction unregisters updates and queues trigger-area changes through the
driving GameLogic borrow at the original synchronous phases. Standalone ambient
adapters and other callback/global dependencies still require migration.
Status damage and temporary bonus initiation also use the borrowed Object;
looking up that same write-locked Object through the registry could deadlock.
Helper update order and Object Xfer tag order stay unchanged. Same-ID object
isolation and existing-format roundtrips do not prove whole-world isolation or
original-save compatibility. Only bounded changes from the parallel branch
were selected; GUI callback reentrancy and shared light/animation identity
remain unverified in that branch.

Handwritten unsafe assertions decreased by 34: 26 GPU Pod/Zeroable assertions
became checked derives, and eight redundant Send/Sync assertions became
structural compiler bounds. GPU/FFI boundaries and mutable-global discovery
remain independently tracked. Five containment slice caches also lost 23 unsafe
constructs (five Sync assertions and eighteen unchecked accesses). Their old
safe query API could invalidate a retained slice; Miri reproduces that UAF.
Containment now returns `Cow<[ObjectID]>`: ordinary owned lists borrow without
allocation, while shared trackers and handles return fresh ordered snapshots.
The exact production handle method passes Miri with retained views under both
aliasing models; that audit does not verify the whole gameplay subsystem.
FlightDeck custom-field roundtrips preserve the
current Rust format; the missing original AIUpdate base payload is hq-hfbvn,
so original-save compatibility is not verified.

The table below records the defaults at this stage of the migration. See
[Runtime interfaces and original-game comparisons](#runtime-interfaces-and-original-game-comparisons)
for the current native frame publisher.

## Host object access idiom (Wave 955–961)

Main `GameLogic` object map access:

| API | Role |
|-----|------|
| `host_object` / `host_objects` | **ID roster / view** — `self.objects.get`; HP/pose/target use `host_authoritative_*` when coupled |
| `host_object_mut` | Overlays GameWorld HP/pose/target, marks dirty, returns HashMap mut |
| `commit_dirty_host_objects_to_gameworld` | End-of-tick write-through (`WorldMutation`) |
| `get_object` / `get_objects` / `find_object` | **Legacy aliases** only (thin wrappers) |
| `PresentationFrame` | **Only** client/render/input dual-read surface |

Production rule: no `.get_object(` / `.find_object(` call sites in Main outside alias definitions.
Wave 961 residual pack locks this seal. `playable_claim` stays false until retail WND/GPU match honesty.


| Concern | Production default | Switch |
|---------|-------------------|--------|
| Dual `gamelogic` crate tick | **removed** (`AuthorityOnly` only) | — |
| Shadow session | **on** | opt out `GENERALS_GAMEWORLD_SHADOW=0` |
| Entity live modules | **off** (opt-in attach at spawn; `on_delete` before deferred remove) | opt in `GENERALS_GAMEWORLD_ENTITY_MODULES=1` |
| HP last-writer (damage auth) | **off** — host `GameLogic` is the sole HP writer (C++ one store) | opt in `GameLogic::set_damage_authority(true)` |
| Movement integrate (path follow) | **off** — host `update_movement` always integrates | opt in `GameLogic::set_movement_authority(true)` |
| Construction percent | **off** — host accumulates percent (rebuild holes set host percent immediately) | opt in `GameLogic::set_construction_authority(true)` |
| Cash last-writer (economy auth) | **off** — host mutates supplies immediately | opt in `GameLogic::set_economy_authority(true)` |
| Attack target channel (shadow↔host) | **off** (`ai_attack` context field; writeback hard-returns 0 by default) | opt in `GameLogic::set_ai_attack_authority(true)` |
| Move destination channel (shadow↔host) | **off** (`movement` context field) | opt in `GameLogic::set_movement_authority(true)` |
| `engine_object_id` bridge | **off** unless dual/bridge env | `GENERALS_BRIDGE_ENGINE_OBJECTS` |
| Draw path `&GameLogic` | **removed** — `RenderPipeline::execute` / selection / terrain helpers are presentation-only | — |
| Full `GameClient::update()` | Main still prefers presentation shell; host-safe if empty registry | shell polls input+audio |

Authority channels are per-`GameLogic` context fields (`gameworld_authority.rs`, hq-e84zk):
every channel — damage / economy / movement / ai_attack / projectile / ai_decision /
fire_spawn / construction / special_power / production / weapon — defaults **off**
(host sole writer, C++ parity). The retired `GENERALS_GAMEWORLD_*_AUTHORITY` env
flags no longer exist. The wave-numbered phase notes below describe earlier
experiments.

- Target end state: `gamelogic::GameWorld` sole host; Main = composition root only.
- Deferred-destroy bridge: GameWorld `Destroy` marks same-frame (`destroyed` + `destroyed_at_frame`, still findable by id) and `process_destroy_list` removes at host process; shadow probe adds pose/attack/move/weapon/contain/destroy-visibility (warning-only). Opt in `GENERALS_GAMEWORLD_DEFERRED_DESTROY=1` (default off).
- Phase 2 weapon slots: GameWorld owns per-slot clip/ammo/reload/last_fire/barrel/lock for primary/secondary/tertiary/mine-clear (`SetWeaponSlot`; tertiary never aliases primary). Host is last-writer reader via writeback. Entity keeps primary residual only (entities/mod.rs not widened). Fail-closed if host has no slot source. Opt in `GameLogic::set_weapon_authority(true)` (default off). Probe `weapon_match` covers all slots (warning-only).
- Phase 3 movement: `GameWorld::step_movement` is the pose integrator only while movement authority is live (`GameLogic::set_movement_authority(true)`, default off; host `update_movement` skips integrate when `gameworld_movement_authority_live()`). Host writes pose back from GW. Probe `pose_match` epsilon 1e-3.
- Phase 4 factory/construction: GameWorld sole-ticks queue `construction_frames` once per logic update (`ProductionUpdate.cpp:687`) and door phase (`updateDoors` at `:513`) under `GameLogic::set_production_authority(true)`; construction percent under `GameLogic::set_construction_authority(true)`. Both default off. Host writeback is last-writer reader. Probe `production_match` is warning-only (head frames + door phase). Host still allocates ObjectId / completes spawns.
- Phase 5 contain: occupant roster lives in `world/contain_roster.rs` (Entity host-id residual unchanged; `entities/mod.rs` not edited). `ContainEnter`/`ContainExit` are mutations. `process_destroy_list` ejects occupants before remove. Probe `contain_match` includes roster equality (warning-only).
- Phase 6 commands: while shadow is coupled, `ingest_command_queue_view` writes `SetAttackTarget`/`SetMoveTarget`/`PushAiDecision` from the host `command_queue` without popping it (queue remains a view). Host `process_commands` still runs C++ side effects. A queued attack lands in GW the same tick.
- Current honesty: Main still owns mid-frame AI *execution* (fire-intent residual last-writes via SetFireIntent when GENERALS_GAMEWORLD_AI_ATTACK_AUTHORITY on (default; fire_at defers host last_fire_* until writeback); weapon fire-spawn via GENERALS_GAMEWORLD_FIRE_SPAWN_AUTHORITY (default on); fire decision still host-side (residual auto-fire now emits host_ai_decision_log AttackTarget/SetAIState under AI_DECISION_AUTHORITY for GameWorld last-write channel; host still chooses residual targets via pure host_residual_acquire query (combat: base defense/sentry/hellfire/garrison/transport/strategy-center-bombardment+mood/gattling-impact/point-defense-intercept/continue-attack/repulsor/mine-clearer/money-crate-picker/return-to-base-rearm/supply-center/click-select/patriot-assist/command-executor-garrison-airfield-supply-mine/ai-nearest-enemy/supply-source/dozer-boot/spectre-gattling/command-integration-mouse-pick/dozer-presentation/unit-control-presentation-pick/engine-boot-mouse-pick/ai-factory-pick; service: heal/repair/resume-construction/dozer-bored/battle-drone-master/harvest-supply; ground-attack-impact; pilot: find-vehicle recrew); Main presentation-first dual-scans label live get_objects paths as Boot residual only (or Fail-open live residual); named-object lookup/transfer/attack-priority sync prefer host ObjectId when engine_object bridge off (default); command_move/attack host path does not require engine_object_id (bridge residual only); residual→decision→GameWorld writeback sets host attack target under AI_ATTACK_AUTHORITY); residual auto-fire (incl. strategy-center AoE + patriot assist) queues fire-spawn channel with live damage under FIRE_SPAWN_AUTHORITY; hitscan take_damage_from keeps same-frame residual HP and records residual-hitscan pairs so shadow zeroes spawn damage (no dual-tick double-dip); ballistic projectile-owned residual HP deferred until dual-tick tests drive shadow resolve; residual auto-fire stamps weapons via consume_ammo_on_fire (clip/ammo parity with fire_at); residual auto-fire records host_attack_log for Presentation AttackTargeted/WeaponFire; outpost/crawler payload + freefall eject log move/ground under MOVEMENT_AUTHORITY; create_object/UC spawn + capture-kick + paradrop elevate log move under MOVEMENT_AUTHORITY; residual auto-fire + fire_at pre-attack log fire-intent/SetAIState under attack/decision authority; residual auto-fire damage uses take_damage_from(source) for BodyModule last_damage_source + damage log; combat target clears (private_stop, guard-lost, capture/eject, mood clear) use StopAttack decision channel; angry-mob/PDL/DoT-zone residual damage source-attributed + PDL fire-intent/attack log; explosion/detonation/sneak/overcharge residual damage source-attributed; production-cancel refund + AI starting-cash top-up use economy authority pending delta; sell/rebuild construction percent progress logs under CONSTRUCTION_AUTHORITY; heal-crate/armor/battle-plan/drone-repair absolute HP via heal channel under DAMAGE_AUTHORITY; crash/chute lethal HP + rebuild start HP honor damage authority; command_attack range-snap + RTB/takeoff pad snaps suppressed under MOVEMENT_AUTHORITY; RenderPipeline::execute packs presentation laser/projectile/order-line CPU segments; + floating-text/world-anim/particle-system CPU layouts; presentation audio dispatches direct to AudioManager (no GameLogic dual-write; no dual engine SFX; presentation shell drains client audio queue; GameClient mouse+keyboard device inject from Main OS events into shared THE_MOUSE/THE_KEYBOARD (presentation shell ticks update_input on shared handles; Main still owns commands); SELECT_HERO + combat/moving/attacking/guard/patrol/gather/stealth/veteran + harvester/transport/docked/repair/construct/idle-military + cycle damaged/busy/ready + stop-all filter-select hotkeys prefer presentation ids; snap_camera_to_local_units prefers presentation poses; runtime-host select_local_unit/attack_nearest_enemy/guard empty-pick prefer presentation mobiles/combat; sell_selected empty targets prefer presentation sellable structures; queue_upgrade/construct empty producer-builder picks prefer presentation; scatter/formation/return_to_supply/set_rally/overcharge/cancel_queue/select_similar/attackmove empty picks prefer presentation; force_attack_object enemy + attack_nearest enemy prefer presentation; construct dozer-spawn/loc CC + train unfinished-barracks discovery prefer presentation; train producer prefers force-completed + presentation barracks; cycle idle/busy workers + unfinished construction + resume construction prefer presentation; runtime_host_status_snapshot mobile/UC/sample prefer presentation; play_sound_effect UI SFX also direct when frame installed); EVA counters freeze on PresentationFrame (HUD sync prefers snapshot); suicide/consume destroy residuals log lethal HP under DAMAGE_AUTHORITY; parachute freefall residual logs ground height + landing move dest under MOVEMENT_AUTHORITY (host pose stays freefall residual); map-ground/support-container/building-rubble eject logs ground-height + move dest under MOVEMENT_AUTHORITY; AI decision *apply* via GENERALS_GAMEWORLD_AI_DECISION_AUTHORITY (default on; includes mood auto-acquire, support-state guard engage, faction AI launch_attack, and AI residual stop_attack; apply_ai_command is log-only for Attack/SetState when authority on; continue-attack-after-kill logs next target; assign_unit_attack_path logs Attack/Attacking while path stays host; path_approach_with_state logs SetAIState; assign_unit_path/move_object_with_pathfinding log Moving/state while path stays host; private_idle + support Idle clears log StopAttack/Idle; RTB Docked, min-range backup, waypoints, attack-enter, crate pickup, selling-container Idle gate SetAIState; dozer/construction/rebuild/destroy-list AI state gated (non-combat targets stay host); capture/eject/hijacker Docked + strategy-center hold/clear + combat approach/ground state gated; bunker/kill-garrisoned/freefall/parachute-land/hive Idle; angry-mobs Attacking; mine clear Moving/Idle; sell/cancel-dozer Idle; resume Constructing; payload Docked; player command_attack/stop state gated; dozer/construction/rebuild/destroy-list AI state gated (non-combat targets stay host); troop-crawler assault + missile-defender laser engage log AttackTarget; attack_state_enter/privateAttackObject log engagement; transfer_attack logs retarget; update_combat aim/pitch/pre-attack skips host target mutate when authority on; private_face_object logs AttackTarget; residual defense/drone/patriot/nested-SM fire gates engagement; AttackStateMachine tick + strategy mood + camo-netting order gate engagement); projectile flight residual mirrors via SetProjectileFlight; AICommand order buffer via PushAiDecision; projectile flight integrate via GENERALS_GAMEWORLD_PROJECTILE_AUTHORITY); damage/heal/XP/construction-HP authority defers host HP/XP mutate to GameWorld writeback; economy authority uses pending_supply_delta (spend/add/credit/income/bounty/refund) then absolute writeback; path integrate defaults to GameWorld movement authority (GENERALS_GAMEWORLD_MOVEMENT_AUTHORITY); construction percent defaults to GameWorld construction authority (GENERALS_GAMEWORLD_CONSTRUCTION_AUTHORITY); special-power timers log each tick_timers for SetSpecialPower mirror; production queue progress logs each factory tick for SetProductionQueue; weapon last_fire_time residual on SetWeaponStats; factory exit_delay_remaining on SetExitDelay; body_damage_state on SetBodyDamage; weapon clip_size/clip_reload_time on SetWeaponStats; front/back_crushed on SetCrushVision; waiting_for_path on SetMovement; death_type on SetDeathType; object radar_extend on SetRadarExtend; locomotor/path flags on SetMovement; shock_stun residual on SetShockStun; blocked-path residual on SetMovement; sole-healing benefactor on SetSoleHealing; AI mood/idle on SetAiMood; guard_radius on SetGuard; production door on SetProductionDoor; rebuild hole identity; physics/motive on SetPhysicsMotive; bounce/land on SetBounceLand; extended turret residual on SetTurret; extended physics friction/overlap; stealth delay/camo pulse on SetStealthDelay; combat pre-attack/AttackStateMachine on SetCombatAttack; locomotor/path-approach on SetLocomotor; AI request/retaliate/crate on SetAiRequest; hijacker/hive-respawn on SetHijacker; weapon leech-range on SetWeaponStats; physics_turning on SetLocomotor; GameWorld is last-writer for HP/max_health/experience/weapon_bonus/frenzy_until/battle_plan_sight/active_weapon_slot/entity_power/turret/target_location/detector/continuous_fire/guard/ai_attitude/weapon_set/overcharge/contain_capacity/hive_slaves/stealth_flags/overlord_addon/command_set/disguise/vision_camo/weapon_stats/movement/selection_radius/model_condition/demo_mine_cheer/crush_vision/combat_status/building_type/identity/ground_height/model_mesh/fow/kind_of_bits/cash/power/radar/shared-SP-cooldowns/alive/bounty/rank/pose/targets/production/construction/status (stealth/disable/emp/jam/mask/disguise/move/attack/select) via writeback + SetCombatStatus mutations (host_status_log selection/attack/move/fire/aim/stealth/detect/emp/jam/hack/unmanned/paralyze/subdue/mask/disguise/no_collisions/private_captured/disguise_transition/faerie/booby/parachute/force_attack/using_ability/deployed/construction/veterancy/production_queue/owner/construction_pct/special_power+cooldown/active_weapon_slot/stored_supplies/ai_state/contain/occupant_count/player_radar/player_progress/player_meta/max_health/experience/weapon_bonus) + presentation overlay.
- Draw/render path is presentation-only (no live `Option<&GameLogic>` dual-read on execute/collect/selection/terrain).

`writeback_construction_to_host` is construction/sell/rebuild only; host `construction_percent` always accumulates (construction authority no longer freezes percent — that stalled map-world barracks completion and multi-frame sell deconstruction). Capture residual applies host Idle immediately while still logging AI_DECISION. Breadth/sell refunds assert via `effective_supplies` under economy authority. Golden map combat materializes `host_damage_log` into host HP/destroy when no shadow writeback session runs.; combat status, AI state, contain, supplies, veterancy, and special-power use dedicated session writebacks.


## Ownership rules

1. **Owned values + borrowing** — objects/players/teams live in the world; phases take `&mut GameWorld` / `&mut GameLogic`.
2. **Stable IDs** — `ObjectId` / `EntityId` / `PlayerId`; resolve only for the duration of an operation.
3. **`Arc<T>`** — immutable shared resources (templates, meshes, audio buffers).
4. **`Arc<Mutex/RwLock>`** — only true thread boundaries (asset load, audio device, capture).
5. **Channels** — async I/O boundaries; not for splitting the logic frame into Tokio tasks.

## Key types in-tree

| Type | Location | Role |
|------|----------|------|
| `GameLogic` (Main) | `Code/Main/src/game_logic` | Temporary match host (owned HashMaps) |
| `PresentationFrame` | `Code/Main/src/presentation_frame.rs` | Immutable client feed after logic step |
| `GameWorld` + `WorldMutation` | `GameLogic/src/world` | Borrow-first crate target API |
| `AuthorityProbe` | `authoritative_world.rs` | Gate checkpoints |
| `SkirmishMatchConfig` | `skirmish_config.rs` | UI → match rules/slots |

## Earlier GameWorld migration plan

1. PresentationFrame consumers (render/HUD) — stop locking live sim during GPU passes. **Host get_objects dual-reads closed (2026-07-21).**
2. Unify IDs across Main and crate.
3. Flip crate `HashMap<ObjectID, Arc<RwLock<Object>>>` → owned store + IDs. **Borrow-first APIs landed (2026-07-21); Arc store remains.**
4. Retire ObjectFactory dual registry / `engine_object_id` bridge. **Host path done** (field + dual-create + dual-read removed; crate OM/factory Arc store remains).
5. Rebind GameClient to Main authority + snapshot only.
6. Promote `gamelogic` as sole authority; Main = event loop.


## Golden / executable honesty (2026-07-14)

| Gate | Honesty |
|------|---------|
| `golden_skirmish_gate` | Map path `playable_claim` requires pure march (`combat_no_teleport_ok`) + retail-ish speed; teleport pull only if `GOLDEN_ALLOW_TELEPORT_PULL=1` |
| `executable_smoke_gate` | Real binary Menu→InGame via `click_skirmish_start` (SkirmishMenu Start button residual) + select/move; **not** full WND widget tree (`playable_claim=false`; `skirmish_start_click_ok` honesty) |
| `shell_smoke_gate` | Headless host skirmish stack; not windowed WND |

## Historical frame phase order with a shadow session

1. `GameLogic::update` (AI, production, movement, combat modules mid-frame)
2. Dual-crate tick (**removed** — `AuthorityOnly` only)
3. Projectiles + pathfinding side systems
4. `process_commands` (player/AI command queue)
5. `GameWorldShadow` session (drain logs → mutations → HP/cash/pose/target writeback)
6. `PresentationFrame::build_from_logic` + shadow overlay
7. Client/HUD consumers of snapshot

Production enqueue and completion are recorded by the receiving session’s production events. Completion creates the actual host Object; observation copies that receiving host roster directly.

## Presentation residual (unit mesh)

When `PresentationFrame` is set, engine passes `game_logic: None` into `RenderPipeline::execute`. `collect_render_items` drives the main unit mesh pass from `unit_render_inputs` only. Minimap base / map roads / runtime heightmap helpers take `Option<&GameLogic>` and prefer `PresentationWorldEnv` (bounds, height samples, road segments) when the frame is set (`debug_last_live_unit_identity_reads == 0`). Live `game_logic.get_objects()` remains only for boot/loading frames without a snapshot. Terrain/prewarm prefer frozen `PresentationWorldEnv` and fall back to live map metadata if absent.

## Historical and opt-in GameWorld last-writer surface

| Concern | Last writer | Host still executes |
|---------|-------------|---------------------|
| HP / destroy | GameWorld mutations + writeback | mid-frame combat apply then log |
| Supplies / power | GameWorld economy mutations | spend/gain then log |
| Attack target | shadow SetAttackTarget + writeback | set_target / AI launch_attack |
| Move destination | shadow SetMoveTarget + writeback | move_to / pathfinding |
| World pose (render) | shadow overlay / SetTransform | path integration mid-frame |
| Veterancy level | GameWorld SetVeterancy + writeback | gain_experience / set_min then log |
| Production enqueue | GameWorld SetProductionQueue + writeback | enqueue_production then log |
| Team / owner | GameWorld TransferOwner + writeback | set_team then host_owner_log |
| Construction % | GameWorld SetConstruction + writeback | dozer build progress then log |
| Special power ready | GameWorld SetSpecialPower + writeback | host ready flag then log |
| Stored supplies | GameWorld SetStoredSupplies + writeback | gather/cargo then log |
| AI state | GameWorld SetAiState + writeback | set_ai_state then log |
| Contain/garrison | GameWorld SetContain + writeback | enter/exit then log |
| Player radar | GameWorld SetPlayerRadar + writeback | add/remove radar then log |
| Player rank/bounty | GameWorld SetPlayerProgress + writeback | skill/bounty then log |
| Player sciences/alive | GameWorld SetPlayerSciences/Alive + writeback | unlock/defeat then log |
| Victory / match-over | shadow probe + runtime-host status | `evaluate_victory_condition` on host |
| AI decisions / path step / projectile integrate | host `GameLogic::update_simulation` | GameWorld shadow last-writer |
| OBJECT_REGISTRY pose/HP reads | disabled unless bridge env | only if `engine_object_id` + bridge on |

## OBJECT_REGISTRY residual

Main `Object` methods (`is_alive`, HP%, pose get/set) and mid-frame skips in `update_movement` / combat consult `gamelogic::OBJECT_REGISTRY` **only** when `engine_object_bridge_enabled() (also gates `GameLogic::reset` factory clear and map-ground registry writes)` (`GENERALS_BRIDGE_ENGINE_OBJECTS` / dual-tick). Default production path is host-owned fields only — no `Arc<RwLock<Object>>` dual-world reads.

The gamelogic crate still stores factory objects behind `Arc<RwLock<_>>` for legacy ObjectFactory compatibility; that surface is not on the default host match path.

## Still Main mid-frame (not sole GameWorld)

Host `GameLogic::update_simulation` now owns path follow, projectile drain/step, combat fire, and AI (`update_ai` + `THE_AI` / skirmish AI manager). Engine no longer mid-frame double-steps path or a dual `CombatSystem`.

Remaining engine residual after host update:
- GameWorld shadow session (last-writer HP/cash/pose/targets/move; production progress sole-tick under PRODUCTION_AUTHORITY (host collects via `host_collect_production_completions` (ready-log gated under sole-tick; Wave 614) then completes/spawns via `host_apply_*_production_completions`; Waves 595/608/613/614))
- Presentation build + client/render orchestration:
  - Post-logic finalize: `host_finalize_presentation_after_logic` (build + audio dispatch + particle mirror + FPS; Wave 589)
  - Seeds: match-start / boot-render / pipeline-env via host presentation seed helpers (Wave 590)
  - Render UI consumer: `host_build_render_ui_state_from_presentation` (pipeline/last freeze → UI/HUD/ControlBar; Wave 591)
  - Render UI overlays: `host_apply_render_ui_presentation_overlays` (radar/script/clock/diag; Wave 592)
  - Render UI finalize: `host_finalize_render_ui_state` (minimap/radar pings/victory/last_ui; Wave 593)
  - Minimap bounds repair: `host_repair_minimap_presentation_bounds` (heightmap stamp + last_presentation align; Wave 594)
  - Camera queue drain: `host_drain_live_camera_request_queues` (single host dual-read surface after presentation apply; Wave 596)
  - GameWorld shadow session: `host_run_gameworld_shadow_after_logic` (session + observe view + couple end; Wave 597)
  - InGame HUD: `host_apply_ingame_hud_from_presentation` (freeze HUD/EVA/ControlBar + boot economy; Wave 598)
  - Match outcome: `host_broadcast_match_outcome_residuals` (defeat/alliance/victory; Wave 599)
  - Post-HUD client: `host_tick_post_presentation_client_residuals` (camera/audio/UI/popup/music; Wave 600)
  - Restart/pause: `host_restart_mission_from_ui` + `host_set_paused` (Wave 601)
  - InGame logic frame: `host_run_ingame_logic_presentation_frame` (tick+dual-tick+shadow+finalize+shell; Wave 602)
  - Shell screen route: `host_route_shell_owned_screen_change` (Wave 602)
  - Paused/endgame client: `host_tick_paused_client_residuals` / `host_tick_endgame_client_residuals` (Wave 603)
  - Boot UI notify: `host_notify_boot_ui_message` (Wave 603)
  - Loading client: `host_tick_loading_client_residuals` (Wave 604)
  - UI SFX: `host_play_sound_effect` (Wave 604)
  - Menu client: `host_tick_menu_client_residuals` (shell tick/commands/camera/menu shell; Wave 605)
  - OS inject: `host_inject_game_client_*` (Wave 606)
  - Presentation UI notify: `host_notify_presentation_ui_message` (Wave 606)
  - Presentation/boot drains: `host_take_presentation_or_boot_*` (Wave 607)
  - UI player/camera probes: `host_local_*` / `host_ui_*` (Wave 607)
  - Production complete apply: `host_apply_*_production_completions` (Wave 608; host still spawns)
  - UI economy/mouse/mode/pitch/seed: `host_ui_local_economy` / `host_presentation_*` / `host_ui_script_default_camera_pitch` / `host_ui_selection_seed_id` (Wave 609)
  - UI selection/science/template + startup finalize: `host_ui_selected_ids` / `host_ui_local_science_purchase_points` / `host_presentation_or_live_has_template` / `host_finalize_startup_map_load` (Wave 610)
  - Start/save/load + stop/camera: `host_start_game_from_ui` / `host_save_game_from_ui` / `host_load_game_from_ui` / `host_quick_save_from_hotkey` / `host_stop_all_friendly_units` / `host_center_camera_on` (Wave 611)
  - Combat/cursor/transition: `host_issue_force_attack_from_left_click` / `host_resume_selected_construction` / `host_resolve_context_cursor_icon` / `host_transition_to_state` (Wave 612)
  - Production complete collect: `host_collect_production_completions` (Wave 613; GW sole-ticks progress, host try_complete+spawn)
  - Production ready log: GW writeback → `host_production_ready_log` → host collect drain (Wave 614; host still spawns)
  - Production unit spawn: `host_spawn_production_unit` (Wave 615; still host ObjectId authority)
  - Production spawn ready log: host ObjectId → `host_production_spawn_ready_log` → door/notify/exit residual (Wave 679; still host ID authority)
  - Eager spawn map: coupled shadow tick installs live shadow; `create_object` maps host ObjectId→entity mid-frame (Wave 680; still host ID alloc)
  - Eager destroy unmap: coupled shadow tick; `process_destroy_list` unmaps host ObjectId mid-frame (Wave 681; host still owns destroy timing)
  - Eager fire-spawn: coupled tick installs logic+shadow; `queue_projectile` materializes CombatSystem mid-frame (Wave 682)
  - Eager move/attack: post-logic drain `host_move_log`/`host_attack_log` → GW targets (Wave 683)
  - Eager damage: post-logic drain `host_damage_log` → GW Damage/Destroy (Wave 684; session handoff, no double-apply)
  - Eager heal: post-logic drain `host_heal_log` → GW SetHealth (Wave 685; session handoff, no double-apply)
  - Eager max-health/XP: post-logic drain `host_max_health_log`/`host_experience_log` → GW (Wave 686; session handoff)
  - Historical Wave 687 introduced AI-state/fire-intent log transport. Current fire-intent observation copies the driving Object’s `last_fire_*` fields and `fire_intent_count` directly; `host_fire_intent_log` is test-only diagnostics, not GameWorld mutation delivery.
  - Eager owner/movement: post-logic drain `host_owner_log`/`host_movement_log` → GW (Wave 688; session handoff)
  - Eager status/veterancy: post-logic drain `host_status_log`/`host_veterancy_log` → GW (Wave 689; session handoff)
  - Eager weapon-bonus/slot: post-logic drain `host_weapon_bonus_log`/`host_weapon_slot_log` → GW (Wave 690; session handoff)
  - Eager weapon-set/entity-power: post-logic drain `host_weapon_set_log`/`host_entity_power_log` → GW (Wave 691; session handoff)
  - Eager turret/guard/rally: post-logic drain `host_turret_log`/`host_guard_log`/`host_rally_log` → GW (Wave 692; session handoff)
  - Eager target-location/detector/continuous-fire: post-logic drain residual logs → GW (Wave 693; session handoff)
  - Eager AI-attitude/overcharge/stealth-flags: post-logic drain residual logs → GW (Wave 694; session handoff)
  - Eager contain-capacity/hive/overlord: post-logic drain residual logs → GW (Wave 695; session handoff)
  - Eager command-set/disguise/vision-camo: post-logic drain residual logs → GW (Wave 696; session handoff)
  - Eager weapon-stats/selection-radius/model-condition: post-logic drain residual logs → GW (Wave 697; session handoff)
  - Eager demo-mine-cheer/formation/crush-vision: post-logic drain residual logs → GW (Wave 698; session handoff)
  - Eager building-type/identity/ground-height: post-logic drain residual logs → GW (Wave 699; session handoff)
  - Eager model-mesh/FOW/kind-of: post-logic drain residual logs → GW (Wave 700; session handoff)
  - Eager faerie-fire/repulsor/disable-timers: post-logic drain residual logs → GW (Wave 701; session handoff)
  - Eager body-damage/death-type/physics-motive: post-logic drain residual logs → GW (Wave 702; session handoff)
  - Eager locomotor/bounce-land: post-logic drain residual logs → GW (Wave 703; session handoff)
  - Eager AI-mood/AI-request/shock-stun: post-logic drain residual logs → GW (Wave 704; session handoff)
  - Eager stealth-delay/sole-healing/radar-extend: post-logic drain residual logs → GW (Wave 705; session handoff)
  - Eager hijacker/rebuild-producer/stored-supplies: post-logic drain residual logs → GW (Wave 706; session handoff)
  - Eager special-power/radar/player-progress: post-logic drain residual logs → GW (Wave 707; session handoff)
  - Eager player-meta/player-cooldown/production-door: post-logic drain residual logs → GW (Wave 708; session handoff)
  - Eager production/construction residual: post-logic drain residual logs → GW (Wave 709; session handoff)
  - Eager combat-attack/projectile residual: post-logic drain residual logs → GW (Wave 710; session handoff)
  - Eager destroy/contain/AI-decision residual: post-logic drain residual logs → GW (Wave 711; session handoff)
  - Eager spawn/move/attack/fire-spawn session handoff: residual early batches → GW (Wave 712; no double-apply)
  - Production ready-log sole complete: empty ready log no longer host-scans production/construction completions (Wave 713)
  - Same-frame production complete after GW ready writeback under sole-tick (Wave 714)
  - Same-frame construction complete after GW ready writeback under sole-tick (Wave 715)
  - Same-frame sell finish after GW sell-ready writeback under sole-tick (Wave 716)
  - Same-frame special-power ready EVA after GW SP writeback under sole-tick (Wave 717)
  - train_unit force-complete barracks is opt-in only (Wave 718; smoke sets force_complete=1)
  - construct free-dozer spawn is opt-in only (Wave 719; smoke sets spawn_dozer=1)
  - formation free buddy-infantry spawn is opt-in only (Wave 720; smoke sets spawn_buddy=1)
  - train/upgrade free min-supplies floor is opt-in only (Wave 721; smoke sets grant_supplies=1)
  - train synthetic GoldenRanger template insert is opt-in only (Wave 722)
  - train Barracks building_data stamp is opt-in only (Wave 723; force_complete implies)
  - train enqueue try_names GoldenRanger fallback is opt-in only (Wave 724)
  - train/construct/upgrade soft template alias fallbacks are opt-in only (Wave 725)
  - auto-select first mobile on empty selection is opt-in only (Wave 726)
  - train/construct/upgrade free default template names are opt-in only (Wave 727)
  - sell auto-target newest structure is opt-in; formation buddy has no free ranger template (Wave 728)
  - train/construct/upgrade auto-pick producer/builder is opt-in only (Wave 729)
  - return_supplies/rally empty-selection auto-pick is opt-in only (Wave 730)
  - guard/attack_move/scatter/overcharge/cancel_queue empty auto-pick is opt-in only (Wave 731)
  - free fallback start CC/dozer seeding is opt-in only (Wave 732)
  - free demo faction base/army spawn is opt-in only (Wave 733)
  - free invent of skirmish starting building when map has no base is opt-in only (Wave 734)
  - production ready-log carries GW spawn pose/rally; sole-tick host applies it (Wave 735; host still allocates ObjectId)
  - production unit spawn is GW entity-first under sole-tick: writeback pre-spawns entity, host binds ObjectId (Wave 736; host still allocates ObjectId)
  - production ObjectId prefers free GW entity raw under sole-tick (Wave 737; collision falls back to host allocate)
  - sole-tick production spawn without GW entity bind is fail-closed (Wave 738; opt-in WITHOUT_GW_BIND)
  - sole-tick production spawn-ready apply does not re-jitter/reposition (Wave 739; GW exit pose authoritative)
  - rebuild-hole worker/reconstruct spawn is GW entity-first under construction sole-tick (Wave 740)
  - construction sole-tick rebuild spawn without GW entity bind is fail-closed (Wave 741; opt-in REBUILD_SPAWN_WITHOUT_GW_BIND)
  - GLA rebuild-hole expose spawn is GW entity-first under construction sole-tick (Wave 742)
  - production sole-tick: host does not dual-tick door residual (Wave 743; GW door writeback owns phase advance)
  - coupled shadow: host does not dual-complete radar-extend tick (Wave 744; writeback + ready-apply own complete)
  - damage authority: LifetimeUpdate kill does not stomp host HP mid-frame (Wave 745; mark-for-destroy owns lethal)
  - damage authority: crush fail-closed does not stomp host HP mid-frame (Wave 746; damage log + flags)
  - damage authority: evacuate-and-exit does not stomp host transport HP (Wave 747; damage log + flags)
  - damage authority: hive structure damage does not mutate host HP mid-frame (Wave 748; damage log owns numeric)
  - damage authority: tensile rubble does not stomp host HP mid-frame (Wave 749; damage log + rubble flags)
  - damage authority: Spectre prior-clear does not stomp host HP mid-frame (Wave 750; damage log + flags)
  - damage authority: booby-trap special destroy does not stomp host HP mid-frame (Wave 751; damage log + flags)
  - damage authority: bulk lethal-finish stamps + `host_lethal_finish_object` helper (Wave 752; ~53 production sites)
  - damage authority: dual-line lethal stamps incl. Aurora stale clear (Wave 753)
  - EjectPilotDie onDie at mark_object death-start (Wave 754; SlowDeath-safe)
  - writeback skips pending host continuous-fire/weapon-bonus/faerie logs (Wave 755)
  - writeback skips pending host shock/disable/repulsor logs under coupled tick (Wave 756)
  - writeback skips pending combat/movement host logs under coupled tick (Wave 757; 12 writebacks)
  - writeback skips pending remaining host logs under coupled tick (Wave 758; ~36 writebacks incl. health/contain/owner)
  - AI attack recheck + production chain honesty: `ATTACK_RECHECK_SECONDS=60` + ready-log→collect→spawn (Wave 616)
  - Construction ready log: GW writeback → `host_construction_ready_log` → host complete gate (Wave 617)
  - Special-power ready log: GW writeback → `host_special_power_ready_log` → host EVA drain (Wave 618)
  - Sell-finish ready log: GW writeback → `host_sell_ready_log` → host finish gate (Wave 619)
  - Rebuild-hole ready log: GW writeback → `host_rebuild_ready_log` → host spawn gate (Wave 620)
  - Destroy-ready log: GW health writeback → `host_destroy_ready_log` → host process_destroy gate (Wave 621)
  - Veterancy-ready log: GW experience writeback → `host_veterancy_ready_log` → host bonus apply (Wave 622)
  - Body-damage ready log: GW writeback → `host_body_damage_ready_log` → host model/FX apply (Wave 623)
  - Radar-extend ready log: GW writeback → `host_radar_extend_ready_log` → host model/counter apply (Wave 625)
  - Construction-complete-clear ready log: GW writeback → `host_construction_complete_clear_ready_log` → host bit clear (Wave 626)
  - Production-door ready log: GW writeback → `host_production_door_ready_log` → host door model apply (Wave 627)
  - Contain ready log: session writeback_contain → `host_contain_ready_log` → host garrison AI residual (Wave 628)
  - Owner ready log: GW writeback → `host_owner_ready_log` → host capture residual (Wave 629)
  - AI-state ready log: GW writeback → `host_ai_state_ready_log` → host combat-status residual (Wave 630)
  - Economy ready log: GW writeback → `host_economy_ready_log` → host presentation bookkeeping (Wave 631)
  - Death-type ready log: GW writeback → `host_death_type_ready_log` → host destroy/pilot bookkeeping (Wave 632)
  - Model-condition ready log: GW writeback → `host_model_condition_ready_log` → host presentation bookkeeping (Wave 633)
  - Combat-status ready log: GW writeback → `host_combat_status_ready_log` → host status presentation bookkeeping (Wave 634)
  - Weapon-stats ready log: GW writeback → `host_weapon_stats_ready_log` → host weapon presentation bookkeeping (Wave 635)
  - Transform ready log: GW writeback → `host_transform_ready_log` → host movement presentation bookkeeping (Wave 636)
  - Movement ready log: GW writeback → `host_movement_ready_log` → host path presentation bookkeeping (Wave 637)
  - Attack-target ready log: GW writeback → `host_attack_target_ready_log` → host attack residual (Wave 638)
  - Move-target ready log: GW writeback → `host_move_target_ready_log` → host move residual (Wave 639)
  - Fire-intent ready log: GW writeback → `host_fire_intent_ready_log` → host fire presentation bookkeeping (Wave 640)
  - Stored-supplies ready log: GW writeback → `host_stored_supplies_ready_log` → host gatherer presentation (Wave 641)
  - Weapon-set ready log: GW writeback → `host_weapon_set_ready_log` → host weapon-set presentation (Wave 642)
  - Combat-attack ready log: GW writeback → `host_combat_attack_ready_log` → host combat-attack presentation (Wave 643)
  - Command-set ready log: GW writeback → `host_command_set_ready_log` → host command-set presentation (Wave 644)
  - AI-mood ready log: GW writeback → `host_ai_mood_ready_log` → host AI-mood presentation (Wave 645)
  - Locomotor ready log: GW writeback → `host_locomotor_ready_log` → host locomotor presentation (Wave 646)
  - Hijacker ready log: GW writeback → `host_hijacker_ready_log` → host hijacker presentation (Wave 647)
  - AI-request ready log: GW writeback → `host_ai_request_ready_log` → host AI-request presentation (Wave 648)
  - Physics Motive ready log: GW writeback → `host_physics_motive_ready_log` → host physics motive presentation (Wave 649)
  - Bounce Land ready log: GW writeback → `host_bounce_land_ready_log` → host bounce land presentation (Wave 650)
  - Stealth Delay ready log: GW writeback → `host_stealth_delay_ready_log` → host stealth delay presentation (Wave 651)
  - Vision Camo ready log: GW writeback → `host_vision_camo_ready_log` → host vision camo presentation (Wave 654)
  - Selection Radius ready log: GW writeback → `host_selection_radius_ready_log` → host selection radius presentation (Wave 655)
  - Ground Height ready log: GW writeback → `host_ground_height_ready_log` → host ground height presentation (Wave 656)
  - Weapon Slot ready log: GW writeback → `host_weapon_slot_ready_log` → host weapon slot presentation (Wave 657)
  - Weapon Bonus ready log: GW writeback → `host_weapon_bonus_ready_log` → host weapon bonus presentation (Wave 658)
  - Ai Attitude ready log: GW writeback → `host_ai_attitude_ready_log` → host AI attitude presentation (Wave 659)
  - Identity ready log: GW writeback → `host_identity_ready_log` → host identity presentation (Wave 660)
  - Repulsor ready log: GW writeback → `host_repulsor_ready_log` → host repulsor presentation (Wave 661)
  - Shock Stun ready log: GW writeback → `host_shock_stun_ready_log` → host shock stun presentation (Wave 662)
  - Sole Healing ready log: GW writeback → `host_sole_healing_ready_log` → host sole healing presentation (Wave 663)
  - Crush Vision ready log: GW writeback → `host_crush_vision_ready_log` → host crush vision presentation (Wave 664)
  - Demo Mine Cheer ready log: GW writeback → `host_demo_mine_cheer_ready_log` → host demo mine cheer presentation (Wave 665)
  - Overlord ready log: GW writeback → `host_overlord_ready_log` → host overlord presentation (Wave 666)
  - Hive ready log: GW writeback → `host_hive_ready_log` → host hive presentation (Wave 667)
  - Overcharge ready log: GW writeback → `host_overcharge_ready_log` → host overcharge presentation (Wave 668)
  - Guard ready log: GW writeback → `host_guard_ready_log` → host guard presentation (Wave 669)
  - Continuous Fire ready log: GW writeback → `host_continuous_fire_ready_log` → host continuous fire presentation (Wave 670)
  - Detector ready log: GW writeback → `host_detector_ready_log` → host detector presentation (Wave 671)
  - Target Location ready log: GW writeback → `host_target_location_ready_log` → host target location presentation (Wave 672)
  - Turret ready log: GW writeback → `host_turret_ready_log` → host turret presentation (Wave 673)
  - Entity Power ready log: GW writeback → `host_entity_power_ready_log` → host entity power presentation (Wave 674)
  - Building Type ready log: GW writeback → `host_building_type_ready_log` → host building type presentation (Wave 675)
  - Faerie Fire ready log: GW writeback → `host_faerie_fire_ready_log` → host faerie fire presentation (Wave 676)
  - Disable Timers ready log: GW writeback → `host_disable_timers_ready_log` → host disable timers presentation (Wave 677)
  - Projectiles ready log: GW writeback → `host_projectiles_ready_log` → host projectile presentation (Wave 678)
  - Disguise ready log: GW writeback → `host_disguise_ready_log` → host disguise presentation (Wave 653)
  - Stealth Flags ready log: GW writeback → `host_stealth_flags_ready_log` → host stealth flags presentation (Wave 652)
  - InGame: `host_tick_game_client_presentation_shell` (device + FOW/pose + presentation shell)
  - Menu: `host_tick_game_client_menu_shell` (device + shell UI + NewGame drain before pump; Wave 588)
  - full `GameClient::update` stays disconnected — Main owns OS input/audio/3D present + avoids client frame sleep
- Audio: presentation event dispatch via finalize helper; UI SFX via `play_sound_effect`; background music sink ownership on Main
- Input: OS → `inject_game_client_*` → device `update_input` bookkeeping inside shell ticks (Wave 587/588; not dual OS poll); Main still owns command translation
- Audio device ownership (presentation dispatch + background music)

### Host dual-read close (Wave 585–586)

Main `CncGameEngine` production call path has **zero non-helper** `self.game_logic.*`
dual-reads. All host GameLogic access is behind `host_*` / `presentation_or_boot_*` /
`apply_*` / `boot_*` helpers (Wave 585 closed UI/shell/world probes; Wave 586
centralizes GameClient presentation shell tick).

`gamelogic::GameWorld` is still not the sole production authority. AI `launch_attack` prefers `set_target` (host_attack_log) plus move so the shadow attack channel sees AI aggression.

### Path following consolidation (2026-07-14)

`GameLogic::update_movement` is the sole path-follower for host objects.
Engine mid-frame `pathfinding_system.move_unit_along_path` was removed to stop
double-stepping after `GameLogic::update`. Engine may still hold a
`PathfindingSystem` for map-grid rebuild helpers; it is not the per-frame mover.


## Gates (honest reading)

| Gate | Proves |
|------|--------|
| `playability_audit` | File mapping only — **not** playability |
| `map_frame_gate` | Logic frames advance (map optional unless assets present) |
| `shell_smoke_gate` | Headless skirmish setup, map admission, frame publication after each step, HUD selection, minimap, and ControlBar WND loading |
| `golden_skirmish_gate` | Host vertical slice via AttackObject/update_combat only — no take_damage fallback, no HP caps after spawn |
| `breadth_gate` | Category API smokes |
| `release_candidate_gate` | Soak + presentation smoke + campaign hooks |
| `behavior_gate` | Composite of map+golden+breadth+ai+shell+RC — use this for behavior CI |



### Projectile step consolidation (2026-07-14)

`GameLogic::update_simulation` drains `PENDING_PROJECTILES` into the host
`CombatSystem` and steps `update_projectiles`. Engine no longer owns a second
mid-frame projectile CombatSystem. Presentation freezes `logic.combat_system()`.


### Post-AI command flush (2026-07-14)

`GameLogic::update_simulation` drains `command_queue` twice per frame:
1. Phase 5 (pre-object) — player commands for this frame
2. Phase 8b (post-AI) — commands queued by `update_ai` / `ai_manager`

Engine no longer calls `process_commands` after host update. Shadow/presentation
see same-frame AI orders without a second engine drain.


### GameWorld shadow (2026-07-14)

This section records the July 2026 architecture before direct publication.

`gameworld_shadow` maintains a `GameWorldShadow` session: stable host `ObjectId`→
`EntityId` map, delta sync (health/transform/economy), and `WorldMutation` damage
parity (`queue_damage_for_host` / `apply_pending`). Production default ON
(`GENERALS_GAMEWORLD_SHADOW=0` opts out) holds a session on `CnCGameEngine`.
`Object::take_damage_from` records `host_damage_log / host_heal_log / host_owner_log` events drained each tick.
Spawn: the driving GameLogic creates the actual Object synchronously; the shadow copies the resulting host roster and maintains its host→entity map. There is no spawn TLS transport or reverse gameplay mutation. Destroy: the driving GameLogic performs physical removal and the shadow observes the resulting roster. `host_destroy_log` is test-only diagnostics; its discarded observation-boundary drain does not deliver Destroy mutations or presentation events.

Production log: `drain` retains `last_drain_snapshot` for PresentationEvent::ProductionComplete after shadow session.

Presentation: when engine holds a shadow session, `PresentationFrame` is built from host then `overlay_gameworld_shadow` so HP/pose/supplies prefer GameWorld.
Move channel: `SetTransform` mutations + `apply_host_positions_as_transforms`.

Shadow session **defaults on** in the engine (`GENERALS_GAMEWORLD_SHADOW=0` to disable). Entity.attack_target mirrors host Object::target; SetAttackTarget mutation available.

**Production defaults (2026-07-14):** shadow session, damage authority, and economy authority are **on** when env unset. Opt out with `=0` / `false`. `host_attack_log` from `Object::set_target` → SetAttackTarget each tick.

Production queue last-writer via GENERALS_GAMEWORLD_PRODUCTION_AUTHORITY (default on); host still executes completion spawns. Still not sole GameWorld production *tick* authority (host Main GameLogic remains match host; shadow is last-writer overlay).

### Host authority log materialize (no-session path)

When engine holds no `GameWorldShadow` session, `maybe_shadow_after_host_tick`
calls `materialize_host_authority_logs` so DAMAGE/ECONOMY authority logs apply
onto host HP/cash instead of being discarded. Engine dual-session path still
uses `shadow_session_after_host_tick` as last-writer. Golden combat also
materializes inside `fight_enemies_with_rangers`.

### Damage authority cutover (opt-in)

Gates call `ensure_gate_damage_authority()` so damage authority defaults on (set `GENERALS_GAMEWORLD_DAMAGE_AUTHORITY=0` to opt out). `GENERALS_GAMEWORLD_ECONOMY_AUTHORITY=1` (gates default-on): `host_economy_log (includes power from `update_player_resources`; income via `Player::credit_supplies / steal_cash_from_team`)` from Player spend/add/bounty/refund → SetSupplies/SetPower mutations → host writeback. `GENERALS_GAMEWORLD_DAMAGE_AUTHORITY=1` (implies shadow session): end-of-tick
reapplies `host_damage_log` as `WorldMutation`s on `GameWorldShadow` and
**writebacks** HP/destroyed onto Main objects. GameWorld is last writer for HP;
mid-frame host combat still runs for C++ armor/side-effect parity.

 Opt-in: `GENERALS_GAMEWORLD_SHADOW=1`.
Not production authority — first migration slice toward retiring Main stores.

### AIGroup::add_by_id + team area with_object residual (2026-07-21)

`AIGroup::add_by_id` centralizes registry Arc acquisition at the group boundary;
command_processor force-attack/cheer use it after with_object ownership checks.
Team polygon enter/exit/inside queries peel to `OBJECT_REGISTRY.with_object`.

### CommandProcessor beacon/production with_object residual (2026-07-21)

Beacon collect/remove validation, cancel-upgrade, queue/cancel unit create, and
exit container existence peels use `OBJECT_REGISTRY.with_object`. AIGroup.add
paths still require Arc handles.

### Selection/helpers with_object residual (2026-07-21)

`RegistryObjectLookup` object info/alive/owner/kind/control/selected peels and
helpers `get_closest_object(_2d)` use `OBJECT_REGISTRY.with_object`. Resolve-
selection container dual-lookup and `get_all_objects` Arc walks remain.

### Player ownership/power with_object deepen (2026-07-21)

`Player::add_owned_object` / `remove_owned_object` / `set_units_vision_spied` /
`can_build_more_of_type` and Team target/units_entered/move peels use
`OBJECT_REGISTRY.with_object(_mut)`. `set_units_should_idle_or_resume` and
`find_drone_by_producer_id` return path still use Arc for legacy AI/UI handles.

### Team/Player count-predicate with_object residual (2026-07-21)

Team and Player `count_*` / `has_any_*` / `is_idle` / `get_estimate_team_position`
walk members via `OBJECT_REGISTRY.with_object` (no Arc kept at call sites).
Iterate-callback surfaces still yield `Arc` for C++-shaped `for_each_live_member`.

### Team with_object residual (2026-07-21)

`Team::set_controlling_player_id` member refresh, `get_targetable_count`,
`heal_all_objects`, and `damage_team_members` use `OBJECT_REGISTRY.with_object(_mut)`.
`for_each_live_member` still yields `Arc` for C++-shaped iterate callbacks.

### AI attack recheck parity residual (2026-07-21)

Host `AIPlayer::ATTACK_RECHECK_SECONDS` is **60.0** (not a 2s gate hack). Tests
`host_attack_recheck_uses_sixty_second_spacing_not_gate_hack` lock this. C++ team
building uses `m_teamSeconds` (default 10) + scripted teams; host residual still
uses strength-threshold launch rather than full `doTeamBuilding` script path.

### ObjectRegistry with_object residual (2026-07-21)

`OBJECT_REGISTRY` gained `with_object` / `with_object_mut`. Weapon range/pitch/LOS/
aim/damage/bonus and radius scan peels use them instead of keeping Arc clones at
call sites. One intentional source Arc remains in blast-radius relationship scan.

### Weapon with_object residual (2026-07-21)

`Weapon::can_see_target`, `is_enemy_target`, and `apply_damage_to_object` use
ObjectManager `with_object` / `with_object_mut` instead of cloning object Arcs.
Remaining weapon paths still use `get_object` Arc handles where multi-lock or
long-lived handles are required.

### ObjectManager borrow-first APIs (2026-07-21)

Crate `ObjectManager` still stores `HashMap<ObjectID, Arc<RwLock<GameObjectInstance>>>`
(global `THE_OBJECT_MANAGER` remains). Added borrow-first helpers that avoid Arc clone
at the call boundary:

- `with_object` / `with_object_mut`
- `for_each_object_instance`

Ownership queries (`get_objects_owned_by_player`, `object_is_owned_by`) use these helpers.
Full owned-store flip (`HashMap<ObjectID, GameObjectInstance>`) remains migration item 3.

### Host local player UI helper residual (2026-07-21)

`CncGameEngine::local_player_id_for_ui` / `local_team_for_ui` prefer presentation
freeze for place/queue/issue-command and box-select. Remaining `get_player` sites
are economy/science/defeat/load-screen residuals that still need host Player store.

ObjectManager `update` uses `with_object_mut` (no Arc clone per object).

### Host get_object/find_object dual-read close (2026-07-21)

`CncGameEngine` InGame UI helpers, camera center/track, control-group cycle/jump,
toggle-select, and runtime-host attacker/formation identity no longer call
`GameLogic::get_object` / `find_object`. Presentation residual is authoritative.

Still residual: some `get_player` boot paths (selection list / economy / science)
and crate ObjectManager Arc store.

### Host get_objects dual-read close (2026-07-21)

`CncGameEngine` InGame host paths no longer walk live `GameLogic::get_objects()` for
roster/selection/status/camera/dozer/runtime-host commands. Those consumers use
`last_presentation_frame` only; empty presentation yields fail-closed empty/None
defaults (Menu/Loading boot residual may still read players/map name).

Still residual:
- Crate `ObjectManager` `HashMap<ObjectID, Arc<RwLock<GameObjectInstance>>>` store
- Global `OBJECT_REGISTRY` dual-world paths (empty early-outs on host)
- Main mid-frame host authority (GameWorld not sole production authority)
- `playable_claim` stays false (no full retail WND/GPU playthrough)

### Presentation boundary residual (2026-07-14)

When `PresentationFrame` is set, render prefers snapshot for:
- unit mesh identity (position/model/FOW)
- lighting / shell flag / world bounds / heightmap hint / prewarm signature
- minimap base heights via coarse `PresentationWorldEnv` height grid (64×64)

Still live-`GameLogic` residual during execute (acceptable fail-closed):
- Live unit fallback when no presentation frame (boot/loading)
- Full heightmap GPU payload (`terrain_heightmap_snapshot`) — too large for per-frame freeze;
  bounds/hint prefer presentation; load is map-start only
- Road/bridge bake prefers presentation segments; live snapshot only if env empty
- Startup model prewarm prefers capped `prewarm_template_names` on presentation
- Asset/mesh resolve (filesystem/GPU, not sim identity)
- `engine_object_id` / OBJECT_REGISTRY bridge remains opt-in (`GENERALS_BRIDGE_ENGINE_OBJECTS`);
  combat path keeps Main objects authoritative without dual registry by default

Executable smoke (`executable_smoke_gate` / behavior_gate step 8) boots the real
`generals` binary via runtime host and proves Menu→InGame. `playable_claim`
remains false (not full WND widget click / retail GPU match playthrough).

### InGame render builds `GameUIState` from `PresentationFrame` (default+apply); live `GameLogic::update_ui_state` is boot residual only when no frame is installed.
ControlBar multi-select command intersection is fed from presentation command-set names (no OBJECT_REGISTRY).

Presentation-first UI command identity

InGame dozer/producer/selection/production-queue head checks on the engine UI
path prefer `last_presentation_frame` (`presentation_ro` / `ui_object_*`
helpers). Live `GameLogic` object walks are boot residual or command apply only.
Producer fail-open live scan runs only when no presentation frame is installed.
ControlBar production queue/progress/portrait/availability prefer presentation residual when OBJECT_REGISTRY is empty.
Special-power ready/type residual also prefers presentation (`ui_special_power_*`).
Startup/InGame camera ground samples prefer `PresentationFrame::world_env.sample_height` when a frame is installed.


### Honest reading (do not overclaim)

- **Proves**: single-host GameLogic authority, skirmish config propagation, production command/combat/save APIs, presentation snapshot fields, retail map load when assets exist.
- **Does not prove**: windowed shell/WND navigation, full GPU match playthrough, complete GameWorld migration, full SAGE shroud parity, or full W3D material/animation retail (unit *identity* + unit FOW + compact local FOW *grid snapshot* + CPU mesh key resolve/placeholder honesty are presentation/asset residuals closed; GPU terrain FOW pass / dirty-rect streaming / full archive deferred prewarm / retail GPU draw match remain residual).

Gate honesty labels:

| Gate field | Meaning |
|------------|---------|
| `playable_claim=false` | Must not be read as “retail match is playable end-to-end” |
| shell `playable_claim` | **Always false** — headless APIs ≠ retail W3D/windowed playthrough (fail-closed pending GPU/WND) |
| shell `shell_host_playable_ok` | Limited claim: headless shell→config→map→dual-tick presentation→HUD selection/minimap→ControlBar.wnd ensure→InGame screen is operational. **Not** full retail play |
| shell `control_bar_layout_ok` | ControlBar.wnd resolve/validate ran (Ready, or honest AssetsUnavailable when WindowZH missing) |
| shell `control_bar_path_resolved` / `control_bar_wnd_validated` | Path found + structural FILE_VERSION/WINDOW/ControlBar sniff |
| shell `control_bar_window_loaded` / `control_bar_window_count` | Headless WindowManager parse of ControlBar.wnd when assets present (not windowed W3D) |
| shell `selection_consumers_ok` | Dual-tick selection panel applied to HUD + UIState + RTS + unit command panel |
| shell `dual_tick_presentation_ok` | Seed + logic update + multi-consumer presentation apply order after StartGame |
| shell `minimap_fow_presentation_ok` | Presentation FOW grid residual usable for minimap texture path |
| shell `laser_segment_upload_ok` | Presentation → CPU SegLine pack residual (empty + synthetic geometry) |
| `synthetic_combat=true` (golden) | Combat/victory on synthetic host world, not Lone Eagle armies |
| `ai_disabled_for_slice=true` (golden) | Opponent AI off so rebuilds do not mask combat failure |
| shell `host_constructed` | True only after `apply_skirmish_config` succeeds (not a constant) |

### Shell residual notes (2026-07)

Closed toward shell_smoke honesty without overclaiming retail W3D:

1. **Dual-tick after StartGame** — map load seeds PresentationFrame; each smoke frame does logic update then `build_and_apply_for_hud` (parity with `start_game_from_ui` / engine dual-tick order). Host-testable flag: `dual_tick_presentation_ok`.
2. **HUD selection + minimap from presentation** — selection panel health and minimap unit identity come from the snapshot, not live object re-read in the HUD apply path.
3. **Minimap FOW from presentation** — `PresentationFrame.fow_grid` residual usable for minimap R8 path (`minimap_fow_presentation_ok`); production minimap prefers presentation grid over live shroud lock.
4. **ControlBar.wnd ensure + headless WindowManager load** — shell_smoke calls `control_bar_layout_honesty(true)` (with `game_client`) on shell→Loading→GameHUD: structural validate (FILE_VERSION / WINDOW / ControlBar) and headless `WindowManager::load_window` when WindowZH is present. Flags: `control_bar_layout_ok`, `control_bar_path_resolved`, `control_bar_wnd_validated`, `control_bar_window_loaded`, `control_bar_window_count`. AssetsUnavailable remains honest without WindowZH.
5. **WGPU laser segment upload residual (CPU pack)** — presentation freezes assist laser Line3D segments; `LaserSegmentUpload` packs interleaved vertex bytes + honesty; synthetic assist-pair exercises non-empty geometry. Flag: `laser_segment_upload_ok`. Fail-closed: not live `Queue::write_buffer` / texture sample.
6. **Screen ownership** — UIManager exercises Skirmish → Loading → GameHUD; pregame shell ownership flags are checked for real screen values.
7. **Multi-consumer selection panel** — dual-tick `build_and_apply_for_shell_consumers` feeds GameHUD + GameUIState + RTSInterface + UnitCommandPanel (+ ControlBar when game_client). Flag: `selection_consumers_ok`.
8. **`shell_host_playable_ok` vs `playable_claim`** — success sets the limited host flag; `playable_claim` stays false so gates cannot be misread as “windowed retail match is playable.”

Still residual (not claimed by shell_smoke):

- Windowed shell/WND navigation and GPU match playthrough
- Live ControlBar.wnd draw callbacks / image assets / gadget interaction (headless tree only)
- Live WGPU SegLineRenderer buffer write + EXBinaryStream32.tga sample for assist lasers
- Full W3D retail match playthrough (GPU present, mesh assets, drawables)

### Combat particle residual notes (2026-07)

**Closed (host combat feedback registry — not full W3D GPU particles):**

1. Main `GameLogic` owns `CombatParticleRegistry`. Weapon fire and death create
   registry entries (template/position/id) that are not log-only.
2. `PresentationFrame.particle_systems` + `PresentationEvent::ParticleSystemSpawned`
   are the observe path for client/HUD after a logic step.
3. Optional mirror into GameClient `ParticleSystemManager` via combat presets
   (`MediumExplosion`, `SmokePlume`, `MuzzleFlash`, `BulletImpact`).
4. Tests prove kill/fire produce registry entries and presentation snapshot.

**Still residual (fail-closed):**

| Residual | Why still live |
|----------|----------------|
| Full W3D particle GPU / compute | Main effects GPU manager + WW3D particle crates |
| Full FXList.ini / ParticleSystems.ini retail set | INI load + nugget coverage |
| Bone attach / slave cascade for combat residual | Drawable bone query + ParticleSystem slaves |
| Network particle replication | Network deferred |

### Combat audio residual notes (2026-07)

**Closed (host combat fire/death → audio request path — not full Miles retail):**

1. Host `GameLogic::update_combat` queues `AudioEventRequest("WeaponFire")`
   with object id + muzzle position when a weapon slot fires.
2. Host `process_destroy_list` queues `UnitDie` / `BuildingDie` with corpse
   position when an object is destroyed.
3. `process_audio_events` still drains into `AudioManagerSubsystem` (same as UI
   cues). Fail-closed: request exists even when SoundEffectsTable has no path.
4. FXList `SoundFXNugget` falls back to `dispatch_positional_sound` when the
   GameClient FX audio hook is not registered (was silent no-op).
5. Tests: `combat_fire_queues_weapon_fire_audio_event`,
   `combat_kill_queues_unit_die_audio_event`.

**Still residual (fail-closed):**

| Residual | Why still live |
|----------|----------------|
| Per-weapon INI FireSound names on host combat path | Host Weapon lacks fire_sound field; uses generic WeaponFire |
| Full Miles / device handle parity | Audio device backend + event info tables |
| Spatial attenuation / shroud for combat residual | GameAudio locality + shroud resolvers |
| Death scream / voice bank selection by unit type | ThingTemplate audio fields + speech channel |

### Presentation unit-render residual notes (2026-07)

**Closed (unit identity for main mesh pass):**

1. `PresentationFrame` / `RenderableObject` owns position, orientation, team,
   `team_color`, template/model key, selected, aliveness (`destroyed`),
   `selection_radius`, and `engine_bridged` (RenderBridge skip without live re-read).
2. Production `RenderPipeline::collect_render_items` prefers
   `PresentationFrame::unit_render_inputs()` for the main unit mesh pass when a
   frame is set — no live `GameLogic` object transform/model/selected re-read.
3. Selection overlay (`collect_selected_units_from_presentation`) and HUD/ControlBar
   already consume snapshot identity.
4. Tests: presentation build includes positions/model/team; render collection helper
   builds unit inputs from frame after live world mutation (no logic re-read).

**Closed (unit FOW for main mesh pass — partial, fail-closed vs full SAGE FOW):**

1. `PresentationFrame` freezes per-object FOW for `local_player_id` at build time
   (`RenderableObject.fow_visibility` + `fow_shell_bypass` from `isInShellGame`).
2. `UnitRenderInput` carries snapshot FOW; never-explored skip and fog alpha apply
   from the frame without mid-render shroud / ownership re-query.
3. Production collect uses presentation FOW when a frame is set; live FOW bridge
   remains only for the boot/loading path (no presentation frame).
4. Tests: FOW matches FOW bridge at build; unit inputs stay frozen; shell bypass
   forces fully visible; never-explored / fogged encode states.

**Closed (cell-grid FOW snapshot for terrain / minimap — partial, fail-closed):**

1. `ShroudManager::snapshot_grid_for_player` / `grid_dimensions` export a compact
   local-player cell buffer (`0=Hidden`, `1=Explored`, `2=Visible`).
2. `PresentationFowGrid` on `PresentationFrame` freezes that grid at build time
   (shell bypass / shroud-inactive → fully visible fail-open).
3. R8 encoding (`0/128/255`) via `PresentationFowGrid::to_r8_texture` /
   `PresentationFrame::terrain_fow_r8` for `FowTerrainOverlay::update_texture`.
4. Minimap regenerate prefers presentation grid when active
   (`update_texture_from_fow_with_grid`) so GPU upload does not re-lock shroud
   mid-render; live shroud remains boot fallback.
5. Tests: grid matches bridge at build; stays frozen after live reveal; dual-build
   fingerprint; R8 encode; shell overlay inactive.

**Closed (W3D mesh asset resolve — partial, fail-closed):**

1. `assets::mesh_asset_resolve` maps presentation `model_key` /
   `ThingTemplate::get_model_name` → canonical W3D key (aliases: `airanger` /
   `USA_Ranger` → `airanger_s` for shipped `AIRanger_S.W3D`).
2. Resolve order: GraphicsSystem cache → AssetManager load → filesystem
   extracted/sample W3D → honest placeholder cube (`__fallback_cube__`) with
   `MeshResolveHonesty` counters (loaded / placeholder / missing).
3. `RenderPipeline::ensure_render_model_loaded` uses alias remap + residual
   filesystem resolve; placeholder Ready only when missing-model debug cubes
   are opt-in (production fail-closed for silent retail substitution).
4. PresentationFrame freezes aliased model_key so unit mesh pass and residual
   resolve share the same key without re-reading ThingTemplate.
5. Tests: USA_Ranger non-empty key; airanger alias; placeholder honesty;
   load AIRanger_S when assets present, graceful skip when not.

**Closed (W3DLaserDraw Line3D segment presentation + CPU WGPU pack — partial):**

1. Host residual still builds `HostLaserLine3DSegment` descriptors (arc / tile / skim).
2. `PresentationFrame.laser_beams / projectiles` freezes active Patriot assist lasers + Line3D segments
   at build time (`PresentationLaserBeam` / `PresentationLaserSegment`).
3. `graphics::laser_segment_upload::LaserSegmentUpload` packs interleaved CPU vertices
   (pos + uv + color) ready for WGPU buffer write; honesty flags for empty/geometry/upload-ready.
4. `RenderPipeline::pack_presentation_laser_segments` prefers the presentation frame.
5. shell_smoke exercises empty pack + synthetic assist-pair geometry (`laser_segment_upload_ok`).
6. Fail-closed: not live SegLineRenderer `Queue::write_buffer` / texture bind / soft multi-beam.

**Still residual (not claimed as full presentation-only renderer / SAGE FOW):**

| Residual | Why still live / other system |
|----------|-------------------------------|
| Full SAGE dirty-rect / multi-layer shroud streaming | Full grid copy only; no partition dirty-rect queue |
| GPU terrain FOW overlay pass wired every frame | `FowTerrainOverlay` exists; production pass still residual |
| Live WGPU laser SegLine write + EXBinaryStream32 sample | CPU pack residual closed; device queue write residual |
| Stealth detection FOW variants mid-pass | Live stealth managers when presentation absent |
| Terrain / heightmap / skybox / roads | Map/environment systems, not unit identity |
| Deferred model-load budget / full archive prewarm | Startup budget path still incremental |
| Full W3D material / animation / GPU buffer parity | CPU mesh parse + cache only; not retail draw match |
| RenderBridge drawable path | engine-bridged units drawn outside main mesh pass |
| Full retail W3D GPU match / full SAGE FOW | Fail-closed: not claimed by this residual close |

### Drawable residual notes (2026-07)

**Closed (model condition bits from body damage):**

1. `Drawable::react_to_body_damage_state_change` (GameLogic + GameClient) matches C++
   `Drawable::reactToBodyDamageStateChange`: clear DAMAGED/REALLYDAMAGED/RUBBLE,
   set the bit for the new `BodyDamageType` (Pristine clears all three).
2. `ActiveBody::evaluate_visual_condition` now calls `react_to_body_damage_state_change`
   with `m_curDamageState` instead of the non-parity `update_damage_state_for_health` tint path.
3. GameClient `compute_health_region` projects object health-box through the tactical view
   (C++ `computeHealthRegion`); falls back to a seeded region for offline/tests.
4. Tests: exclusive damage bits set/cleared; non-damage flags survive; icon UI region/caption
   remain observable after `draw_icon_ui`.

**Closed (drawable shadow enable/status observability):**

1. GameClient `BasicDrawable` and GameLogic `Drawable` seed `DRAWABLE_STATUS_SHADOWS`
   on create so shadow enable is observable without a full render pass.
2. `get_shadows_enabled` / `set_shadows_enabled` match C++ status-bit semantics;
   GameClient also dispatches enable to draw modules (C++ `Drawable::setShadowsEnabled`).
3. `allocate_shadows` / `release_shadows` match C++ Options-screen hooks: notify modules
   only — they do **not** flip status bits (status is owned by `set_shadows_enabled`).
4. Model-condition / body-damage updates preserve existing shadow status.
5. GameClient `render` toggles shadows for living bound objects from stealth look
   (C++ `Drawable::draw`).
6. Tests: create-time SHADOWS bit; enable toggle; allocate/release leave status alone;
   condition change preserves status; module dispatch for enable/alloc/release.

**Still residual (fail-closed — not claimed as full drawable/animation parity):**

| Residual | Notes |
|----------|-------|
| Full W3D mesh/animation swap on condition change | Draw modules still partial; bits are authoritative input only |
| Anim2D retail icon assets for heal/bomb/etc. | Overlay flags computed; asset binding incomplete |
| Full shadow mesh GPU allocation (volumetric/projected) | Enable/status wired; `allocate_shadows` does not create GPU meshes |
| Full dual Drawable (GameLogic vs GameClient) unification | Two ports still co-exist; condition bits mirrored via body path |



With a presentation frame, GameClient uses `update_drawables_local` (no OBJECT_REGISTRY shroud bind).

- Client: `update_presentation_shell` for presentation path; soft WND via GENERALS_RUNTIME_HOST_WND.

- Presentation freezes pending radar texts as `PresentationEvent::RadarMessage` (UI drain remains authoritative).

### Executable smoke kill pattern (2026-07-14)

`executable_smoke_gate` kills stale `generals` via `pkill -f` matching
`-runtime_host` (underscore). A prior hyphenated `runtime-host` pattern never
matched the real CLI and left GPU-holding processes that failed the next boot.

`executable_host_ok` can go true (Menu→InGame via runtime host). `playable_claim`
stays false until full WND widget click / retail interactive path.

### GameClient presentation shell deepen (2026-07-14)

With a `PresentationFrame`, Main calls `GameClient::update_presentation_shell` which
now advances frame tick, local drawable modules, particle local-player index, FX/
weather residual, script display state, post-draw UI, beacon notifications, and
message pump — still **without** `OBJECT_REGISTRY` shroud binds or Main-owned
input/audio/3D draw. Full `GameClient::update()` remains disconnected.

### Presentation prewarm residual (2026-07-14)

`RenderPipeline::prewarm_startup_models` uses `PresentationWorldEnv.prewarm_template_names`
when a presentation frame is installed. Empty list is fail-closed (no live
`last_parsed_map_settings` dual-read). Live metadata remains boot/loading-only
when `execute(..., game_logic: Some(_))` without presentation.

### Roads/minimap presentation fail-closed (2026-07-14)

With `PresentationFrame` installed:
- `sync_runtime_map_roads` uses snapshot road/bridge lists only (empty = no bake),
  never `terrain_road_segments_snapshot` dual-read.
- Minimap base height samples from presentation coarse grid only; live
  `terrain_height_at` is boot/loading residual when no presentation env.

Full GPU heightmap payload at map-start may still load via
`load_heightmap_from_runtime_terrain` when no file hint exists (too large for
per-frame freeze).

### Skybox presentation residual (2026-07-14)

`PresentationWorldEnv` freezes `skybox_enabled` + optional texture names.
Map-load and per-frame render apply skybox from the snapshot when present;
live `GameLogic` skybox/metadata is boot residual only.

### AI placement deterministic RNG (2026-07-14)

`AIPlayer` building scatter uses `HostRandomState` (retail ADC RandomValue residual)
seeded from `player_id`, replacing `rand::thread_rng`. Same slot/seed → same
placement draws (determinism residual; not full C++ AIData.ini personality parity).

### AIData structure/team timing residual (2026-07-14)

Host `AIPlayer` structure/team decision spacing uses retail Default `AIData.ini`
constants: `StructureSeconds=0`, `TeamSeconds=10`, `RebuildDelayTimeSeconds=30`
(documented residual). Difficulty still scales intervals. Attack launch remains
spaced by `ATTACK_RECHECK_SECONDS=60` (not full C++ scripted team production).
Early `activity_count < 3` zero-interval gate pacing removed for timing honesty.

### AIData wealth/poor rate residual (2026-07-14)

Host `AIPlayer` scales structure/team decision intervals by retail AIData
`Wealthy=7000` / `Poor=2000` and `Structures*Rate` / `Teams*Rate` (speed
multipliers → shorter waits when wealthy). StructureSeconds=0 still yields a
zero wait. Fail-closed: not full C++ wealth-mod on m_structureFrames path.

### AIData TeamResourcesToStart residual (2026-07-14)

Host `AIPlayer::should_build_new_team` / queue path now applies C++
`isPossibleToBuildTeam` money residual: estimate work-order unit costs from
templates, require `supplies >= ceil(cost * TeamResourcesToStart)` (default
0.1). Removes the activity_count first-force cash bypass. Not full TeamPrototype min/max averaging or production-condition scripts.

### AI factory-idle team gate residual (2026-07-14)

Host `is_possible_to_build_team` now mirrors C++ `isPossibleToBuildTeam` factory
half with `requireIdleFactory=true`: every work-order unit type needs a live
constructed factory, and at least one matching factory must be idle (empty
`production_queue`). `find_factory_for_unit` prefers idle then busy. Not full
C++ TeamPrototype production-condition scripts / maxInstances.

### AIData RebuildDelaySeconds residual (2026-07-14)

Host `AIBuildingInfo` tracks `destroyed_at_time` when a queued structure object
vanishes. `process_building_queue` waits `RebuildDelaySeconds=30` before starting
a rebuild (C++ BuildListInfo objectTimestamp + m_rebuildDelaySeconds). Successful
start clears the stamp. Not full C++ rebuild-hole / dozer path.

### Presentation runtime heightmap freeze (2026-07-14)

`PresentationWorldEnv.runtime_heightmap` freezes the full runtime `HeightMap`
POD at snapshot build. Map-load terrain visual bake prefers that freeze and
calls `load_heightmap_from_runtime_terrain(..., None)` so the path cannot
dual-read live `GameLogic`. Boot without presentation may still pass live logic.

### Presentation terrain texture-class freeze (2026-07-14)

`PresentationWorldEnv.terrain_texture_classes` freezes blend-tile texture
classes at snapshot build. Heightmap/source-tile bake prefers that freeze when
a presentation frame is installed (no live `terrain_texture_classes_snapshot`
dual-read). Boot without presentation may still pass live logic.

### Selection overlay presentation-only residual (2026-07-14)

`enqueue_selection_render` / `collect_selected_units` take `Option<&GameLogic>`.
InGame render passes `None` when `last_presentation_frame` is set so selection
circles use snapshot identity only. Live GameLogic remains boot residual without
a presentation frame.

### GameClient presentation shell deepen residual (2026-07-14)

`update_presentation_shell` now applies C++ visual-freeze + script visual-speed
scaling and ticks `DisplayStringManager`. Still skips Main-owned input/audio and
`draw_display` (RenderPipeline remains sole 3D draw). Full `GameClient::update()`
remains disconnected.

### CI clippy residual (2026-07-14)

`math_utilities` grid cull loops no longer use Clippy-denied explicit counter
patterns (`address += 1` over `for _ in range`). Keeps O(1) cell walk semantics.

### GameWorld construction-complete residual (2026-07-14)

`host_construction_log` is drained in the shadow session and applied via
`apply_host_construction_events` so completed structures are mapped (spawn-like
residual). Fail-closed: not full GameWorld construction-module authority.

### Skirmish WND ButtonStart residual (2026-07-14)

`click_skirmish_start` prefers retail `SkirmishGameOptionsMenu.wnd:ButtonStart`
via `GadgetSelected` when `GENERALS_RUNTIME_HOST_WND` allows shell push, then
drains NewGame immediately. Falls back to Main SkirmishMenu mouse residual.
Executable smoke enables WND when `DISPLAY` is set (xvfb). `playable_claim`
still false (not full interactive retail navigation).

### GameClient presentation shell display residual (2026-07-14)

`update_presentation_shell` now runs C++ display UPDATE + drawable icon UI
after effects, still skipping `draw_display` (Main RenderPipeline sole present).
Full `GameClient::update()` remains disconnected for input/audio dual-ownership.

### Presentation mouse world-bounds residual (2026-07-14)

`update_mouse_world_position` prefers `PresentationFrame.world_env` bounds for
screen→world click mapping when a frame is installed. Live `GameLogic::world_bounds`
remains boot residual without presentation.

### Presentation camera clamp residual (2026-07-14)

`clamp_to_world_bounds` prefers `PresentationFrame.world_env` for camera follow
and scroll clamping when a frame is installed. Live `GameLogic::world_bounds`
remains boot residual without presentation.

### Presentation minimap/radar bounds residual (2026-07-14)

`update_minimap_viewport` and radar-ping projection prefer
`PresentationFrame.world_env` when a frame is installed. Live
`GameLogic::world_bounds` remains boot residual without presentation.

### GameWorld shadow orientation sync residual (2026-07-14)

`sync_from_host` copies `Object::get_orientation()` into shadow `Transform`
(no longer forces yaw 0). Pose writeback / `apply_host_positions_as_transforms`
remain the last-writer path for mid-tick facing changes.

### Presentation local_team residual (2026-07-14)

`PresentationFrame` freezes `local_team` from the host player at snapshot time.
Selection hotkeys (Ctrl+A, Tab cycle, control groups, box select), pick, and
right-click attack prefer `frame.local_team()` when a frame is installed. Live
`GameLogic::get_player` team reads remain boot residual without presentation.

### Presentation select-similar local_team residual (2026-07-14)

`select_similar_units` prefers `PresentationFrame.local_team()` and
`similar_unit_ids` when a frame is installed. Live `get_player` /
`get_objects` remain boot residual without presentation.

### Presentation player roster residual (2026-07-14)

`PresentationFrame.players` freezes host player id/name/team/alive/local at
snapshot time. Defeat notifications and alliance radar prefer the roster when
a frame is installed. Live `GameLogic::get_player` remains residual without a
matching roster entry.

### Upgrade completion owner

The driving Main `GameLogic` owns research completion through its producer,
Player completed set, and HostUpgradeRegistry source/timing metadata. The
shadow has no completed-upgrade name ledger, mutation, or reverse ready log.
CPP ProductionUpdate.cpp:874-939 and Player.cpp:3005-3048 retain the canonical
PLAYER/object effect path; genuine Player/Common snapshot transfers remain.

### Presentation victory shell-bypass residual (2026-07-14)

Victory condition evaluation prefers `PresentationFrame.fow_shell_bypass` when a
frame is installed. Live `GameLogic::isInShellGame` remains residual without
presentation.

### GameWorld science absolute sync residual

`sync_players` copies host `unlocked_sciences` onto shadow `PlayerData` each
tick. This existing science mirror remains separate from the canonical
upgrade completion owner; full science purchase/rank/effect authority is not
claimed by its presence.

### GameWorld power bar residual (2026-07-14)

`PlayerData.power_produced` / `power_consumed` mirror host energy-bar sides.
`sync_players` copies them each tick with supplies/power_available. Fail-closed:
not full power plant graph / underpower disable matrix authority.

### GameWorld radar residual (2026-07-14)

`PlayerData.radar_count` / `radar_disabled` mirror host radar providers and
script/power disable. `sync_players` copies them each tick. `any_player_has_radar`
matches C++ `hasRadar` (count > 0 && !disabled). Fail-closed: not full radar
shroud/JarmenKell/spy satellite matrix authority.

### GameWorld alive/bounty/color residual (2026-07-14)

`PlayerData.is_alive`, `cash_bounty_percent`, and `color_rgb` mirror host player
defeat/bounty/tint residual. `sync_players` copies them via
`copy_host_player_residual` each tick. Fail-closed: not full victory-conditions
module / bounty award pipeline / skirmish color table authority.

### GameWorld entity selection/construction residual (2026-07-14)

`Entity` carries `max_health`, `selected`, `destroyed`, and
`construction_percent` host residual. `sync_from_host` copies them each
tick. Fail-closed: not full selection-manager / build-queue module authority.

### GameWorld entity team/status residual (2026-07-14)

`Entity` carries `team_ordinal`, `selection_radius`, `under_construction`,
`moving`, and `attacking` host residual. `sync_from_host` copies them each
tick. Fail-closed: not full AI state machine / kindof matrix / multi-select
manager authority.

### GameWorld entity color/power/type residual (2026-07-14)

`Entity` carries `team_color`, `power_provided`, `power_consumed`,
`object_type_ordinal`, and `max_transport` host residual. `sync_from_host`
copies them each tick. Fail-closed: not full power-plant graph / transport
contain matrix / material palette authority.

### GameWorld entity combat-intent residual (2026-07-14)

`Entity` carries `force_attack`, `show_health_bar`, `target_location`,
`guard_position`, `guard_target_host`, `ai_state_ordinal`, and `occupant_count`
host residual. `sync_from_host` copies them each tick. Fail-closed: not full
AI FSM / garrison graph / guard-mode parity.

### GameWorld entity xp/status residual (2026-07-14)

`Entity` carries `experience_points`, `veterancy_ordinal`, `stored_supplies`, and
extended host status flags (`stealthed`, `detected`, `using_ability`,
`airborne_target`, `disabled_*`). `sync_from_host` copies them each tick.
Fail-closed: not full veterancy bonus matrix / stealth detector network /
disabled-type FSM authority.

### GameWorld entity building residual (2026-07-14)

`Entity` carries `is_building`, `building_type_ordinal`, production queue head
(`production_queue_len` / `production_progress` / `production_template`),
`rally_point`, and garrison counts. `sync_from_host` copies them each tick.
Fail-closed: not full ProductionUpdate / dual-queue / exit-door / garrison AI
authority.

### GameWorld entity weapon/move residual (2026-07-14)

`Entity` carries primary-weapon residual (`has_weapon`, damage/range/ammo/flags),
`has_secondary_weapon`, and movement residual (`move_max_speed`, `velocity`,
`path_len`/`path_index`). `sync_from_host` copies them each tick.
Fail-closed: not full WeaponSet slots / projectile spawn / loco pathfinder
authority.

### GameWorld entity transport residual (2026-07-14)

`Entity` carries `display_name`, `overlord_bunker_capacity`, passenger-fire /
weapon-set flags, transport-kind markers (battle bus / technical / combat cycle /
tunnel / combat chinook), `combat_cycle_rider`, and `contained_by_host`.
`sync_from_host` copies them each tick. Fail-closed: not full
OpenContain/RiderChangeContain/TunnelContain matrix authority.

### GameWorld entity detector/sp residual (2026-07-14)

`Entity` carries cheer/overcharge/weapon-slot, `guard_radius`,
`applied_upgrade_count`, special-power ready/cooldown residual, and detector /
innate-stealth flags. `sync_from_host` copies them each tick. Fail-closed:
not full SpecialPowerTemplate / StealthDetectorUpdate / upgrade-module authority.

### GameWorld entity combat-bonus residual (2026-07-14)

`Entity` carries weapon-bonus flags, continuous-fire/faerie-fire, extra transport
kinds/addons, demo/hive, turret angles, AI attitude, last damage source,
command-set override, disguise, vision-spied mask, and camo residual.
`sync_from_host` copies them each tick. Fail-closed: not full
WeaponBonusCondition / TurretAI / disguise drawable / mine module authority.

### Presentation turret/weapon-bonus residual (2026-07-14)

`RenderableObject` freezes `turret_angle_deg`/`turret_pitch_deg`/
`turret_idle_scanning` and weapon-bonus flags from host Object each frame.
Presentation consumers can read turret/bonus residual without live Object
dual-reads. Fail-closed: not full TurretAI drawable bones / WeaponBonusCondition
matrix authority.

### Unit-control select-similar presentation identity residual (2026-07-14)

`select_similar_units` prefers presentation template/team/selectable identity
when a `PresentationFrame` is installed (live GameLogic only as boot fallback).
Fail-closed: not full multiplayer observer / shrouded-template filter matrix.

### Presentation command-set/detector residual (2026-07-14)

`RenderableObject` freezes `command_set_override`, `is_detector`,
`active_weapon_slot`, `overcharge_enabled`, `show_health_bar`, and `guard_radius`
from host Object. ControlBar/UI can resolve override command sets and detector
state without live Object dual-reads. Fail-closed: not full CommandSet INI graph /
detector FOW pulse authority.

### ControlBar command-set presentation residual (2026-07-14)

`PresentationFrame::apply_to_control_bar` feeds
`ControlBar::sync_command_set_from_presentation` using the selected object's
`command_set_override` residual. Prefer this over live OBJECT_REGISTRY
`get_command_set_string` dual-reads when a frame is installed. Fail-closed: not
full multi-select intersection / prerequisite / ScriptOnly filter matrix.

### Presentation battle-plan weapon-bonus residual (2026-07-14)

`RenderableObject` freezes Strategy Center battle-plan weapon-bonus flags
(bombardment / hold-the-line / search-and-destroy). UI/FX can read plan buffs
without live Object dual-reads. Fail-closed: not full BattlePlanUpdate /
sight-scalar / plan-switch FSM authority.

### Unit-control selection center presentation residual (2026-07-14)

`get_selection_center` prefers presentation object poses when a
`PresentationFrame` is installed (live GameLogic only as boot fallback).
Fail-closed: not full camera-follow / multi-group average matrix.

### Presentation hive/continuous/camo residual (2026-07-14)

`RenderableObject` freezes continuous-fire level, faerie-fire frame, hive slave
count/hp, AI attitude, camo opacity, vision-spied mask, and cheer timer.
Fail-closed: not full Gattling spin FSM / HiveStructureBody / stealth camo FX
authority.

### Presentation transport-kind/damage residual (2026-07-14)

`RenderableObject` freezes transport-kind markers (humvee/listening outpost/
troop crawler/helix), overlord addons, demo-suicide detonating, turret holding,
and last damage source host id. Fail-closed: not full TransportContain /
OverlordContain / BodyModule damage-source FSM authority.

### Presentation detector/stealth timing residual (2026-07-14)

`RenderableObject` freezes `detection_rate_frames`, stealth-break flags,
`innate_stealth`, frenzy-until frame, continuous-fire consecutive/coast, and
battle-plan sight scalar applied. Fail-closed: not full StealthDetectorUpdate /
StealthUpdate delay FSM / Frenzy countdown authority.

### GameWorld entity combat-timing residual (2026-07-14)

`Entity` carries `weapon_bonus_frenzy_until_frame`,
`continuous_fire_coast_until_frame`, and `battle_plan_sight_scalar_applied`
host residual (alongside existing consecutive/detector/stealth fields).
`sync_from_host` copies them each tick. Fail-closed: not full Frenzy
countdown / Gattling coast / BattlePlan sight FSM authority.

### Construction panel command_set_override residual (2026-07-14)

`ConstructionPanel::show_for_building` accepts optional `command_set_override`
and prefers it over ThingTemplate CommandSet lookup. Presentation consumers can
feed selected `RenderableObject::command_set_override` without live template
dual-reads. Fail-closed: not full CommandSet INI cameo/prerequisite matrix.

### Simple input presentation pick residual (2026-07-14)

`SimpleInputProcessor` caches an optional `PresentationFrame` and
`find_object_at_position` prefers presentation poses/selection radii when a
snapshot is installed (live GameLogic only as boot fallback). Fail-closed: not
full FOW/team/shroud pick filter matrix.

### Input integration presentation pick residual (2026-07-14)

`InputProcessor` caches an optional `PresentationFrame` and world pick prefers
presentation poses when installed (live GameLogic only as boot fallback).
Fail-closed: not full FOW/team pick filter matrix.

### HUD UnitDisplayInfo command_set residual (2026-07-14)

`UnitDisplayInfo` freezes `command_set_override` + `can_produce` from
presentation. HUD `sync_selection_from_presentation` opens the construction
panel with override residual for producer selections. Fail-closed: not full
CommandSet INI tab population from override name.

### Presentation overlay_gameworld_shadow entity residual (2026-07-14)

`PresentationFrame::overlay_gameworld_shadow` applies expanded Entity residual
as last-writer for presentation: pose/HP/selection/construction/status,
team_color, weapon range/damage, stealth/detector flags, force_attack,
show_health_bar, and command_set_override. Fail-closed: not sole GameWorld
authority (host still builds the base freeze).

### Presentation overlay residual deepen (2026-07-14)

`overlay_gameworld_shadow` last-writes remaining Entity residual onto
`RenderableObject`: power, XP, supplies, guard/rally, SP cooldown, detector
timing, weapon-bonus/battle-plan/continuous-fire, transport kinds, hive/turret,
disguise/camo/vision. Fail-closed: host still base-freezes presentation.

### GameWorld path waypoints + overlay complete residual (2026-07-14)

`Entity` carries capped `path_waypoints` and secondary weapon range/damage.
`sync_from_host` copies them; `overlay_gameworld_shadow` last-writes path
waypoints, production queue head, secondary weapon, and has_mine onto
presentation. Fail-closed: not full multi-item production queue / garrison ID
list authority.

### Legacy render stub presentation residual (2026-07-14)

Dead `render_game_objects` / `render_selection_indicators` stubs prefer
`last_presentation_frame` identity and avoid live `get_objects`/`find_object`
dual-reads when a snapshot is installed. Production path remains
RenderPipeline + selection_renderer. Fail-closed: stubs still not active draw.

### GameWorld garrison/contain overlay residual (2026-07-14)

`Entity` carries `garrisoned_host_ids`. Shadow sync copies building garrison /
occupants and `contained_by`. `overlay_gameworld_shadow` last-writes
`contained_by`, `garrisoned_units`, `disabled`, and `veterancy` onto presentation.
Fail-closed: not full multi-door garrison AI / contain redirect matrix.

### GameWorld kind_of bits residual (2026-07-14)

`Entity.kind_of_bits` encodes host ThingTemplate KindOf flags in presentation
ORDER bit positions. Shadow sync copies bits; overlay reconstructs
`RenderableObject.kind_of` without live template dual-read. Fail-closed: not
full KindOf matrix beyond the frozen ORDER set.

### GameWorld applied_upgrade_names residual (2026-07-14)

`Entity.applied_upgrade_names` carries capped, sorted host upgrade tags.
Shadow sync copies them; overlay last-writes `RenderableObject.applied_upgrades`.
Fail-closed: not full player science/queued upgrade matrix.

### GameWorld production_queue_items residual (2026-07-14)

`Entity.production_queue_items` carries capped multi-item host production queue
entries (template/progress/total_time/cost). Overlay last-writes full
`RenderableObject.production_queue` (not head-only). Fail-closed: not full
cancel/hold/priority queue control authority.

### Presentation identity residual overlay (2026-07-14)

`overlay_gameworld_shadow` last-writes template_name, team, disguise_as_team,
object_type, is_structure/unit/mobile, can_produce, and building_type from
Entity ordinals/flags. Fail-closed: model_key/mesh_scale/fow still freeze-path.

### GameWorld model_key/mesh_scale residual (2026-07-14)

`Entity.model_key` / `mesh_scale` carry host template mesh resolve residual.
Shadow sync uses `mesh_asset_resolve` helpers; overlay last-writes presentation
mesh identity. Fail-closed: not full bone/animation draw-scale matrix; FOW still
freeze-path.

### GameWorld FOW/ground residual (2026-07-14)

`Entity` carries FOW alpha/explored/falloff and ground_height residual. Shadow
sync samples host FOW bridge + terrain height; overlay last-writes presentation
`fow_visibility` / `ground_height`. Fail-closed: not full shroud cell matrix
authority.

### Defeat/alliance presentation-only residual (2026-07-14)

When `last_presentation_frame` is installed, defeat HUD and alliance radar team
resolve from presentation roster only. Live `get_player` is boot residual when
no frame is set. Fail-closed: roster miss yields id-only defeat log.

### GameWorld engine_bridged residual (2026-07-14)

`Entity.engine_bridged` mirrors host `engine_object_id.is_some()`. Overlay
last-writes `RenderableObject.engine_bridged` so the unit mesh pass can skip
double-draw without live dual-read. Fail-closed: not full ObjectFactory bridge
authority.

### Selection/attack presentation-only residual (2026-07-14)

Control-group, Tab, similar, box-select, double-tap centroid, and attack-click
team/identity resolve from `PresentationFrame` when installed. Live
`get_player` / `find_object` / `get_objects` remain boot residual only.
Fail-closed: not full WND widget selection parity.

### Render execute None honesty residual (2026-07-14)

Engine passes `game_logic: None` into `RenderPipeline::execute` when
`last_presentation_frame` is installed. Live `get_template` / transform collect
is boot residual only. Fail-closed: mesh asset filesystem resolve still outside
snapshot.

### Presentation transport/display residual (2026-07-14)

`RenderableObject` carries battle-bus/technical/combat-cycle/tunnel/chinook,
max_transport, overlord bunker capacity, passengers_allowed_to_fire, and
display_name. Overlay last-writes from Entity residual. Fail-closed: not full
contain redirect / multi-door transport AI matrix.

### Load-screen presentation roster residual (2026-07-14)

`load_screen_init_context` prefers `PresentationFrame` player roster when
installed; live `get_player` is boot/menu residual only. Fail-closed: not full
multi-slot LAN/skirmish load-screen parity from presentation alone.

### Presentation weapon stats residual (2026-07-14)

`RenderableObject` carries primary weapon min_range/reload/ammo/air-ground/
projectile_speed plus armed_riders and player weapon-set upgrade flags. Freeze
and overlay last-write from Entity residual. Fail-closed: not full multi-slot
weapon set / clip reload state machine.

### Presentation movement/target residual (2026-07-14)

`RenderableObject` carries target_location, guard_target, using_ability,
airborne_target, move_max_speed, velocity, and ai_state_ordinal. Freeze +
overlay last-write from Entity residual. Fail-closed: not full pathfinding
replan authority.

### Presentation path_len/occupant residual (2026-07-14)

`RenderableObject` carries path_len, path_index, and occupant_count. Freeze +
overlay last-write from Entity residual. Presentation shell documents Eva via
`update_post_draw_ui` without dual input/audio ownership. Fail-closed: not full
path replan / contain capacity matrix.

### Presentation audio SFX residual (2026-07-14)

`play_sound_effect` queues host `AudioEventRequest` when a presentation frame is
installed (UnitSelect/UnitCommand/…). Synthetic rodio tones remain boot residual
only. `MoveOrdered` maps to `UnitMove` in `apply_events_to_audio`. Fail-closed:
not Miles spatial device parity.

### Same-frame presentation audio process residual (2026-07-14)

After `PresentationFrame::apply_events_to_audio`, engine calls
`GameLogic::process_audio_events` so presentation-queued SFX drain same frame
(not delayed to next host tick). Fail-closed: not Miles device spatial parity.

### Presentation particle client mirror residual (2026-07-14)

`PresentationFrame::apply_particle_systems_to_client` backfills GameClient
ParticleSystemManager for active systems missing `client_system_id` and for
`ParticleSystemSpawned` events. Engine invokes it same-frame after audio drain.
Fail-closed: not full W3D GPU particle parity.

### Presentation victory residual (2026-07-14)

Engine builds `PresentationFrame` via `build_with_victory` (single evaluate) and
prefers `pres.match_over` / Victory event for end-of-match UI. Live
`evaluate_victory_condition` is boot residual only when no frame is installed.
Fail-closed: VictorySummary stats tables still host-built in show_victory_screen.

### Presentation VictorySummary residual (2026-07-14)

`PresentationFrame.victory_summary` freezes host `build_victory_summary` at
evaluate time. `show_victory_screen` prefers that residual; live rebuild is boot
residual only when no frame summary exists. Fail-closed: not live scoreboard
re-aggregate after post-match object churn.

### Presentation shell input device poll residual (2026-07-14)

`GameClient::update_presentation_shell` calls `update_input` to advance client
keyboard/mouse device state machines (C++ update residual). Main still owns OS
`WindowEvent` → gameplay command translation and sole 3D draw. Fail-closed: not
full `GameClient::update` (no audio device dual-own, no `draw_display`).

### Presentation shell client audio residual (2026-07-14)

`GameClient::update_presentation_shell` drains client audio/music/speech via
`update_audio` (C++ update residual). Distinct from Main
`GameLogic::process_audio_events` / presentation SFX residual. Fail-closed: not
full `GameClient::update` (`draw_display` stays Main RenderPipeline-only;
startup movies remain Main-owned).

### Presentation FOW drawable shroud residual (2026-07-14)

Main applies frozen `PresentationFrame` unit FOW to GameClient drawables via
`apply_presentation_shroud_to_drawables` before the presentation shell tick
(C++ Fogged|Shrouded → fully obscured). No live OBJECT_REGISTRY shroud bind.
Fail-closed: not sole GameWorld authority; RenderPipeline may still shade via
presentation alpha independently.

### Presentation alliance local_player residual (2026-07-14)

Alliance notification path prefers `PresentationFrame.local_player_id` when a
frame is installed; live `GameLogic::local_player_id` is boot residual only.
Fail-closed: alliance event source remains host `take_alliance_events`.

### Presentation camera residual (2026-07-14)

InGame `apply_pending_script_camera_requests` prefers frozen `PresentationFrame`
camera fields (focus/zoom/pitch/rotate/look/slave/shakers/screen_shakes) then
drains live `take_*` queues without double-apply. Live take path remains
boot/menu residual. Fail-closed: ease curves not frozen on frame (duration-only);
camera follow prefers presentation freeze (boot residual only).

### Presentation popup/music/fps residual (2026-07-14)

`PresentationPopupMessage` freezes pause/pause_music flags. InGame prefers
presentation popup + `pending_music_stop` + `script_fps_limit`, then drains live
`take_*` queues. Live takes remain boot residual. Fail-closed: movie playback
path not fully presentation-owned yet.

### Presentation script message/movie residual (2026-07-14)

HUD script messages prefer `PresentationFrame.new_script_messages` then drain
live `take_new_script_messages`. Script/radar movies apply from presentation
via GameClient display helpers, then `take_pending_movie*`. Runtime-host status
prefers presentation `match_over`/`victory_label`. Fail-closed: not full BINK
playback parity; boot path still plays movies when no frame.

### Presentation play time residual (2026-07-14)

`PresentationFrame.total_play_time_seconds` freezes host sim clock. UI
`current_game_time` prefers presentation (apply_to_ui_state + engine overwrite).
Live `get_total_play_time` is boot residual only.

### Presentation defeat/save-info residual (2026-07-14)

`build_with_victory` freezes `defeated_player_ids` from `peek_defeat_events`.
Engine defeat broadcast prefers presentation then drains live take.
`build_save_info` prefers presentation map_name, play_time, and local_team.
Fail-closed: difficulty still live host; not sole GameWorld authority.

### Presentation alliance events residual (2026-07-14)

`build_with_victory` freezes `alliance_events` via `peek_alliance_events`.
Engine alliance broadcast prefers presentation then drains live take.
Fail-closed: not sole GameWorld authority.

### Presentation difficulty/game_mode residual (2026-07-14)

`PresentationFrame` freezes `ai_difficulty` and `game_mode`. Save-info,
restart-mission, and runtime-host map status prefer presentation when
installed. Live host reads remain boot residual only.

### Presentation menu shell residual (2026-07-14)

Menu shell-map tick prefers `PresentationFrame.fow_shell_bypass` when true;
stale InGame frames fall through to live `isInShellGame`. Shell script FPS
prefers presentation when shell frame installed. Fail-closed: not sole
GameWorld authority; live path remains when no affirming shell frame.

### Presentation game_mode helper residual (2026-07-14)

`presentation_or_live_game_mode` centralizes freeze preference for load-screen
init, loading overlay, quick-save/load gates, restart, and save load-screen
prep. Live `GameLogic::game_mode` remains boot residual only.

### Presentation iconic game_mode residual (2026-07-14)

Minimized/iconic keep-alive uses `presentation_or_live_game_mode` instead of
live `GameLogic::game_mode`. Fail-closed: still not sole GameWorld authority.

### Presentation load-screen roster residual (2026-07-14)

Load-screen init expands slots from full `PresentationFrame.players` when
installed (not local-only). Live `get_player` remains boot residual.
`is_ai` frozen from host AI manager membership on `PresentationPlayerInfo`.

### Presentation player color residual (2026-07-14)

`PresentationPlayerInfo.color_rgb` freezes host skirmish/UI color. Load-screen
slots pack `apparent_text_color` (0x00RRGGBB). `apparent_color` stays None
(multiplayer color index not frozen). Fail-closed: not sole GameWorld authority.

### Presentation cinematic letterbox residual (2026-07-14)

Main applies `PresentationFrame.cinematic_letterbox` to GameClient
`GraphicsDisplay::enable_letter_box` before the presentation shell tick.
Fail-closed: not full GameClient::update / draw_display dual-own; cinematic
text/military caption remain UI-state projection only.

### Presentation military caption residual (2026-07-14)

`PresentationFrame` freezes `military_caption_remaining_ms` from host expiry.
Main applies caption text+duration to GameClient InGameUI via
`apply_presentation_military_caption`. Cinematic text also pushes InGameUI HUD
messages via `apply_presentation_cinematic_text` (anti-spam on text change).
Fail-closed: not sole GameWorld authority.

### Presentation cinematic text residual (2026-07-14)

Main applies `PresentationFrame.cinematic_text` to GameClient InGameUI HUD
messages (C++ display_cinematic_text → message). Anti-spam on text change.
Fail-closed: remaining_ms frozen but not yet used for timed HUD expiry.

### Presentation camera follow residual (2026-07-14)

`PresentationFrame.camera_follow_position` freezes host follow-object pose via
`peek_camera_follow_target_position`. InGame camera apply prefers presentation;
live `camera_follow_target_position` is boot residual only.

### Presentation timers/cameo/superweapon residual (2026-07-14)

`apply_to_ui_state` projects frozen `named_timers`, `named_timer_display_shown`,
`cameo_flash`, `superweapon_display_enabled`, and `superweapon_hidden_objects`
onto GameUIState. Fail-closed: not sole GameWorld authority; control-bar cameo
flash art still may re-read host command sets.

### AIPlayer update_with_frame C++ phase order (2026-07-14)

`gamelogic` `AIPlayer::update_with_frame` now follows C++ `AIPlayer::update`
order: doBaseBuilding → checkReadyTeams → checkQueuedTeams → doTeamBuilding →
doUpgradesAndSkills → updateBridgeRepair. `process_attack_decisions` remains a
host residual after that block (not in C++ AIPlayer::update).

### checkReadyTeams / checkQueuedTeams C++ parity (2026-07-14)

Compared `GeneralsMD/.../AI/AIPlayer.cpp` to `gamelogic` `AIPlayer`:

- `update_with_frame` phase order matches C++ `AIPlayer::update`.
- `check_ready_teams` now activates ready-queue teams on all-idle / executeActions
  script / 60s timeout (was only promoting build→ready).
- `check_queued_teams` ports build-time expiry (min-built→ready else disband),
  all-built prepend to ready, and any-idle productionCondition action execute.
- `is_minimum_built` counts in-progress factory (+1) like C++.
- `are_builds_complete` is true only when no factory assigned (C++).
- Reinforcement `join_team_reinforcement` residual ports `AIUpdateInterface::joinTeam`
  catch-up move (full state-match residual remains).

Fail-closed: Main host AI (`Main/src/ai.rs`) is still a separate simplified loop;
not sole GameWorld authority.

### doBaseBuilding / doTeamBuilding delay parity (2026-07-14)

Compared C++ `AIPlayer::doBaseBuilding` / `doTeamBuilding` to Rust:

- `do_base_building`: structureTimer→ready; `buildDelay` throttles `process_base_building`
  and defaults to `2 * LOGICFRAMES_PER_SECOND` (C++).
- `do_team_building`: teamTimer→ready; on `teamDelay==0` always `queue_units()`, then
  `process_team_building` if ready; sets `teamDelay = 5 * LOGICFRAMES_PER_SECOND` (C++).
- `process_team_building` is now selectTeamToBuild + queueUnits (not a recurse into do_team).
- `update_with_frame` always calls do_* in C++ order; timers live inside do_* (no double-decrement).

Fail-closed: process_base_building body still simplified vs full C++ rebuild/dozer path;
Main host AI still separate.

### processBaseBuilding rebuild/timer arm (2026-07-14)

`AIPlayer::process_base_building` now walks the player build list like C++
`processBaseBuilding`: clears destroyed/captured IDs, honors
`rebuild_delay_seconds * LOGICFRAMES_PER_SECOND`, requires a dozer (queues one if
missing), starts at most one structure per call, and arms `structure_timer` with
AIData poor/wealthy structure mods (`timer / mod`). Full legal-place wiggle and
dozer `aiResumeConstruction` remain residual.

### selectTeamToBuild hiPri/random (2026-07-14)

Compared C++ `AIPlayer::selectTeamToBuild` to Rust:

- Collect `isAGoodIdeaToBuildTeam` candidates and track hiPri.
- Call `selectTeamToReinforce(hiPri)` before starting a new team.
- Random-pick among hiPri set via `game_logic_random_value` (C++ GameLogicRandomValue).
- `buildSpecificAITeam(..., false)` then arm `teamTimer` with AIData team poor/wealthy mods.
- `isAGoodIdeaToBuildTeam` uses `isPossibleToBuildTeam(..., requireIdleFactory=true)`.

Fail-closed: production-condition script eval still residual; Main host AI still separate.

### selectTeamToReinforce auto unit (2026-07-14)

Compared C++ `AIPlayer::selectTeamToReinforce` to Rust:

- Only `automaticallyReinforce` prototypes with priority **above** minPriority.
- Skip prototypes already in the build queue.
- Pick live team instance missing units (count < maxUnits) with an **idle** factory.
- Prepend single required work order; try `tryToRecruit` then `startTraining`.
- `teamDelay = 0` shortcut after queueing (C++).

Fail-closed: homeLocation origin residual when team has no members; production
condition scripts still residual.

### evaluateProductionCondition (2026-07-14)

Ported C++ `TeamPrototype::evaluateProductionCondition` (Team.cpp) to Rust:

- Empty / missing script → `always_false` cache, return false.
- Difficulty gate via script easy/normal/hard flags vs controlling player difficulty.
- Delay-eval frame honor + `ScriptEngine::evaluateConditions` with controlling player.
- `isAGoodIdeaToBuildTeam` now calls this first (C++ order).

Fail-closed: full OrCondition graph coverage depends on ScriptEngine evaluator depth;
Main host AI still separate.

### queueUnits tryToRecruit (2026-07-14)

Compared C++ `AIPlayer::queueUnits` to Rust:

- For each waiting work order, loop `tryToRecruit` until full or none left.
- Recruited units `setTeam` + `aiMoveToPosition(home)` when base/home known, else `aiIdle`.
- Still waiting → `startTraining`; else `validateFactory`.
- Recruit radius from AIData `max_recruit_distance`.

Fail-closed: TeamPrototype homeLocation field residual (uses base center);
Main host AI still separate.

### isPossibleToBuildTeam anyIdle/avg cost (2026-07-14)

Compared C++ `AIPlayer::isPossibleToBuildTeam`:

- Every unit type needs a factory (`findFactory(..., busyOK=true)`).
- `anyIdle` if any type has an idle factory; when `requireIdleFactory` and none idle → false.
- Cost uses `(minUnits+maxUnits)/2` average × `teamResourcesToBuild`.
- Returns `(possible, notEnoughMoney)` like C++ out-param.

### startTraining queueCreateUnit (2026-07-14)

Compared C++ `AIPlayer::startTraining` / `findFactory`:

- `start_training_internal` calls `request_unique_unit_production_id` +
  `queue_unit_with_production_id` (C++ queueCreateUnit), then sets `order.factory_id`.
- Falls back to `ProductionUpdateInterface::start_production` if object queue path fails.
- `find_factory_internal` walks the player **build list** first (C++), then all objects.
- Shared `factory_candidate` skips under-construction / sold / wrong owner.

Fail-closed: BuildAssistant::isPossibleToMakeUnit residual; Main host AI separate.

### onUnitProduced teamDelay/setTeam (2026-07-14)

Compared C++ `AIPlayer::onUnitProduced`:

- Match work order by factoryID + incomplete + template equivalent.
- Increment completed, clear factoryID, setTeam on unit, reinforcementID.
- SupplyTruck force-wanting when order is resource gatherer (aiDock residual).
- Dozer: repair-dozer handoff or `buildDelay=0` + `structureTimer=1`.
- Always `teamDelay = 0` so queues re-evaluate immediately.

### buildStructureWithDozer (2026-07-14)

Compared C++ `AIPlayer::buildStructureWithDozer`:

- `findDozer` + funds via `calcCostToBuild`; queue dozer if missing.
- Spawn structure, set producer/builder, under-construction, dozer `set_build_task`.
- Stamp BuildListInfo objectID/timestamp/underConstruction + decrement rebuilds.
- `process_base_building` calls this on the first missing buildable entry (USE_DOZER).

Fail-closed: legal-place wiggle / NO_ENEMY overlap residual; Main host AI separate.

### buildStructureNow / newMap / checkForSupplyCenter (2026-07-14)

Compared C++ `AIPlayer::buildStructureNow`, `newMap`, `checkForSupplyCenter`:

- `build_structure_now_at`: inst-spawn, clear UC/Reconstructing, 100% construction,
  upgrade modules, stamp build list, `check_for_supply_center`.
- `new_map`: add placed factories to build list, `compute_center_and_radius_of_base`,
  inst-build `isInitiallyBuilt` entries else `incrementNumRebuilds`.
- `check_for_supply_center`: SupplyCenterDockUpdate → supply building + desired
  gatherers from AISideInfo + 1 freebie, currentGatherers=-1.

Fail-closed: map-property Dict (name/script/health/unsellable) residual; rally
offset residual (C++ gotOffset bug).

### queueSupplyTruck (2026-07-14)

Compared C++ `AIPlayer::queueSupplyTruck`:

- Early-out if a resource-gatherer work order is already queued.
- Walk supply-building build-list entries; skip rebuild holes / empty warehouses.
- Recount gatherers on center; reattach loose harvesters when preferred dock dead.
- Cap at 3× desired harvesters; else priority-queue one harvester via startTraining
  (first automatic freebie assigns factory without training).

Fail-closed: full template linked-list scan residual (candidate name list);
aiDock CMD_FROM_PLAYER residual.

### findDozer / queueDozer / supply safety (2026-07-14)

Compared C++ `AIPlayer::findDozer`, `queueDozer`, `isSupplySourceAttacked`,
`isSupplySourceSafe`, `isLocationSafe`, `guardSupplyCenter`:

- findDozer: skip repair dozer, ferrying workers, BUILD task; prefer idle closest;
  queueDozer when none exist.
- queueDozer: dozerInQueue gate, temp enable canBuildUnits, priority startTraining.
- isSupplySourceAttacked: 10s scan rate, player attacked frame, cash/dozer/harvester
  recent damage latch.
- isSupplySourceSafe: findSupplyCenter + isLocationSafe (safe radius + enemies).
- guardSupplyCenter: force check, attacked warehouse or find, offset toward enemy,
  aiGuardPosition.

Fail-closed: full partition filter set residual; template linked-list residual
(candidate names); AiGroup groupGuardPosition uses per-member ai_guard_position.

### computeSuperweaponTarget (2026-07-14)

Compared C++ `AIPlayer::computeSuperweaponTarget` / `getPlayerSuperweaponValue`:

- Degenerate bounds → map extent; shrink X by radius; ceil grid capped at 10.
- Random scan direction with xStart/yStart = count (not count-1) on reverse axes.
- Fine-tune preserves C++ `(x-5)` on both axes (legacy bug).
- Sneak attack: military/defenses negative; flying aircraft skip only when
  includeMilitaryUnits; CC/superweapon ×5 or /10.

### buildUpgrade / buildBySupplies / repairStructure (2026-07-14)

Compared C++ AIPlayer:

- `buildSpecificAIBuilding`: solo AI logs only (skirmish override owns real work).
- `buildUpgrade`: type/money/progress gates; walk build-list factories; command-set
  match; queueUpgrade.
- `buildBySupplies`: warehouse selection, base/enemy offset, legalize, priority
  build list + curWarehouseID.
- `repairStructure` / `updateBridgeRepair`: pristine skip, queue bound 2, 1 Hz
  timer, findDozer/queueDozer, aiRepair, complete+home move.

### findSupplyCenter / nearest-team / onStructureProduced (2026-07-14)

Compared C++ AIPlayer:

- `findSupplyCenter`: owned cash-generator proximity skip, enemy 60/40 filter,
  cash floor halving to 100.
- `buildSpecificBuildingNearestTeam`: team estimate position → legalize →
  priority build list.
- `calcClosestConstructionZoneLocation`: seed location wiggle via
  find_valid_build_location.
- Solo `buildAIBaseDefense*` stubs (skirmish overrides).
- `onStructureProduced`: build-list match, clear UC + upgrades, supply stamp,
  rebuild-hole retarget residual.

### buildSpecificAITeam / recruitSpecificAITeam (2026-07-14)

Compared C++ AIPlayer:

- `buildSpecificAITeam`: canBuildUnits, singleton+priority, isPossibleToBuildTeam
  (money-only still queues), optional then required work orders, createInactiveTeam,
  priority prepend, teamDelay=0.
- `recruitSpecificAITeam`: createInactiveTeam, tryToRecruit to max, MoveTo home,
  ready-queue if any else disband non-singleton.
- Work-order helper matches optional/required split.

### AISkirmishPlayer base defense / newMap (2026-07-14)

Compared C++ AISkirmishPlayer:

- `buildAIBaseDefenseStructure`: approach path offset, alternating angles,
  legalize, `addToPriorityBuildList` (not generic building queue).
- `newMap`: side build list + `adjustBuildList`, compute base center, initiallyBuilt
  via `buildStructureNow` else `incrementNumRebuilds` (does not call AIPlayer::newMap).

### AISkirmishPlayer processBaseBuilding dozer (2026-07-14)

Compared C++ USE_DOZER path:

- Missing dozer on UC buildings → queueDozer + findDozer + aiResumeConstruction.
- Power plants exclude CASH_GENERATOR; force power when underpowered.
- Selected build uses `buildStructureWithDozer` (not priority-mark only).
- On success: arm structureSeconds timer with wealth mods.

### AISkirmishPlayer selectTeamToBuild delegation (2026-07-14)

C++ skirmish `selectTeamToBuild`/`selectTeamToReinforce`/`isAGoodIdeaToBuildTeam`
delegate to AIPlayer. Rust now matches:

- no skirmish-only enemy scoring override of team pick
- isAGoodIdea uses production condition + max + queue + idle factory
- processTeamBuilding: select then queueUnits (counter-unit residual analysis only)

### AISkirmishPlayer update phase order (2026-07-14)

C++ `AISkirmishPlayer::update` calls `AIPlayer::update` with virtual overrides:

doBaseBuilding → checkReadyTeams → checkQueuedTeams → doTeamBuilding →
doUpgradesAndSkills → updateBridgeRepair.

Skirmish doBase/doTeam tick structure/team timers, clamp to 3s max, and throttle
process* via 2s delays (matching AISkirmishPlayer.cpp).



ControlBar execute/cancel falls back to THE_MESSAGE_STREAM (QueueUnitCreate/DoSpecialPower/Cancel*) when OBJECT_REGISTRY is empty.

Beacon ControlBar residual prefers presentation command-set freeze when OBJECT_REGISTRY is empty.

Multi-select ControlBar rebuild prefers presentation_command_set_names before OBJECT_REGISTRY.

ControlBar structure inventory prefers presentation_max_garrison residual when OBJECT_REGISTRY is empty.

GameClient drawable xfer load does not require OBJECT_REGISTRY; dual-world bind is residual only.

GameClient host render update ticks local drawable_map only when OBJECT_REGISTRY is empty.

Under GENERALS_GAMEWORLD_PRODUCTION_AUTHORITY (default on), GameWorld ticks production queue progress; host only exit-delay + complete/spawn after writeback.

Production sole-tick applies host `power_factor` residual (energy shortfall clamp) via progress log.

Host skips production progress advance only when `gameworld_production_sole_tick_enabled()` (authority + shadow session); shadow-off falls back to host `update_production`.

Under CONSTRUCTION_AUTHORITY+shadow, GameWorld sole-ticks construction_percent via logged effective_rate (dozers×power×1/build_time); host completes at 1.0 after writeback. Sell deconstruction remains host-advanced.

`executable_smoke.host_vertical_slice_ok`: WND start + InGame + select/move + construct + train + host_ok. Still not `playable_claim` (full retail WND tree).
Team/Player dual-world bulk walks early-out when OBJECT_REGISTRY is empty (host path).

Dual-world OBJECT_REGISTRY empty peels (host path): Team/Player bulk, InGameUI pick/select, selection_xlat/translators, action_manager, victory progress fail-closed (0.0), script named-cache/difficulty bonus.

More empty-registry peels: crate AI supply/hole, async AI snapshot, stealth detector, helpers TOD/path, script conditions/executor bulk actions.

Under GENERALS_GAMEWORLD_SPECIAL_POWER_AUTHORITY+shadow (default on), GameWorld sole-ticks object SP cooldown remaining (respecting host disabled freeze); host skips advance and writeback last-writes ready/remaining.

Superweapon/strike residual uses `take_damage_from_immediate` so host HP mutates even under DAMAGE_AUTHORITY (combat fire still defers HP to GameWorld writeback).

## Historical authority-switch runbook (hq-48k, 2026-08-16)

C++ has one `TheGameLogic` store. At this stage, the host `GameLogic` became
the sole default writer. `GameWorldShadow` still ran by default as an
observer, and the last-writer `*_AUTHORITY` flags defaulted to off.

| Step | Production truth | Opt-in / rollback |
|------|------------------|-------------------|
| 0 | Shadow session default **on** (observe mirror) | `GENERALS_GAMEWORLD_SHADOW=0` |
| 1 | Last-writer `*_AUTHORITY` flags default **off** | `=1` per channel |
| 2 | Host `update_movement` / production / construction / SP integrate | last-writer `=1` skips host integrate |
| 3 | Dual crate tick **removed**. `dual_tick_policy()` is always `AuthorityOnly`. | — |
| 4 | `GENERALS_BRIDGE_ENGINE_OBJECTS` stays opt-in | — |

Fail-closed: do not treat GameWorld writeback as live HP/pose/cash unless the
matching `*_AUTHORITY=1` is set. hq-48k / hq-79qs superseded by this host-as-C++-GameLogic cutover.

## Reviewed device substitutions (platform) — 2026-09-01 (hq-cc2zh)

The port charter machine-registers exactly one deviation: `directx_to_wgpu`
(`ALLOWED_DEVIATIONS` in `Code/Main/scripts/generate_port_provenance.py`). Four
device-layer substitutions beyond it are reviewed here — C++ original, Rust
replacement, reason, honest parity status. These are provenance claims only:
none of the placeholder files may be listed as reviewed symbol-parity
destinations in `PORT_PROVENANCE_REVIEWED.json` (an ownership record requires
assigning every C++ symbol occurrence to a live Rust implementation, which
these stubs cannot do).

### Bink video — placeholder-only (movies do not render)

- C++ original: `GeneralsMD/Code/GameEngineDevice/Source/VideoDevice/Bink/BinkVideoPlayer.cpp` (416 lines) + `Include/VideoDevice/Bink/BinkVideoPlayer.h` (111 lines). RAD Bink SDK; Windows/DirectX-locked.
- Rust replacement: `GameEngineDevice/src/VideoDevice/Bink/bink_video_player.rs` (829 lines). Real: Bink container-header parse + metadata (`:27-68` BIK/BIKi/BIK2/BIKg/BIKf/KB2* magics, 44-byte header → width/height/frames/fps/audio tracks) and playback-position plumbing (`frame_index`/`frame_count`/`frame_goto`). Placeholder: `frame_render()` writes a checkerboard pattern instead of decoding (`:147-148`, `:256`, `:317-320`).
- Reason: no Bink decoder exists as a Rust dependency; the codec is Windows-locked. Header/metadata layer is real; decompression is not.
- Parity: **placeholder**. `Main/src/cnc_game_engine/camera_drain.rs:147` is fail-closed: "not full BINK parity / playable_claim". Intro/briefing/radar movies advance metadata but never render real frames.
- **Remaining playability-facing gap: native Bink decoder integration (or asset transcode) is the open gap for retail movie playback.** The rest of the video device (VideoBuffer, stream provider, player state) is in place.

### Miles Sound System → rodio (live audio backend)

- C++ original: `GeneralsMD/Code/GameEngineDevice/Source/MilesAudioDevice/MilesAudioManager.cpp` (3366 lines) + header; Miles6 SDK (`GeneralsMD/Code/Libraries/Source/WWVegas/Miles6`) over DirectSound — Windows-locked.
- Rust replacement (live path):
  - Behavioral port: `GameEngine/Common/src/common/audio/game_audio.rs` — `AudioManager` request/playing/fading lists, `getEffectiveVolume`, music track naming, stop/fade semantics, each cited to `MilesAudioManager.cpp` line ranges; rodio output types imported at `:31`. The Common test (`common/audio/tests.rs:305-308`) asserts the prod source wires rodio (`register_rodio_playback_hook`), "Common TheAudio backend must be rodio, not Miles leftover crate".
  - Dispatch surface: `Main/src/game_logic/audio_dispatch_impl.rs` (1031 lines) resolves INI event names → files and plays them through rodio; spatial sinks in `Main/src/assets/audio.rs:13`. `Main/Cargo.toml:78` pins `rodio = "0.17"`.
  - Device adapter: `GameEngineDevice/src/miles_audio_device/miles_audio_manager.rs` (270 lines) — rodio-backed `MilesAudioManager` ("replacing the original Miles Sound System backend"); Bink sound-track hook `GameEngine/GameClient/src/bink_audio.rs`.
- Reason: Miles/DirectSound are Windows-locked; rodio is the sanctioned modern stack alongside wgpu.
- Parity: **full behavioral port on a substituted backend** — playing/fading/request semantics, volume model, and dispatch match C++ logic; not claimed: Miles spatial/device-handle layer (audio residual: "Full Miles / device handle parity"; process residuals say "not Miles spatial device parity").
- Non-live scaffolds (do not credit): `GameEngineDevice/src/MilesAudioDevice/miles_audio_manager.rs` (100 lines, placeholder test) and `GameEngineDevice/src/audio/miles_audio_device.rs` (`legacy-full` feature) are not the live path.

### W3D water — real wgpu renderer; `wthree_d_water*` scaffolds are stubs

- C++ original: `GeneralsMD/Code/GameEngineDevice/Source/W3DDevice/GameClient/Water/W3DWater.cpp` (3490 lines; DX8 wave.vso/wave.pso shaders) + `W3DWaterTracks.cpp` (1296 lines) + `GameEngine/Source/GameClient/Water.cpp` (110 lines; settings/INI surface).
- Rust replacement (real, wgpu — within `directx_to_wgpu`): `GameEngineDevice/src/W3DDevice/GameClient/Water/water_renderer.rs` (1184 lines; `WaterRenderer` matches `WaterRenderObjClass::init`, `water_shader.wgsl` ports wave.vso/wave.pso), `Water/water_tracks.rs` (682 lines; `WaterTracksSystem`), `Water/water_config.rs` (Water.h/Water.cpp/INIWater.cpp settings), GameClient surface `GameEngine/GameClient/src/terrain/water.rs` re-exported by `GameClient/src/water.rs`.
- Flagged stubs (reviewed as deviations, not ports): `Water/wthree_d_water.rs` (123 lines), `W3DDevice/GameClient/wthree_d_water.rs` (72 lines), `Water/wthree_d_water_tracks.rs` (122 lines) — their `process(Vec<u8>)` API corresponds to no C++ `W3DWater` method; not wired to the live water path.
- Parity: **renderer real (wgpu, in-charter); the literal `W3DWater` class scaffold is placeholder-only** and stays uncredited.

### W3DControlBar — stub; live ControlBar is the WND surface

- C++ original: `GeneralsMD/Code/GameEngineDevice/Source/W3DDevice/GameClient/GUI/GUICallbacks/W3DControlBar.cpp` (1004 lines) — GameWindow draw callbacks (`W3DCameoMovieDraw`, `W3DLeftHUDDraw`, `W3DRightHUDDraw`, `W3DPowerDraw`, `W3DCommandBar*Draw`).
- Rust replacement: `GameEngineDevice/src/W3DDevice/GameClient/GUI/GUICallbacks/wthree_d_control_bar.rs` (121 lines). Its own `PARITY_NOTE` (`:36-45`) states the stub `process()` API corresponds to no C++ method and lists full-port requirements (GameWindow callback system, Display primitives, InGameUI integration).
- Parity: **placeholder**. Live control-bar presentation flows through the WND window-manager / GameClient GUI surface (gate honesty: `control_bar_layout_ok`, `control_bar_window_loaded`), not this file.

Fail-closed summary: Bink movies and W3DControlBar draw callbacks are placeholder
surfaces; water has a real wgpu renderer with the `W3DWater` class scaffold
uncredited; audio is a real rodio-backed port without Miles spatial/device
parity. Registering dedicated deviation ids in `ALLOWED_DEVIATIONS` is
deliberately not done until an ownership record needs to cite one.

## Explicit hit inputs, controlled poses and native helper ownership (2026-10-05)

Main synchronous combat now owns a DamageHitContext per impact. Source template,
ObjectId, veterancy and position are captured before the victim mutable borrow for
pre-damage consumers; existing CombatSystem splash victims borrow one capture.
Ordinary direct/ground owned damage refreshes source facts after credit/onDie for
armor FX, as explained below. Authored status is the original ObjectStatusTypes
enum. No current-hit publication, implicit consumption or clear guard remains:
HIVE_SHOOTER_XZ, PENDING_DAMAGE_STATUS and DAMAGE_FX_SOURCE are removed. The impact
frame reaches every armor-FX dispatch and current default direct/ground/bunker
producer. Healing, ignition and body-state OCL dispatch receive the same explicit
source at their original synchronous phase. Standalone generic operations receive
None. The captured driving source pose replaces an ambient native-object lookup;
this avoids cross-world ID resolution and metadata clones per splash victim.

C++ DamageInfoInput, ActiveBody, DamageFX and HiveStructureBody are the behavioral
contracts. New regressions expose first-alive instead of closest-slave targeting
and ambient-clock FX throttling. Parsed DamageStatusType NONE is authoritative;
the known Avenger fallback definition explicitly authors FAERIE_FIRE, as retail
Weapon.ini does. Generic clock wrappers, damage/output TLS queues, global rule/FX
catalogs and native per-hit callbacks remain separate dependencies.

Main Object has one pose authority: private Thing's transform. The public duplicate
position and mutable Thing access are removed. Read facts via thing(); shape/rule
edits use named operations. Position and matrix changes preserve the complete basis
and invoke the same integer trigger, terrain-tree and partition reactions. Physics
translation uses this path before shock-up continuation. Current WorldSnapshot23
wire is unchanged. Raw Thing keeps its seven-field serde order and reconstructs
caches without notifications; removing raw Object's redundant field deliberately
retires its older unversioned binary layout, which current disk saves do not use.
This establishes pose invariants, not invariant enforcement for every public Object
health/status field or complete multi-match isolation.

The optional GameWorld entity preview directly owns eight concrete helper variants;
no runtime helper alias/Clone escapes. Metadata remains cloneable. Eight Arc/Mutex
pairs per fully enabled preview object disappear. This graph is inert and default
off; canonical native ModuleEntry/body/AI bindings retain genuine shared aliases.
No default-gameplay lock reduction or helper Xfer completeness is implied.

Canonical native map health changes now loan the existing body's pure mutation
phase and release that guard before reacting on the supplied Object. Max precedes
initial percent with C++ SAME_CURRENTHEALTH policy, fresh cap checks, derived floors
and the original construction/visual/dead-bit timing. The same body is retained;
Xfer and CRC fields are unchanged. Native per-hit phases still require a larger
ordered owner migration and cannot simply defer all callbacks to the tick end.

Script census projects its nonempty roster under one existing trigger guard and
releases it before publication/callbacks. Camera effects take five focus families
under one existing notification guard at each existing action boundary, preserving
family order and later-action visibility. These reduce acquisitions, retaining real
shared-handler synchronization. Empty census takes no trigger guard. No measured
FPS, full-game fidelity or fewer-than-50-lock claim follows from these changes.

### Explicit impact scope

Weapon-aware synchronous direct, ground and bunker paths carry parsed status as
ObjectStatusTypes. Existing projectile DamageEvent records do not retain weapon
or status metadata, so their current resolution path intentionally receives no
status input. At impact resolution, source metadata is captured from the driving
world's live Object; splash reuses that capture for its victim loop. It is not a
launch-time frozen pose, and retained snapshot metadata does not establish full
native callback or rule/catalog isolation. Generic source-free hits retain None,
including regular-veterancy FX and the existing first-alive Hive fallback.

### Native exit queries and immutable upgrade catalog identity

Native Object exit queries return a locally owned ExitInterfaceHandle with a
closed Module/Behavior/Contain source. Four successful query branches no longer
allocate an extra Arc/Mutex around an immutable descriptor. Operations continue
to borrow the same installed runtime under its genuine guard; source selection,
reservation order, failure policy and module Xfer are unchanged. Retained query
identity survives cache replacement. This is an intentional Rust API migration,
not a neutral file split or completion of native module/body ownership.

UpgradeCenter indexes immutable definitions by their exact authored names.
Name lookup no longer discovers the caller's thread-local numeric namespace;
registration/reparse cannot overwrite a different rule with the same foreign key.
One canonical definition remains shared by the index and ordered list. Mask
allocation, constructor/parser key calls, installed metadata and Xfer stay intact.
The numeric compatibility lookup retains C++ first-matching list order. An absent
name query deliberately no longer interns a name, so later numeric allocations
can differ from C++'s process-global lookup side effect. Numeric cross-namespace
identity and the remaining ambient definition providers are still separate gaps.

The current disk format still saves position/yaw, including before this pose
migration; it does not yet preserve a tilted matrix basis. Unadmitted ordinary
Object clones retain their source weak trigger attachment; admission explicitly
rebinds it and raw deserialization stays detached. Neither fact is a new claim of
complete save continuation or unrestricted clone isolation.

The lifecycle envelope omission audit now identifies ten actual unencoded fields,
including transfer/subdual inputs and prior health. Correcting its stale audit
expectations does not credit those fields as persisted. Their original Xfer and
real phase-boundary continuation are tracked separately from current save gates.

### Owned synchronous ordinary damage phases (2026-10-05)

C++ ActiveBody.cpp585–653 runs damage/body-state callbacks and fear before eligible
kill credit, then onDie, then DamageFX.cpp63/87 reads the source's current rank.
The Main ordinary direct and ground branches now follow those explicit phases.
An owned, non-Clone DamageApplication is consumed synchronously: mutate victim,
release its borrow, award through the existing once-only enemy/construction/XP-sink
gates, run death while the victim remains installed, observe the actual source
again, and complete FX. Nothing waits for the next tick or uses a current-hit slot.
Retarget position/team observations remain after body callbacks and before onDie.
The unused kill-XP parameter and result copy were removed; actual scoring always
reads the authoritative victim through the existing owner.

Ordinary repulsor work follows armor FX. Undead second life follows first-life
armor FX and restores final healthy body/model state. A bridge's true lethal phase
now receives credit/onDie, while its existing final false result still suppresses
this caller's retarget branch. The current second-life helper emits StartUndeath
FX before its healthy model refresh; complete healthy-transition/effect-order parity
remains unverified. No new snapshot fields, raw pointer, mutex or TLS is added.

Accepted parsed direct attacks reproduce the old promotion-dependent FX/list
and throttle discrepancy. The initial ground witness stopped at a separate
double-ammo assertion, so it provides no ground FX-specific OLD evidence.
Nonlethal, no-promotion, XP-sink and allied forced-kill controls retain their
distinct contracts. Standalone Object wrappers immediately
finish without a world kill-credit owner. Specialized Complete branches retain
their prior effects. CombatSystem projectile direct/splash and other residual hit
producers still need the same per-victim owner seam; batching tails after all hits
would change C++ visibility/order and is not an accepted substitute.

Actual Avenger primary attacks also honor the admitted status enum instead of
manufacturing paint from source class. NONE/another status cannot become FAERIE_FIRE.
The retained FAERIE branch still has a fixed six-frame duration and bypasses generic
armor/bookkeeping/FX; its factory numeric override and zero-duration fallback seed
admission remain separate authored-flow gaps.

### One finalizer for an accepted ground shot (2026-10-05)

C++ Weapon.cpp2692–2703 sends both Object and position targets through the same
privateFireWeapon. Its accepted-shot bookkeeping consumes one round and advances
one barrel at2617–2623. Main's ground branch duplicated the common successful-shot
finalizer, consuming two rounds and publishing two accepted cues. A new actual
empty-ground command regression fails on the old code at ammo6 rather than7 from
a clip of8, independently of victim damage or promotion.

The ground branch now leaves ammo, automatic reload, temporary-slot unlocking,
stealth disruption and accepted cue/barrel recording to the existing common
finalizer. Ground-specific max-shot and target/force/AI/turret cleanup retain their
existing boundary and order. The common finalizer captures the actual fired slot
and pre-advance barrel before consuming ammo. This bounded correction adds no
state or synchronization. Full original fire-template effect ordering, generic
max-shot scheduling and native Weapon ownership remain separate contracts.

## Render asset owner (hq-8d70a)

The engine binds its application AssetManager to its RenderPipeline after
asset initialization. The forward pass, model prewarm, render-model loads,
native Draw pose loans, animation bindings and cache-only HLOD collection
use that retained owner; construction does not publish it. Model cache
precedence and deferred loading remain unchanged. C++ reference points are
WW3DAssetManager::Create_Render_Obj (assetmgr.cpp:720-762),
HLodClass aggregate construction (hlod.cpp:990-1005), and
W3DAssetManager::Get_Texture (W3DAssetManager.cpp:127-225). Authored
condition and transition selection follows W3DModelDraw.cpp:1684-1688,
2091-2095 and 2887-2955; W3DTreeDraw.cpp:61-63 parses ModelName.

The engine also binds that owner to the initial and candidate GameLogic.
Placement, fallback-template model selection, shadow observation and the
presentation model/condition/transition consumers use that receiving owner
rather than selecting an ambient manager. Presentation frames retain the owner
for the existing late compatibility lookups; this is not yet a fully frozen
asset-content snapshot. The interleaved same-object-name frame regression
exercises differing authored model mappings. An ignored native-WGPU receiver
regression uses two real same-name W3D files, interleaves actual GameClient
admission and camera-pose reads, and checks both managers' and renderers' caches,
including a resident-model-over-disk-change case. The new regression and
native/WASM and save/load gates remain unexecuted for hq-8d70a.

## Supply delivery ownership

Supply production visits the receiving player's ordered build ledger and issues
each eligible dock command in order, updating its gatherer count before the
command. Core delivery receives its world and player explicitly and releases
the player lock for the callback. Main retains the ledger on its per-player AI
and includes it in world snapshots. C++ reference: AIPlayer.cpp:1024–1095.
The Core linked-list cursor uses transient per-player node identities and follows
the current node's live successor after a callback. Removing that current node
returns an error; C++ dereferences the removed node and has undefined behavior.
Supply-center selection uses only an acquired AI enemy, and an enemy without
structures has origin bounds (AIPlayer.cpp:2156–2212). Demand-driven enemy
acquisition and reentrant AI roster access remain unresolved.

## Terrain lighting

The receiving terrain visual admits its client's point lights for terrain and
road bakes. Sea-water vertices use the authored transparent diffuse directly,
as in W3DWater.cpp:656–668. Scene-light advancement still needs a receiving
render-phase owner: the current presentation snapshot precedes the client
effect update, and paused or gated paths can skip that update.

## Bridge restoration identity

Saved bridge bindings use the map bridge index or the placed landmark's map
object index, not the layer or geometric center. Overflow spans sharing Ground
do not bind or deactivate a reserved path layer. C++ references: AIPathfind.cpp
`addBridge`, TerrainLogic bridge admission and deletion, and BridgeBehavior
`xfer`. Slot 15 follows the coupled wall/bridge allocation and classification
lifecycle; flight queries borrow the receiving terrain's ordered bridge list.

## Spawned-unit attack dispatch

Player group object attacks dispatch each owner's passenger, locked spawned
children and owner phases in order. Spawned children receive the original
force-attack admission without the passenger weapon preflight; free-will
children are not forwarded. SpawnPoint lookup borrows the receiving asset
provider, and slot occupancy uses object generations rather than shared handles.
Physical held children acquire and fire autonomously; the synthetic parent-fire
forwarding has been removed. Spawn cadence and slot occupancy survive v45 saves.

Flight-deck poses use the receiving world's pristine W3D bones; stall occupants,
healing and frame deadlines belong to that carrier. Rail dock pull and push
state belongs to the ferry and persists object IDs for rebinding to receiving
births. The authored DockStart and DockAction bones drive boarding; removal
callbacks reopen an emptied rail dock. Dock positions and queue state are owned
by each ferry; catapult particles retain the full pristine creation-bone
transform, including carrier tilt.

ImmortalBody's health floor applies to ordinary internal health changes as well
as damage. This keeps an initially empty, aggregate-health Angry Mob alive
until its authored SpawnBehavior creates its members.

Possible-destination adjustment resolves the queried object and its current
ignore/aircraft context from the receiving world. Idle object updates precede
queued path requests, so an idle victim may replace an earlier goal reservation
before the attack fallback runs. Core dozer ownership remains a separate gap.

Standalone save/replay managers belong to their session rather than a process
singleton. The unused process-wide attachment listener registry was removed;
the renderer still drains and traces attachment records in emission order.

Projectile flights retain the receiving match's authored collision geometry at
launch. Structure interception checks vertical overlap against the receiving
building's current geometry; the flight's geometry survives snapshots. The
remaining horizontal structure check is still an approximation, and flights
without an admitted geometry retain the previous interception behavior.

An accepted shot with an authored idle-reload delay arms its firing owner's
deadline even when all finite clips are full. A zero-delay shot preserves that
deadline, and expiry reloads the receiving owner's clips.

Profiler timing blocks borrow their session's clock cache for their entire
lifetime. Safe callers cannot move or destroy the session before its block
records its final timing.
Function-level profiler guards likewise borrow their session and, when active,
remain on the thread that recorded their entry.

Main's crate-death roll reads the receiving world's parsed crate definitions;
one world's cache can no longer select another world's crate. Core's separate
death callback still uses its ambient crate system and requires owner migration.

Authored force-attack-ground shots use the selected weapon's pre-attack delay
and receiving bonus before consuming ammunition. Replaced ground orders and
weapon-slot changes cancel the prior wind-up; its deadline survives snapshots.

Shockwave direction handles coincident and component-wise near-zero positions
before applying the distance taper. The receiving world's damage operation
applies the resulting impulse to its own physics object.

Terrain admission carries the receiving world's three-way-blend setting into
the map and WGPU terrain pass. Disabled blends clear the original extra indices
and flipped flags at map installation; the current setting gates each draw.

Drawable module admission uses the receiving world's static LOD, including the
original Unknown and Custom ordering, rather than another published world's
ambient setting.

Transition-damage OCL weapon nuggets use the damaged object as source and the
damage source's position as target, in authored nugget order. Their definitions
are resolved from the receiving world.

Live-client registration no longer re-enters the raw client bridge merely to
rewrite the local player ID already held by that client. The bridge itself still
needs an explicit-owner migration; its retained address is not safe across moves.

MiniGunner starting veterancy comes from the receiving template's authored
VeterancyGainCreate module and its controlling player's science, not the
object's name. Other legacy training fallbacks remain separate work.

Dumb projectile launches and retargets use the receiving target's geometry
center and the receiving partition grid's terrain-height extrema. The derived
cell cache is rebuilt on grid admission and restore; a launch visiting no grid
cell is retired, while a failed retarget detonates at the current position.

Accepted projectile delivery samples the original launcher's current pose and
velocity after fire effects, while retaining the accepted weapon barrel and
rejecting a replacement object with the same ID. Original-executable missile
impact timing remains unverified (hq-2qedt.291.1).

Main attack-path candidate checks use the receiving attacker's live footprint
rather than treating its center as a complete destination. Core's separate
pathfinder retains ambient-registry paths (hq-q7yt68).

The save popup sends confirmed host-save deletion to the receiving save manager.
It refreshes the open list only after deletion and a successful inventory read;
the separate Common save path retains its own handling.

The receiving audio manager checks an existing same-object voice before cue
limits, including delayed requests. An interrupting voice can replace it without
the limit check selecting an unrelated sound to kill.

An ECM vehicle disabler fires through its authored targeted weapon, not an
ambient proximity aura. Its separately authored missile jammer observes the
weapon-slot shot deadline and remains owned by the firing world.

Failed strict module-data parsing rolls back name keys and staged definition
changes; a successful admission retains existing module-data identities. Native
receiving admission preserves the original typed `INIError` as its source
through the module factory, template loader, and asset content boundary.

The save-description dialog disables its owning menu's actions while open.
Closing or reinitializing the cached popup restores its list and action frame
and dismisses child dialogs.

Restored projectile IDs may come from the world's object allocator rather than
the separate standalone combat cursor. Continuation retains those identities;
standalone allocation skips IDs already occupied by live flights.

The tertiary suicide command reads the firing object's selected receiving
weapon row. Other FIRE_WEAPON timing and effect behavior remains separate work.

Handled host UI clicks submit fallback audio through the receiving menu-audio
loan. Without a loan, the click is queued for that owner's later audio drain;
neither path consults the ambient audio manager.

Aircraft attack approaches sample ground height from the receiving partition
and inset the destination by the receiving pathfinding grid's cell size.

Native skirmish setup and launch conversion borrow the receiving world's
multiplayer definitions for shroud and palette selection; a launch descriptor
retains its own fog setting. Replay admission retains recorded palette indices,
including distinct night colors sharing the same day color.

Continuous-fire promotion and coast use the rule of the weapon slot that fired,
while the object retains one tracker across slot and weapon-set changes. Exact
shot deadlines still need integer-frame ownership instead of float timestamps.

Logical saves record whether their owning world admitted an authored map.
Restore rejects an unavailable authored map instead of treating it as mapless;
explicitly mapless archives retain their owned terrain data.

Stealth opacity pulse rate and phase belong to the receiving object and survive
snapshot transfer. Interleaved worlds retain separate client RNG streams;
mixed-module constructor ordering remains to be compared against C++.

Command routing borrows the receiving GameClient's host callback instead of
consulting the live-client slot. Other consumers of that raw slot remain and
must migrate before the slot's aliasing and lifetime risks are removed.

The disconnected runtime FX factory and its private ID counters were removed;
production FX dispatch continues through the tracer, ray and particle systems.
Those live effect paths still require receiving-owner migration.

Particle Cannon strikes capture each firing source's authored swath distance and
amplitude. Queued and active strikes retain those settings across save/load.
Repeated manual commands at the same coordinates remain distinct clicks;
per-frame destination replay is not treated as another click. Pre-impact click
timing still requires source-owned Particle Cannon update state.

Science archive admission builds a receiving store from ordered sources without
resetting or repopulating the ambient compatibility store.
Command-button science fields validate in source order against the receiving
science catalog; `None` clears the field and terminates its scan.

The unused WWLib field-size macro was removed: it formed a reference to an
uninitialized field merely to query its size, which is not a valid Rust borrow.
The uncompiled alternate turret implementation with a self-referential raw
pointer was removed; the admitted turret implementation uses owned state.

Script music-completion queries use receipts tied to the receiving audio device;
same-named music in another session does not decide the result. Static LOD hook
locks are released before callbacks, allowing synchronous re-entry.

Native popup text uses the receiving client's loaded GameText, including map
text admission and reset. Other text consumers still use compatibility access.
Mouse hover and tooltip dispatch use the receiving client's input mouse rather
than the ambient mouse; placement and guard hints still use the tactical view.

Attack-position continuation and AttackSquad victim selection compare each
object's owned off-map status rather than recomputing a default-map boundary.

Path destination and snap checks derive the seeking actor's ignore and
relationship policy per call. Dynamic occupancy remains event-maintained;
its refresh and ownership are separate from this query migration.

Terrain draws use ordered material batches for base and extra-blend passes,
allowing more than sixteen registered classes in a view without sharing
bind-group state across terrain owners. Procedural rules and packed vertex
weights still have four-layer limits.

Main construction completion refreshes its structure's current footprint,
preserving overlapping foreign obstacles. The Core construction callback still
needs an explicit owning-pathfinder borrow.

Native Rodio voices retain the event-volume and slider gain product, including
values above unity. Offline sink tests exercise live music and speech controls
on independent managers; physical playback remains unverified.

Factory Xfer has a two-world ordering and identity regression, but still creates
an aliased mutable ModuleData reference. The regression is not a safety proof;
unique per-world ownership remains required.

Admitted cliff texture UV flips no longer alter the extra-blend alpha diagonal;
the latter follows the authored blend flags and cliff-height rule.

The asset renderer exclusively borrows its WGPU backend. The backend and GPU
device no longer assert wasm Send or Sync unsafely; other GPU wrappers still
contain independent unsafe wasm trait implementations.

Materialized projectiles retain their launch owner, including Neutral, across
launcher ID reuse and snapshot continuation. MissileAI impact OCL now has a
receiving world Object; other projectile families and original update-scheduler
ownership remain open.

Standalone camera tracking borrows the receiving GameClient's View during its
update rather than resolving the live-client slot. Other view consumers still
use the ambient tactical-view bridge.

Prelit mesh prototypes retain the selected material mode and authored mapper
arguments. WGPU readback covers vertex-lit and multipass alternatives and
replaced frame arenas. Device-capability selection and alternate material
descriptors remain open.

Native cue-limit and interruption queries use the receiving audio manager's
playing list, including its normal completion sweep, rather than another
manager's playback state.

Parachute construction uses the session random range operation, which does not
consume a logic draw for equal endpoints. Cross-module constructor ordering
remains incomplete.

Direct AudioSubsystem cues submit to the client's bound audio manager, and
rebinding an initialized client updates that subsystem. Other cue producers and
reset-generation behavior still require an ownership audit.

GPU buffer, texture, pipeline and pipeline-cache wrappers no longer assert
wasm Send or Sync unsafely. Native trait checks and a real backend operation
pass; the asset crate and its tests compile for wasm.

Physical retirement detaches fogged ghost partition data before unregistering
the object. Orphaned data belongs to the receiving scene, survives restoration,
and is cleaned up during the unfrozen client update. New object admissions
clear ID-keyed visibility history without erasing retained ghosts.

Script supply-build and guard-supply resolve skirmish enemies through the
receiving world's recursive query and frame deadline. Eager AI updates and
immutable script and detached-manager queries still need migration.

Receiving template content retains the master and completed overrides in
declaration order and copies ObjectReskin and defaults from the master.
Legacy factory identity and duplicate non-override redefinitions remain open.

Core InstantDeath OCL selection retains unresolved entries as null slots, so
the authored list length and random selection indices match the original.
Native owned death still rejects authored OCL effects until it can borrow the
receiving creation and catalog services.

Script catalog loading and template seeding use the supplied world's name-key
namespace on both direct and SidesList decode routes. Legacy map-loader
wrappers and script writing still use ambient namespace selection.

Authored weapon slots own an integer next-fire deadline, reload-start frame and
explicit scheduling status; seconds-based elapsed fields are residual-only.
Direct, passive, base-defense and StrategyCenter fire use the same receiving
commit, and shared slots copy the source deadline/status without recomputing
unequal reload intervals. Bonus transitions synchronously restart busy clocks
in source callback order, including unchanged-ROF transitions and their random
delay draws. Horde, Frenzy, propaganda, spotting, veterancy, FiringTracker
MEAN/FAST/FAERIE_FIRE, SOLO, battle plans and containment use these callbacks;
there is no lazy polling substitute. Tracker coast observes the committed
deadline after target-FAERIE_FIRE restart and before its own level transitions.
World snapshot schema 46 and runtime slot payload WS6 preserve the real clock
and source bonus flags; prior payload revisions are rejected rather than
reconstructed from floating timestamps. Zero delays remain valid and positive
ROF values are not clamped; nonpositive/nonfinite ROF is unsupported, matching
the absence of a defined C++ integer conversion contract rather than inventing
a fallback. Production regressions cover frame-55 admission, random callback
order, shared unequal reloads, exact expiry and encoded save continuation.
hq-2qedt remains unsealed pending integrated verification and the independent
upgrade/death/lifecycle parity obligations; these edits alone do not prove
whole-system C++ parity.

Native click and drag selection use the receiving camera and object pick facts;
drag selection emits to the receiving command stream. Logical-coordinate WND
dispatch is covered; physical scaling and visual confirmation remain unverified.

Audio-event and default-sound definitions initialize the Miles unlimited cue
limit to zero, so omitted limits remain playable without changing explicit
negative or positive limits.

Boundary-grid changes rebuild retained ghost footprints from their owned
geometry before orphan visibility checks resume.

Selection candidates follow the receiving visible-drawable roster, exclude
contained objects, and distinguish local fog from enemy fog and shroud.

Horde, Nationalism and Fanaticism edges notify the receiving weapon set in
original order; encoded snapshots retain their flags. Residual weapon refresh
preserves firing state and uses the receiving authored bonus catalog.

## Canonical compressed W3D motion channels

Both Main's model/companion sampler and renderer playback load and sample
`ww3d-animation` compressed channels. Main no longer expands sparse steps or
adaptive payloads into raw float tracks. Destination-key movement flags, full
filter bytes (including 16 and 255), signed four-bit factors, scalar axes and
fractional quaternion sampling follow `motchan.cpp` and `w3d_file.h`.
Quaternion interpolation follows `quat.cpp:390-432`, reusing WWMath's existing
`fast_acos`/`fast_sin` tables and epsilon-squared threshold, with explicit source
component evaluation order, hemisphere correction and no output normalization.
The broader WWMath module is not sealed by this channel cutover.

Compressed payloads and packet checkpoints are immutable. Main's existing
shared companion assets and renderer's existing shared loaded assets are
borrowed for sampling; there is no `Rc<RefCell<HCompressedAnimClass>>` and no
per-sample channel clone, heap allocation, or mutable asset cache. Playback
position remains receiving-player owned. Evaluator attachment transfers an
owned compressed animation. The returned Main pose still owns its palette.

Adaptive indexing intentionally spends `4 * VectorLen * ceil(NumFrames / 16)`
bytes on packet bases (approximately 4/9 of packet payload size, versus a full
16-frame float expansion). Construction is linear in frame/component count;
a sample decodes at most 16 deltas per component, with one filter lookup per
component packet. Each checkpoint preserves the original sequential floating
addition order, never a multiplied sum of deltas. This trades small immutable
asset storage and bounded sample work for cache-free random access across any
number of independent players; no performance measurement is claimed.

Two original defects are intentionally not reproduced: `motchan.cpp:1153-1157`
continues a copied next-frame value from the preceding frame number, and its
`done` flag at `943/1020` survives into later components when decoding multiple
packets. Indexed packet bases correct both, so forward/backward/random seeks
produce the same authored values as sequential decoding of every component.
Main's generic HTree composition is now BaseTransform * translation * rotation
(`htree.cpp:509-545`), rather than overwriting bind components.

Load failure is explicit: zero counts/rates, unsupported flavor/channel shape,
truncated payloads/containers, non-finite decoded values, nonzero first motion
keys, non-increasing motion keys, unordered bit keys, out-of-domain keys and
mismatched adaptive frame counts are rejected, not silently dropped. Frame
counts are limited to 2^24, the exactly representable f32 integer domain.
Motion must begin at zero, as the original search assumes. Visibility may
begin later and holds its first key before that time; equality selects the
new key and the final key holds afterward. Header DefaultVal does not replace
compressed bit semantics. Sampling requires finite nonnegative frames; Main
rejects invalid query frames, and consumer endpoints clamp beyond the last
frame. In-memory trusted constructors assert these load invariants. Adaptive
payload bytes beyond the required full packets remain legal writer padding.

Consumer regression filter: `canonical_compressed_` in `generals_main` and
`ww3d-renderer-3d`; existing `animation_decompression_tests` cover the canonical
container directly. These changes do not seal the full animation/renderer
subsystem, raw-container legacy timecode parsing, morph playback, or the
separate ww3d-assets prototype sampler.

## Dozer missing move targets

The owned dozer action kernel checks a missing move target before the build or
repair claim, matching `DozerAIUpdate.cpp:273-315`. It resets the move action
without completing the pending request; the next pick can cancel it. Native
worker Build/Repair execution and derived worker save/load remain separate,
incomplete migrations (hq-d1xih).

The Core receiving path queue now leaves its cleared head reserved throughout
the synchronous callback, preserving C++ reentry capacity and FIFO requeues.
Canceled requests and objects without AI drain without path-family dispatch.
Terrain bounds use the original unclamped `REAL_TO_INT_FLOOR` conversion.
Production integration remains incomplete: the owner-bound queue and scheduler
must share the real match services and preserve all generic sleepy callbacks
(hq-39rg4w).

## Cave snapshot ownership

GameLogic transfers its receiving world's CaveSystem, even if another world is
published. A missing cave owner or poisoned tracker fails the snapshot rather
than silently substituting empty state. There is no published-world
`TheCaveSystem` accessor: every Core CaveContain is built with its receiving
world's CaveSystem (from the driving GameLogic or the Object assembly handle),
and the factory fails construction when none is supplied. Enter, exit, cave
switch and death therefore always run on the owning world's trackers; a
parallel-thread probe checks two same-ID worlds against single-instance runs.
Main host cave evacuation and death use the receiving world's shared roster;
snapshot restore retains cave entrances, passengers and original team identity.
Core CaveContain still resolves passengers, connected entrances, the local
player, original teams and time of day through the thread's published world
(`OBJECT_REGISTRY`, `TheGameLogic`, `ThePlayerList`, `TheTeamFactory`,
`TheGlobalData`), shared with OpenContain and TunnelContain.
Core TunnelTracker insertion preserves C++ list order, duplicates and forced
over-capacity entries; removal erases the first matching occupant.
Saving a sparse Core CaveSystem rejects a missing tracker, matching C++
`XferSave::xferSnapshot`'s null rejection. Main collision entry preserves the
entrance's original team for later restoration, including an occupied network;
dying cave passengers leave the receiving tracker before physical retirement.
Host cave snapshot identity maps serialize in key order while tracker occupant
and entrance lists retain their original order. This retains the Rust host's
serde framing; it does not establish original C++ save interoperability.

## Receiving rank and science keys

Standalone Core clients use their bound world's roster, rank and science
catalogs for rank/science key actions. Hosted Main rank keys and scripted rank
changes use the receiving world, authored rank/science data, interpreter and
client GameText; map admission loads map text before player and team creation.
Authored special-power timers retain per-module and shared player state through
host snapshots and drive the receiving client's public timer display. Same-ID
world probes cover rank isolation and timer restore. Core GameText, control bar
and EVA delivery still have ambient compatibility paths (hq-yac16).
Main and Core skill-point awards, and Main and Core cash bounties, use the
source `REAL_TO_INT_CEIL` conversion including positive integral boundaries.
The Core native kill-award path uses the receiving world's rank and player
state. Snapshot preflight rejects active AI state without an admitted AI source
instead of silently restoring a different state.


## Control bar definitions and EVA delivery

CommandButton/CommandSet lookups take the receiving instance's
`CommandDefinitions` (C++ that engine's `TheControlBar` m_commandButtons /
m_commandSets, ControlBar.cpp:1060-1120). Main GameLogic lends its admitted
catalog, or the INI catalog of its own `CommonServices` for fixtures without
admitted content; presentation frames freeze that owner, and the GameClient
ControlBar is bound to it explicitly. An unbound bar resolves nothing instead of
reading a published peer. The ControlBar bridge is rebuilt from the catalog of
the world whose slot it fills. Remaining published-catalog readers: the INI
loader itself (load-time, receiving CommonServices published), the standalone
tooltip adapter (`UpgradeTooltipSource::Standalone`) and test fixtures.

Logic EVA events are queued on the owning world's Eva (`TheEva::*_in`). The
standalone client Eva reads its bound world's enabled flag, queue and roster
local player; reset re-arms only that world. Core object/collide/scripting
callbacks still raise EVA through the published world (no world borrow is
passed to them yet). EVA INI definitions are written only by the INI loader into
the receiving CommonServices; the client Eva owns its parsed check infos.

The native save/load gate stops after a reported save or load failure instead
of repeatedly issuing the command and exhausting message-box windows. Runtime
save status comes from the actual write result, not the existence of an older
slot. Generic special-power execution does not create an AI state machine for
an AI-less structure; admitted power modules continue to execute.

Superweapon target sampling uses the source grid conversion. Main consumes the
receiving world's logic RNG; Core has an owner-lent target implementation,
but its legacy script wrapper still discovers the world ambiently. Native Core
AI consumers can draw through the receiving CommonServices RNG loan without
copying its state; the scoped session selector remains a migration aid, not the
final instance-isolation architecture. Tracer expiration uses the source frame
conversion and wrapping frame arithmetic on each client owner.

Core construction completion refreshes the full footprint through the
structure's admitted pathfinder. Non-wall removal clears that object's position
and goal in source order; same-ID interleaved-world tests cover occupancy,
footprint ownership and rubble. Wall invalidation, falling damage and wall
reclassification still need a reentrant owner-lent pathfinder boundary.
Main's skirmish special-power script dispatch uses its receiving world directly.
Core OCL object birth, special-power firing and scheduler loans remain ambient.
