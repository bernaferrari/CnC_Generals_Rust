# GeneralsRust save format

This document is the schema-versioning and migration contract for
`generals-save` — the versioned serde snapshot format that replaces the
bespoke positional `Xfer` save stack. It is the reference a reader or writer
of `.sav` bytes needs before touching `Code/Main/src/save_load/**` or
`Code/GameEngine/Save`.

## Layers and their versions

The archive and world schemas version different records. The envelope uses a magic value.

| Layer | Owner | Field | Current |
| --- | --- | --- | --- |
| Envelope | `generals_save` crate | `SAVE_MAGIC` frame, no version field | `GZHRSAV\0` |
| Archive schema | `Main::save_file` | `SaveArchive.version` | 35 |
| World schema | `Main::snapshot::types` | `WorldSnapshot.version` | 181 |

Rules:

- **Envelope**. `[SAVE_MAGIC][u64 LE decompressed size][zstd frames]`.
  `zstd::bulk` level 3 over a `bincode_legacy` (bincode 1 fixed-int LE layout)
  serialization. New saves may include a zstd skippable frame before the
  world payload. The save list reads that record with a 64 KiB cap. Saves
  without it use the full decoder. Existing zstd readers skip the record.
  An incompatible change to this framing requires a new `SAVE_MAGIC`.
- **Archive schema**: bump `VERSIONED_SAVE_ARCHIVE_VERSION` when the archive's
  serialized layout changes. The reader checks the version before decoding
  the rest of the archive and returns `VersionMismatch` for older versions.
- **World schema**: bump `WORLD_SNAPSHOT_BINCODE_VERSION` when `WorldSnapshot`
  fields change in a way older readers cannot interpret. The reader checks the
  schema before decoding the world body.
- **Drawable module continuations**. Archive 8 introduced typed module state keyed
  by Drawable bucket and receiving template tag. Modules whose positional
  blocks carried version bytes alone have no saved record.
  GameClient captures and restores this archive directly. The positional
  GameClient stream and its Drawable template table are retired.
- **Lifecycle continuations**. The world schema versions typed lifecycle fields.
  Validation checks saved values and receiving owners before restore.
  Schemas 62 through 66 first moved the positional footer fields into the
  typed record. Later schemas replaced the remaining payload bytes.

## Earlier lifecycle migrations

Schema 67 began decoding those footer payload bytes: BDRF stores semantic
  Body rules state (standalone/receiving plus exact finite f32 threshold bits)
  instead of its nine-byte positional body. Schema-69 begins decoding typed
  lifecycle-record payload contents: BDKD stores typed
  ObjectId plus optional Body-module-class rows, OLST stores typed ObjectId
  admission order, schema 70 stores OLYR as typed ObjectId/current-layer rows
  plus GMSH/RDCK as typed ObjectId/geometry and ObjectId/repair-cache rows
  (exact f32 bits), and schema 71 stores TXEB as typed ObjectId/exit-busy-frame
  rows and WLCH as typed ObjectId/primary/secondary leech-latch rows, and
  schema 72 stores WHCR as typed ObjectId/heal-clock rows (exact last-health
  bits) and CLHA as typed cleanup-order rows (exact position/range bits), and
  schema 73 stores PPRD as typed ObjectId/power-plant rod rows and RHBH as
  typed rebuild-hole rows, schema 74 stores PDRP as typed
  ObjectId/production-door rows and SDEN as typed ObjectId/detector rows, and
  schema 75 stores TRAI as typed ObjectId/turret-aim rows (exact angle bits)
  and STLG as typed ObjectId/stealth-grant rows (exact pulse bits), and schema
  76 stores INFR as typed Inferno fire-zone registry state (exact position,
  radius, and damage bits), and schema 77 stores GPSG as typed GPS-scrambler
  registry state (exact location and radius bits), and schema 78 stores AMOB
  as typed Angry Mob registry state (exact position and damage bits), and
  schema 79 stores FWAL as typed FireWall registry state (exact position,
  radius, direction, and damage bits), and schema 80 stores FSGM as typed
  Helix-napalm firestorm state (exact position, radius, and damage bits), and
  schema 81 stores CBPD as typed CarpetBomb registry state (exact target
  position bits), and schema 82 stores NMSD as typed NeutronMissileSlowDeath
  continuation state (exact position, scorch, and damage bits), and schema 83
  stores SUBD as typed subdual rows (exact damage-pool bits); schemas 84 and 85 store
  OCLT supply-drop state and PGNM player names as typed rows; schema 86 stores
  PDLS as typed point-defense module rows (Rust-native v1/v2 absolute
  `next_ready_frame` values convert with the receiving world frame; current v3
  countdowns are already frame-relative); schema 87 stores MCRT as typed
  money/salvage crate registry state (exact IEEE bits); schema 88 stores DSCR as
  typed DynamicShroud radar/spy-satellite/spy-drone registry state (exact IEEE
  bits); schema 89 stores BPPL as typed Strategy Center battle-plan registry
  and object-bonus rows (exact sight-scalar bits); schema 90 stores DCKQ as
  typed dock approach queues and active-docker rows (exact waiting-bone bits);
  schema 91 stores GFPT as typed garrison firepoint rows (exact cached-bone
  bits); schema 92 stores PJST as typed projectile-stream rows (exact point
  and target bits); schema 93 stores ADPS as typed AutoDeposit registry state
  (exact floating-text position bits); schema 94 stores ODIS as typed
  original-disabled continuation rows; schema 95 stores JTAI as typed JetAI
  rows (exact IEEE bits); schema 96 stores CHNK as typed ChinookAI rows (exact
  IEEE bits); schema 97 stores HKIN as typed hacker-income registry state
  (exact floating-text/command position bits and legacy row order); schema 98
  stores CPRJ as typed combat projectile arena, stream/Team/geometry rows, and
  missile motion (exact IEEE bits, preserving outer v4/v5/v6/v7/v10 shape);
  schema 99 stores PCOI as typed partition continuation state (exact scalar
  stamp bits, preserving outer v1/v2/v3 shape); schema 100 stores NLFC as
  typed native lifecycle definitions/states and transport-payload latches
  (exact HeightDie/EMP IEEE bits, preserving outer v1/v2/v3 shape); schema 101
  stores NDIE as typed native Die receipts, pending-removal rows, and SlowDeath
  continuations (exact helicopter IEEE bits, preserving outer v1-v5 shape);
  schema 102 stores SPCD as typed special-power cooldown counted tables (exact
  IEEE bits, preserving outer v1-v4 shape including v1 optional pauses); and
  schema 103 stores HSQD as typed hotkey-squad rows; schema 104 stores BTRY
  booby-trap rows with exact finite IEEE bits; schema 105 stores WSFL
  weapon-set rows; schema 106 stores SABL ability/hijack rows with exact finite
  IEEE bits; schema 107 stores DPLS deliver-payload paradrop/leaflet/sneak
  state with exact finite IEEE bits; schema 108 stores MSRT module-runtime
  countermeasure, checkpoint-gate, enemy-near, and pending-flare rows with
  exact finite IEEE bits; schema 109 stores SCKP per-player score rows; and
  schema 110 stores BRBH bridge span/scaffold/tower rows with exact finite
  IEEE bits; schema 111 stores TMAI AI/team order, waypoint identity,
  pending-path, movement-goal, and path-cell/layer runtime rows as typed nested
  v11-v19 shapes with exact finite IEEE bits (v15 retains the v14 byte shape but
  treats retry values as absolute frames); and schema 112 stores OXFR
  object-module death/radar/upgrade/completion/Particle Cannon/off-map runtime
  rows as typed v4-v9/v13 shapes with exact finite IEEE bits, preserving the
  v9+ OXFE locator only in legacy compatibility bytes, instead of their opaque
  byte vectors; and schema 113 stores OXOB object/weapon/contain/stealth/damage/
  transport/AI-update residual rows as typed v27/v28 shapes with exact finite
  IEEE bits, including exact selectability presence by version; schema 114 stores
  AITQ embedded AI queue state as typed v1-v9 shapes; schema 115 stores GOTS
  as typed ordered original-Garrison-Team rows; and schema 116 stores A10F as
  typed semantic delivery/binding rows plus exact-bit lighting continuation
  state. Schema 117 stores the remaining footer payloads as typed fields and
  drops the name-only projection.

## Determinism contract

`generals_save::encode` is byte-for-byte deterministic **iff** the serialized
value is. For save → byte-identical-save, every map serialized into an
archive must iterate in a deterministic order:

- Use `BTreeMap` (or a sorted `Vec`) for anything persisted. `HashMap`
  iteration order is randomized per process and must never reach the wire.
- `WorldSnapshot.objects` must be ordered by `ObjectId`.
- Runtime restore order must follow the same ordering — restore iterates the
  map, so unordered iteration is not just a wire-format issue.

## Explicit IDs

Objects are identified by `ObjectId`. Each typed lifecycle continuation is a
named field of the world snapshot. The four-byte tags cited in the historical
notes identify the former positional records.

## Error model

`generals_save::SaveError` distinguishes `InvalidFormat` (not this file
family), `Corrupted` (invalid frame size), `Compression`, `Serialization`,
and `Io`. `Main::SaveLoadError` maps these onto its existing variants.
The writer rejects serialized payloads above 512 MiB before compression.
The reader checks the same limit from the archive header before buffering the
body. The body may use up to zstd's compression bound for that payload size
plus the optional metadata frame. Bincode must consume the decompressed
payload exactly.

## Migration policy

- The live save-slot reader and info scanner accept the GeneralsRust
  `GZHRSAV` archive. They reject the retail C++ named-chunk `.sav` container
  with `InvalidFormat`.
- GameClient restores typed Drawable records from the GeneralsRust archive.
  Hosted post-load processing applies the receiving Object transform and
  restarts eligible ambient audio on the receiving mixer.
- Archive 35 and world schema 181 are the supported save versions. Schema 117
  removed positional lifecycle bytes. Schema 118 records SpawnBehavior
  continuation separately from constructor-owned state. Schema 119 includes
  the tertiary weapon leech-range latch in typed WLCH rows. Schema 120
  records applied object looks and covers alongside the partition counters.
  Archives and direct transfers use the same pending shot fields for launch
  Team, self-position damage, and laser selection. Schema 121 keeps the
  four factory-door hold flags in one table. Schema 122 stores damage
  reaction fallback state, the queued shot, and authored temporary Weapon
  snapshots in the typed object row. Schema 123 stores the conductor
  continuation in the world lifecycle record and rebuilds the receiving
  audio handle.
- `#[serde(default)]` supplies values where the deserializer reports a field
  missing. The positional bincode layout still requires matching field order
  and types. Bump the world version for layout changes.
- The archive owns `w3d_ghost_archive` and `particle_system_archive` and moves
  them into the snapshot at decode time. Particle restoration validates and
  admits the ordered systems on the receiving manager, with its saved random
  streams and original load side effects. The typed Garrison Team identity
  footer supplies the same records to archive and direct transfers.

The save archive captures and applies its own typed fields on the receiving
world. Its load path rebuilds the partition and radar object rows from the
restored world while preserving saved partition data and radar events.

## Typed lifecycle state

Current world snapshots carry lifecycle state in these typed fields.

- Each Object record stores its raw status word, module continuations, and
  optional SpawnBehavior roster. Railroad conductor state lives directly on
  `WorldSnapshot.railroad_cars`.
- `WorldSnapshot.lifecycle_records: LifecycleRecordSnapshots` (v61) has 53
  named optional fields. The capture and restore paths use the module's
  typed records directly, including object and object-module continuations.
  `AIQF` owns the AI queue continuation.
- `WorldSnapshot.lifecycle_footers` owns the AI queue, flight registry, Body
  rules, original Garrison Team identity, Academy counters, particle
  attachments, construction completion, side scripts, Players and Teams,
  and initial session admission. Serde stores the typed values directly.

**v61/v62/v63/v64/v65/v66/v67 compatibility boundary:** appending `lifecycle_records` changed the
positional `WorldSnapshot` body length, so v60 (and older) world bodies are
not silently reinterpreted. Schema 62 appended `lifecycle_footers` for
the typed AIQF/AITQ continuation; schema 63 extended that typed footer state
with A10F; schema 64 extended it with BDRF, schema 65 extended it with GOTS, schema 66
completed the footer migration with NMLF/APRO/CPAT/CPAD/SLSR/PTSC/SINI, and
schema 67 changes BDRF from nine opaque payload bytes to decoded typed state,
schema 68 changes every v61 lifecycle record body from a uniform opaque
`version + length + payload` byte string into typed version plus
payload-framing state, and schema 69 changes the BDKD payload from opaque
bincode bytes into typed rows (`ObjectId` plus `None` or a typed Body module
class) and the OLST payload from raw bytes into typed `ObjectId` order; schema 70
changes the OLYR payload from raw fixed rows into typed (`ObjectId`, layer)
rows; GMSH stores typed geometry class plus exact extent bits; RDCK stores
typed owner/history ids plus exact duration/rate bits; schema 71 stores TXEB
as typed owner/frame rows and WLCH as typed owner/slot-latch rows; schema 72
stores WHCR as typed owner/heal-clock rows with exact last-health bits and CLHA
as typed cleanup-order rows with exact position/range bits; schema 73 stores
PPRD as typed owner/rod rows and RHBH as typed rebuild-hole rows; schema 74
stores PDRP as typed owner/production-door rows and SDEN as typed
owner/detector rows; schema 75 stores TRAI as typed owner/turret-aim rows and STLG as typed
owner/stealth-grant rows with exact IEEE bits; schema 76 stores INFR as typed
Inferno fire-zone registry state with exact IEEE bits; schema 77 stores GPSG
as typed GPS-scrambler registry state with exact IEEE bits; schema 78 stores AMOB
as typed Angry Mob registry state with exact IEEE bits; schema 79 stores FWAL
as typed FireWall registry state with exact IEEE bits; schema 80 stores FSGM
as typed Helix-napalm firestorm state with exact IEEE bits; schema 81 stores
CBPD as typed CarpetBomb registry state with exact IEEE bits; schema 82 stores
NMSD as typed neutron-slow-death continuation state with exact IEEE bits; schema 83 stores
SUBD as typed subdual rows with exact IEEE bits; schemas 84/85 store OCLT/PGNM
as typed rows; schema 86 stores PDLS point-defense rows and migrates Rust-native
v1/v2 absolute ready frames against the receiving world frame; schema 87 stores
MCRT money-crate state with exact IEEE bits; schema 88 stores DSCR dynamic-shroud
state with exact IEEE bits; schema 89 stores BPPL Strategy Center battle-plan
state with exact sight-scalar bits; schema 90 stores DCKQ dock queue state with
exact waiting-bone bits; schema 91 stores GFPT garrison firepoint rows with
exact cached-bone bits; schema 92 stores PJST projectile-stream rows with exact
IEEE bits; schema 93 stores ADPS AutoDeposit registry state with exact IEEE bits;
schema 94 stores ODIS original-disabled rows. ODIS keeps the outer legacy
record version (v1-v5) with its typed rows so every historical row shape
re-encodes without inventing fields that older saves never stored. Each is a deliberate
break. `validate_world_snapshot_version` accepts exactly world schema 181.
Archive readers reject versions other than 35 before decoding the
world body, and the world decoder rejects trailing positional bytes.
The world builder collects lifecycle records directly from their typed
capture functions. AI queue, A10 flight, and construction completion
continuations use those typed records for both archive and direct transfer.
Base AI, Dozer control, movement routes, experience, and temporary weapons
use their typed object records. The Dozer save preserves the current primary
state and the entered action continuation, with fresh inactive actions on
restore. Save tests exercise typed capture, archive round trips, and restore.

### Footer payloads

- The script engine stores the ordered named-object cache, including
  tombstones. Schema 117 removes the redundant name-only NMLF projection.
- Academy counters use sorted player IDs and typed `AcademyStats` values.
  Restore validates the complete receiving roster before applying any row.
  Schema 117 drops the APRO payload and excludes runtime handles.
- Particle attachments use rows keyed by particle ID with the owner ID,
  exact IEEE bits for local offset and rotation, and an optional lifetime.
  Restore validates the row against the active particle and its saved source.
  Schema 117 drops the CPAT payload.
- Construction completion uses sorted rows of object IDs and three booleans
  for power admission, sold and reconstructing. Restore checks all referenced
  objects before applying the flags. Schema 117 drops the CPAD payload.
- Side-script lists use `SideScriptContinuation` directly since schema 117.
  The receiving owner checks the saved slot and script order before applying
  the active flags and deadlines. This drops the SLSR wrapper and hex codec.
- Players and Teams use `PlayerTeamChunks` directly. The script engine's
  continuation is its own Serde field. Schema 117 drops the PTSC capsule and
  its nested Players, TeamFactory and ScriptEngine Xfer encoding.
- Initial admission uses `InitialAdmissionRecord` directly. The value holds
  either native `SavedSkirmishAdmission` or source `SkirmishGameInfo` and
  keeps owner validation. Schema 117 drops the SINI capsule and hex codec.

### Legacy compatibility inventory

World schema 150 wrote the native camera and input state directly alongside
the receiving world's camera continuation.

Archive 21 and world schema 160 save each water polygon's vertex elevations
and the names of active water transitions. The receiving map provides the
authored XY geometry. Restore rebuilds the water handles and path classification
using the saved elevations without applying flood damage.

Archive 20 and world schema 159 store the Chinook's deferred command while
it takes off, lands, or deploys rappellers.

Archive 19 and world schema 158 save the ordered healees, registration frames,
and next healing pulse of regular airfields.

Archive 18 and world schema 157 encode the movement cursor's current node as
an optional index. An exhausted path keeps its previous node and can resume
when more nodes are appended. The same archive loads on native and browser builds.

World schema 156 stores neutron and cruise missile flight in the receiving
object roster, including its launch owner, flight phase, and movement state.

World schema 155 stores active panic state directly in the typed Object module,
including waypoint identity and movement continuation. The BaseAI record
continues to own the nested Guard, Hunt, Face, and Attack state.

World schema 154 stores each cleanup projectile's aim, distance travelled,
ignition and fuel deadlines, and launch ownership on its typed Object record.

World schema 153 preserves each generated minefield's upgrade state and the
ordered IDs of the mines it placed. The owning structure keeps this record
when individual mines are destroyed. EMP replacement uses those IDs and runs
at most once.

World schema 152 stores an active Angry Mob rock or Molotov flight directly in
the typed Object continuation. The record preserves the projectile kind, both
flight endpoints, launch frame, duration, and intended target. Restore verifies
the receiving projectile template before installing the flight in the object
roster.

World schema 151 also writes scripted camera state directly. Its optional viewport filter
record has the same layout across native, browser and headless builds.

World schema 149 stores the steering phase, transition deadline, and duration.
The phase supplies the model condition without a second saved field.

Archive 17 and schema 148 store nonzero vision-spy reference counts as fixed
player-slot rows. The receiving world derives the visibility mask from those
counts. Signed counts survive even for objects with no active spying player.

Archive 16 and schema 147 store each Player's ordered supply-warehouse and
supply-center registrations in the typed PlayerList record.

Archive 15 and schema 146 store the ordered SpawnBehavior roster, scheduler
state, and SpawnPoint occupancy in the producer Object record. The world
stores conductor records in Object registration order.

Archive 14 and schema 145 place each Object's raw status word, physics, and
behavior continuations in its Object record. Readers use the saved object ID
and destruction state from that record. SpawnBehavior rosters and railroad
continuations are in the typed world record. The detached Object lifecycle
wire format has been removed. Behavioral restore tests use the same typed
records as the save archive.

Archive 13 and schema 144 remove the flattened containment links from the
lifecycle record. Each Object saves its ordered passenger roster and its
independent contained-by pointer. Loading restores these two facts separately,
so a Helix's portable structure keeps its parent without taking a passenger
seat. The Listening Outpost module record retains its capacity and identity.

Archive 12 and schema 143 store producer identity in each Object record.
A10 admission reads that field, and restore retains IDs of destroyed producers.

Archive 11 and schema 142 store SpawnBehavior rosters, spawn-point occupants,
and scheduler continuations directly. Each roster retains the ordered
replacement deadlines. The constructor restores the template iterator and
initial-burst countdown from authored content.

Archive 10 and schema 141 store the accepted weapon's laser flag directly.
Applying a queued shot after restore uses the saved flag.

Schema 140 removes unused named-timer flash and superweapon display mirrors
from world state. Archive 9 stores the named-timer flash phase from the live
HUD in the client companion. Timer definitions and visibility remain owned by
the script world.

Schema 139 stores the original Garrison and Cave Team references as IDs.
Names come from the saved TeamFactory.

Schema 138 stores A10 flight and lighting, Body damage rules, and Garrison Team
identity directly under the world schema. Lighting retains exact IEEE float bits.

Schema 137 stores the team queues, authored BuildList, production conditions,
and map initialization in one typed row per AI controller. The world schema
versions those rows.

Schema 136 stores the OpenContain exit cursor as a signed 32-bit value. This
matches the original Xfer width and preserves numbered exit paths above 255.

Schema 135 stores the remaining Object behavior records as typed fields.
Weapon slots, turret state, firing trackers, and A10 delivery bindings retain
their receiving-world checks. The world schema versions these records, so
Object lifecycle records no longer carry module tags, nested bincode payloads,
or a separate envelope version.

Schema 134 stores ActiveBody crush state, PhysicsBehavior, the rail dock, path
following and Overlord containment directly on the Object lifecycle record.
Physics identity and finite-value checks still run before world replacement.
Rail references store object IDs and rebind to receiving object births after
admission.

Schema 133 stores the Object::xfer status word directly on each typed
lifecycle record. The receiving snapshot still initializes visibility and the
status bitmask before module restoration. The `StatusBits` tag and bincode
payload are retired.

Schema 132 stores the authored MobMemberSlavedUpdate continuation, including
the slaver and victim IDs, scan cadence, mob state, personal color,
squirrelliness ratio, self-tasking flag, and catch-up crisis timer. Restore
reattaches each row to its receiving object lifetime without replaying the
constructor's logic RNG draws.

Schema 131 stores the ScoreKeeper counters, victim-player history, and per-template
counts directly. Original ScoreKeeper Xfer still uses the C++ layout. Terrain,
scripts, radar, and presentation use the typed world runtime snapshot.

Schema 130 stores all gameplay continuations as direct typed fields. Archive
and standalone world records use the world schema as
the version boundary.

Schema 129 stores owned vision, effects, income, and garrison continuations
as typed world fields. Those records use the world schema for versioning.

Schema 128 stores AI orders, waypoint and pathing continuations, native Die
receipts, pending Object removals, and SlowDeath flight directly. The world
schema replaces the AI and native Die record versions.

Schema 127 stores Object runtime and module records directly. Older Object
record layouts have been retired, and the world schema gates compatibility.
Saved selectability, OFF_MAP flags, module latches, upgrade completion, and
Particle Cannon drive settings have explicit fields.

Schema 126 stores transport exit delays, rebuild holes, power plant rods,
warehouse suppression, cleanup orders, and subdual pools directly. The
object runtime record is the sole saved source for turret aim. This schema
removes the duplicate TRAI record and the unused length-prefixed and counted
byte payload variants.

Schema 125 stores Object list order, current pathing layer, mutable geometry,
Body module class, and RepairDock cache rows directly. Coverage and receiving
module validation run before the live world is retired.

Schema 124 captures native lifecycle state directly. The typed rows preserve
the authored module roster, its runtime state and the transport payload latch.
The same record stores the world hulk lifetime override once. This removes the
NLFC tag index entry, its per-record version, and the duplicate script field.

The world builder captures each footer directly from its owning subsystem.
Object module state (OXFR) bypasses its former tagged record and end locator.
Projectile capture (CPRJ) assembles stream, team, geometry, missile motion and
actor identity rows directly. The simulation converts flight and missile controls
field by field, preserving float bits. CPRJ v11 also carries partial multi-hit
weapon histories, ordered bonus effects waiting for delivery, and damage statuses
for active, accepted and delayed shots. Capture retains the v10 representation
when those additional fields are empty. Loading v10 starts with empty history.
Missile motion is stored directly as typed fields.


1. The world builder creates typed lifecycle records directly. Dynamic dock
   queues preserve the C++ `-1` approach sentinel and their active reservations.
2. `WorldSnapshot::to_bytes` and `WorldSnapshot::from_bytes` transfer one typed
   Serde record. The schema is the record's first field, and the reader rejects
   trailing bytes. Archive restore applies typed continuations through
   `SnapshotBuilder`. The remaining legacy module transfers use Common's
   `common::system::xfer` interface. The legacy world checksum uses that same
   interface with the in-memory CRC accumulator.
3. `bincode_legacy` is the serde encoding implementation used by current
   versioned Rust archive/replay/campaign/module state. Its name does not by
   itself mean old-format compatibility; each call site must be classified
   before removal. No production save path currently emits positional footer
   frames merely because it uses `bincode_legacy`.
4. The detached lifecycle transfer API applies typed continuations to existing
   objects. The production world archive captures and restores these
   continuations through the Object records.
5. Version 15 of the detached Core test stream holds object blocks. The shipped typed archive owns scoring, rank limits,
   command overrides, UI flags, superweapon limits, building sales, and the
   other session settings.

World schema 161 saves the transport Object ID, flight phase, next release
frame, and released Rangers on the authored tier-one paradrop mission.
A restored plane resumes approach, release, or departure from that mission.

World schema 162 stores command bar overrides as command set, slot, and an
optional button. A record without a button removes its slot. An omitted slot
retains its authored button. Restore rejects invalid or duplicated slots.

World schema 163 stores each land runway's current aircraft, next takeoff,
and queue flag together in one typed row. Restore rejects duplicate airfield
rows and invalid runway identities.

World schema 164 stores aircraft reservations in their airfield or flight-deck
rosters. Production exits resolve the slot from the owning roster.

World schema 165 saves both active helipad waypoints, the current leg, the
landing or takeoff direction, and the receiving airfield.

World schema 166 saves the parked aircraft reload duration and deadline in
the typed JetAI record. Restore continues a partially refilled clip on the
original frame schedule.

World schema 167 stores JetAI’s original producer position in its typed record.
A jet can still return to its original airfield after that building is destroyed.

Archive 22 and world schema 168 store scripted transport orders and pending
unload flags on each Object. BaseAI supplies the temporary-move deadline
and saved destinations.


Archive 23 and world schema 169 store each authored object special-power
timer on its typed Object record. The pause count stays a `u32` through
capture and restore. The duplicate object timer and pause tables were
removed from `SPCD`. Team membership, player runtime rows, player science
and relation indexes, and tunnel lookup maps serialize in key order.


Archive 24 and world schema 170 remove the `SPCD` and `PGNM` World
records. Player snapshots store shared countdowns and general names.
Object snapshots store per-power countdowns, integer pause counts, and
public timer registrations on the Object that owns them.


Archive 25 and world schema 171 retire the `GMSH` and `BDKD` World tables.
The Object lifecycle record carries its mutable shape and Body module class.
Restore checks extents before world mutation, checks the Body class against
receiving content, and applies shape after the Object pose and layer.


Archive 26 and world schema 172 retire the `OLYR` and `TXEB` World tables.
The typed Object carries its current pathing layer and absolute transport
exit deadline. Ground is the constructor default, and the exit deadline
is restored at the same point in world admission as before.

Archive 27 and world schema 173 retire the `RDCK` World table. Each Object
with a RepairDock module carries its authored heal duration and the source
module's historical docker ID and exact cached healing rate. Restore validates
the receiving definition before admission and imports the cache during the
existing post-roster restore phase. Archive 26 and World schema 172 are rejected.

Archive 28 and world schema 174 store the projectile arena directly on the
World. Each flight carries its own stream binding, team, geometry, missile
motion, and damage status. Restore validates the flight against its receiving
Object without a separate table of Object identities. DumbProjectile records
retain the source module's path parameters and rebuild the generated path
and launcher bonuses. Archive 27 and World schema 173 are rejected.

Archive 29 and world schema 175 move CheckpointUpdate and EnemyNearUpdate
continuation onto each Object. A checkpoint keeps its open or closing state,
scan deadline, and exact radii, and a wall keeps its scan and model latch.
The World saves its aircraft countermeasure registry and the ordered queue of
pending flare spawns directly. Archive 28 and World schema 174 are rejected.

Archive 30 and world schema 176 store the private map flag and death status
on each Object. The existing Object behavior records supply KeepObjectDie
and the three SlowDeath continuations. Native death receipt validation reads
the same Object records used by restore. Archive 29 and World schema 175
are rejected.

Archive 31 and world schema 177 retire the remaining `OXFR` table. Each
Object stores its upgrade latches, radar extension and contribution slots,
and BattleBus armor and body state. Particle Cannon strikes and beams carry
their own drive and swath settings. Archive 30 and World schema 176 are
rejected.

Archive 32 and world schema 178 retire the detached `OXOB` tables. Objects
carry their runtime and ActiveBody damage history directly, including the
kill XP receipt and the Body FX throttle. Restore validates the owner and
runtime data before applying the existing post-roster continuation. Archive
31 and world schema 177 are rejected.

Archive 33 and world schema 179 save each Checkpoint and EnemyNear component
once with its Object lifecycle record. Restore rebinds the scan deadlines and
door or wall state to the receiving simulation roster. Archive 32 and world
schema 178 are rejected.

Archive 34 and world schema 180 remove the name-based damage reaction record.
The source-keyed temporary weapons on the owning Object carry the magazine,
reload deadline, and module state for both reactions and continuous fire.

Archive 35 and world schema 181 record countermeasure state with the owning
aircraft. The world saves the ordered flare spawn requests and validates each
request against the aircraft continuation.
