# GeneralsRust save format

This document is the schema-versioning and migration contract for
`generals-save` — the versioned serde snapshot format that replaces the
bespoke positional `Xfer` save stack. It is the reference a reader or writer
of `.sav` bytes needs before touching `Code/Main/src/save_load/**` or
`Code/GameEngine/Save`.

## Layers and their versions

Four version numbers exist; they are independent and must not be conflated.

| Layer | Owner | Field | Current |
| --- | --- | --- | --- |
| Envelope | `generals_save` crate | `SAVE_MAGIC` frame, no version field | `GZHRSAV\0` |
| Archive schema | `Main::save_file` | `SaveArchive.version` | 6 |
| World schema | `Main::snapshot::types` | `WorldSnapshot.version` | 114 |
| Module capsules | each `*_persist.rs` | per-record/footer `u32` | per module |

Rules:

- **Envelope**: `[SAVE_MAGIC][u64 LE decompressed size][zstd frame]`.
  `zstd::bulk` level 3 over a `bincode_legacy` (bincode 1 fixed-int LE layout)
  serialization. If the framing itself ever changes, change `SAVE_MAGIC`; old
  readers then reject with `InvalidFormat` instead of mis-parsing.
- **Archive schema**: bump `VERSIONED_SAVE_ARCHIVE_VERSION` when
  `SaveArchive`'s field set changes. Mismatched version → `VersionMismatch`.
- **World schema**: bump `WORLD_SNAPSHOT_BINCODE_VERSION` /
  `WORLD_SNAPSHOT_DIRECT_XFER_VERSION` when `WorldSnapshot` fields change in a
  way older readers cannot interpret. `validate_direct_world_snapshot_version`
  gates decode.
- **Module capsules**: schema-61 typed prefix fields name each independent
  record; schema 68 stores each record as an explicit module `u32 version`
  plus a typed payload-framing variant (`LengthPrefixed` for regular records,
  `CountedTables` for the legacy SPCD frame shape). The redundant positional payload length is no
  longer wire state. Schema-62 through schema-66
  typed footer fields apply the same principle to every lifecycle footer: the
  module-owned frame version (where the legacy frame had one) plus the
  module-owned payload bytes are explicit serde fields, while footer tags,
  trailer lengths, hex escaping, and byte positions are no longer wire state.
  Schema-67 begins decoding those footer payload bytes: BDRF stores semantic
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
  state. SLSR/PTSC/SINI store their
  unescaped module bodies; their historical lowercase
  hex existed only to protect positional byte scanning. Each capsule's version
  is owned by its module; readers reject unknown versions before touching the
  payload.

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

Entity identity is positional-free: objects key by `ObjectId`, module
continuations by explicit four-byte tags, footer chains by their own magic.
When converting a positional capsule, keep the tag constants — they are the
stable IDs external fixtures and docs refer to.

## Error model

`generals_save::SaveError` distinguishes `InvalidFormat` (not this file
family), `Corrupted` (authenticated but malformed: size lies, cap exceeded,
trailing bytes), `Compression`, and `Serialization`. `Main::SaveLoadError`
maps these 1:1 onto its existing variants. Decode never panics on crafted
input: the 512 MiB cap is enforced before decompression allocation, and
bincode must consume the payload exactly.

## Migration policy

- Retail C++ `.sav` binary compatibility is intentionally broken (Phase 2
  authorization); the named-chunk `CHUNK_*` container is rejected with
  `InvalidFormat` at the info-scan boundary.
- GeneralsRust v6 archives keep decoding while `VERSIONED_SAVE_ARCHIVE_VERSION`
  stays 6; bumping it is a deliberate break that must be recorded here and in
  the bead tracker.
- `#[serde(default)]` fields on `WorldSnapshot` are the in-schema
  compatibility mechanism: they let older v6 bodies decode while new fields
  still reach the wire. A field that older readers could not safely ignore
  requires a `WORLD_SNAPSHOT_BINCODE_VERSION` bump instead.
- `#[serde(skip)]` fields (`w3d_ghost_archive`, `particle_system_archive`,
  `garrison_original_team_instances`) are archive-owned companions moved into
  the snapshot at decode time; they are not part of the world body schema.

## lifecycle_tail migration

`WorldSnapshot.lifecycle_tail` is the last positional capsule container.
Four former regions are already promoted to typed `WorldSnapshot` fields:

- `WorldSnapshot.lifecycle: LifecycleTail` (v59) — the structural prefix:
  entity envelopes, contain/producer links, spawn rosters.
- `WorldSnapshot.camera_continuation: Option<CameraContinuationSnapshot>`
  (v60) — the CAMC hex-framed camera record (`logic` + `native` byte
  payloads owned by their respective continuation codecs).
- `WorldSnapshot.lifecycle_records: LifecycleRecordSnapshots` (v61) — the 53
  independently emitted tagged prefix records. Each named optional field owns
  the module capsule body that followed its v60 tag; the tag itself,
  positional ordering, duplicate scanning, and the v9 OXFR positional locator
  are no longer wire state. `AITQ` is not one of these fields because it is
  the payload of the footer-owned `AIQF` continuation. `DZRP` is not one
  either: the v60 indexer tolerated that tag, but no writer ever emitted it.
- `WorldSnapshot.lifecycle_footers: LifecycleFooterSnapshots` (v62-v67, v115-v116) —
  every footer-owned lifecycle continuation: AIQF/AITQ AI queue, A10F flight
  registry, BDRF Body rules, GOTS original Garrison Team identity, NMLF
  legacy named-unit projection, APRO Player Academy, CPAT particle
  attachments, CPAD construction completion, SLSR side scripts, PTSC
  Players/TeamFactory chunks, and SINI initial Skirmish admission. The typed
  fields own module frame versions where present plus module-owned bodies;
  footer tags, trailer lengths, hex escaping, and byte positions are no
  longer wire state. Since v67 the BDRF body itself is decoded typed state:
  `StandaloneRetail`, or `Receiving` with exact finite f32 threshold bits. Since
  v115 the GOTS body is decoded ordered original-Garrison-Team rows rather
  than a bincode byte capsule. Since v116 the A10F body is decoded semantic
  delivery/binding rows plus exact-bit lighting continuation state rather
  than a bincode byte capsule.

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
break: `validate_direct_world_snapshot_version` accepts exactly world schema 116
and rejects v115 and older with `VersionMismatch` before body decode. The archive
schema remains 6 because `SaveArchive`'s own field set is unchanged; archive
decode validates the direct world version before using the body. For
in-memory/tooling values that bypass archive framing, decode validation
(and direct snapshot restore, on a cloned migration candidate)
recognizes a `lifecycle_tail` beginning with `CPRJ`, parses the legacy tag
index once, strips each redundant length prefix while lifting records into
schema-116 `lifecycle_records`, and drains exactly the parsed prefix,
preserving footer bytes. It also recognizes a legacy AIQF footer, validates
its embedded AITQ length, strips the redundant AIQF/AITQ tags, lifts the
frame version plus decoded semantic AITQ payload into `lifecycle_footers.ai_player_queue`,
and drains exactly that frame. It recognizes a legacy A10F footer, validates
the module payload with the same eager decoder used by the positional peel,
lifts the frame version plus decoded semantic rows and exact-bit lighting
state into `lifecycle_footers.a10_flight`, and drains exactly that frame. It recognizes a legacy BDRF footer, validates the
frame version plus nine-byte Body rules payload with the same owner decoder
used by the positional peel, lifts the frame version plus decoded semantic
payload into `lifecycle_footers.body_rules`, and drains exactly that frame.
It recognizes a legacy GOTS footer, validates
the frame version plus module row payload with exact-consumption/trailing-byte
rejection, lifts the frame version plus decoded ordered rows into
`lifecycle_footers.garrison_team_identity`, and drains exactly that frame.
Each migration rejects duplicate legacy plus typed state. These are migration
aids, not dual wire compatibility: current writers never emit tagged prefix
records or any lifecycle footer frame in `lifecycle_tail`.

A schema-116 writer leaves `lifecycle_tail` empty. The historical positional
layout, retained only as a migration aid for detached/in-memory values, was:

```text
[NMLF?]  (legacy/test only)
[APRO][CPAT][CPAD][SLSR]  (versioned footers)
[PTSC]   (players/team chunks, hex-encoded)
[SINI]   (initial skirmish admission, hex-encoded)
```

Legacy footer frames were `payload + u32 ver + u32 len + MAGIC` (SINI/PTSC
used a versionless `u32 len + MAGIC` trailer). `LifecycleFooters::parse` still
indexes that form for migration tests and byte-level compatibility helpers:
it peels the canonical tag sequence back from EOF applying owner validation,
then walks the region back-to-front labeling every frame by tag. Decode
validation lifts each recognized frame exactly once into the corresponding
`lifecycle_footers` field, validates the typed body, drains exactly that byte
range, preserves the order of any remaining bytes, and rejects duplicate
legacy plus typed state. PTSC/SINI/SLSR hex is decoded at this boundary; it
is not part of typed schema-116 state. Restore still prepares/applies module
state in the same owner order as before; only record/footer identity and
storage are typed. The remaining positional-byte inventory is therefore the
compatibility-migration machinery itself, not current save state.

### Footer payload-body census (schema 116)

The seven footer bodies already have owner validators, but their typed serde
representation is not yet a schema-row migration. Their exact current bodies
are:

- `NMLF` v1: `u32 count`, then `count` rows of `u32 byte_len + UTF-8 bytes`.
  Rows are unique nonempty names without NUL, sorted by the historical
  projection. This is Rust-only legacy/test projection state; exact named-unit
  history is owned by the script tail, and restore intentionally does not
  mutate the named cache from NMLF.
- `APRO` v1: `u32 player_count`, then rows of `u32 player_id + u32 state_len +
  AcademyStats wire bytes`. Player IDs are unique and must cover the receiving
  roster exactly when applied. Nested AcademyStats bytes must re-encode
  canonically byte-for-byte; truncation or trailing bytes are invalid.
- `CPAT` v1: `u32 count`, then fixed 32-byte rows: particle `u32 id`, owner
  `ObjectID`, exact IEEE bit words for local offset x/y/z, `u32
  has_lifetime` (0/1), `u32 lifetime` (zero when absent), and exact IEEE bits
  for local z rotation. IDs are unique and nonzero; owner IDs are nonzero;
  floats must be finite. These are Rust-native host attachment descriptors,
  not client particle-system tokens.
- `CPAD` v1/v2: `u32 count`, then v1 rows of `u32 object_id` or v2 rows of
  `u32 object_id + u32 flags`. IDs are unique and must exist at apply time.
  v1 means only construction-power admission. v2 flag bits are 1 admission,
  2 sold, 4 reconstructing; other bits are invalid.
- `SLSR` v1: one bounded legacy-bincode `SideScriptContinuation` body,
  consumed exactly with no trailing bytes and validated by the receiving side
  script owner. Historical hex existed only for positional scanning.
- `PTSC`: one bounded legacy-bincode `PlayerTeamChunks` capsule containing the
  versioned `CHUNK_Players` and `CHUNK_TeamFactory` decoded persist structs.
  It is Rust snapshot metadata mirroring C++ PlayerList/TeamFactory ownership;
  historical hex was only positional escaping.
- `SINI`: one bounded legacy-bincode `(u32 version=1,
  InitialAdmissionRecord)` body, consumed exactly. `InitialAdmissionRecord`
  is either Native `SavedSkirmishAdmission` or Original `SkirmishGameInfo`.
  Historical hex was only positional escaping.

A future schema-117 migration can store NMLF names, CPAT/CPAD rows, SLSR
continuation state, PTSC chunk structs, and SINI admission records directly
instead of byte capsules. APRO additionally needs a field-exact typed
AcademyStats shape before its nested wire bytes can be retired.

### Legacy compatibility inventory

Current-schema writers leave `lifecycle_tail` empty. The remaining byte-tail
machinery is deliberately split by reachability:

1. `LifecycleFooters::parse`, footer migration methods, and the CPRJ-prefix
   migration in `world_codec` are compatibility inputs for detached or
   in-memory pre-schema-116 values. They validate and lift data once, reject
   duplicate typed plus legacy forms, and are not emitted by current writers.
   They can be eliminated only when those detached migration inputs are
   declared unsupported.
2. PTSC/SINI/SLSR lowercase-hex decoders belong only to that migration
   boundary. They are not current wire state and have the same elimination
   precondition.
3. `load_post_process.rs` and exact legacy Xfer encoders/decoders are the
   intentional C++ old-save compatibility surface. They are port behavior,
   not Rust-internal scaffolding, and must not be removed while old-format
   C++ saves remain supported.
4. `bincode_legacy` is the serde encoding implementation used by current
   versioned Rust archive/replay/campaign/module state. Its name does not by
   itself mean old-format compatibility; each call site must be classified
   before removal. No production save path currently emits positional footer
   frames merely because it uses `bincode_legacy`.
5. `capture_lifecycle_tail` / `apply_lifecycle_tail_to_host` operate on the
   typed `LifecycleTail` struct stored in current snapshots. Despite the
   historical name, they are not byte-tail compatibility shims and are not
   elimination targets under the no-legacy directive.
