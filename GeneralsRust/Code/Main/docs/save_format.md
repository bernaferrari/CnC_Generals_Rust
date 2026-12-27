# GeneralsRust save format

The named-field archive starts at **version 1**. The loader checks the
file signature and version before decompressing the body. This signature
is distinct from earlier development archives, including the positional
version 1. There is no converter for development or retail C++ saves.

## File layout

The `generals_save` crate writes the eight bytes `GZHRMPK\0`, a little-endian
32-bit version and a little-endian 64-bit uncompressed length. An optional
bounded zstd skippable frame holds listing metadata. The following zstd
frame contains named MessagePack records. The compressed frame must decode
to exactly the declared size and the decoder must consume the entire body.

The writer caps the uncompressed payload at 512 MiB. The reader checks
this limit from the header before reading or decompressing the body.
The writer publishes complete archives through an atomic file replacement.

## State and validation

A save contains the world snapshot, the campaign state, map admission
data, and the client state needed for restore. The world record stores the
logic frame, elapsed simulation seconds, and carried fixed-step time. A world
with a raw height map saves its samples and playable border. A coarse-only
world saves its pathfinding height samples. The simulation and native renderer
use the same restored raw grid. The terrain visual companion stores water motion,
trees, and scorch marks.

The world stores objects by ObjectId, including disable masks and their
deadlines, script flags, aircraft countermeasures, and active crate
pickups. Each object record also stores its owner, target, and supply inventory.
Health, experience, and the current route and cursor travel with the object.
Active group orders keep their assigned destinations and whether the
unit is moving in massed ranks. The path queue persists in order. Terrain
clearance, search queues and steering snapshots are rebuilt from the world
when the simulation resumes.
Each object also carries its stealth capability, grant, cloak and detection
deadlines, and opacity pulse. The Black Market check starts from its
constructor value after load, as it does in C++.
An aircraft following linked waypoints also saves its current map waypoint.
The receiving map supplies the outgoing links when that leg ends.
Queued Particle Uplink strikes and active beams save the firing cannon's steering,
swath, damage type, death type, and effect definitions and timing. The active
beam retains those rules after the cannon is destroyed.
The world includes ordered requests and pickup history. Player records carry
rank, research, statistics, Academy counters, and sabotage deadlines. The
script runtime record carries the side-script lists and their continuation. The
TeamFactory record retains exact team instance identities and ordered membership.
Paradrop, leaflet drop, and Sneak Attack records include the ordered pulses
that have yet to fire.
The required partition record saves cell membership, pending work in order,
and cash and threat totals for the admitted grid. Each installed weapon
stores its firing deadlines, FX deadline, and barrel cursor with its slot.
Object records preserve sale and reconstruction status and whether construction
has already admitted its power change. A garrisoned building carries its original
team instance ID, which is resolved against the saved TeamFactory.
Lifetime, deletion, HeightDie, FireWeapon, EMP, and FireOCL state travel
with the object and are validated against receiving module definitions.
A transport also saves whether its initial payload has already been created.
Weapon and armor set selection, the active rider binding, and Drawable model
conditions are stored directly on the object.
Capture and charge-planting continuations stay with the actor. A riding
hijacker reattaches to its saved vehicle after all objects have been admitted.

A queued shot carries the stream name and slot resolved when the weapon
fired. The same binding follows the projectile into flight.

Each active combat particle system stores its attachment directly, including
the source object, local offset and rotation, lifetime, and authored bone
name. Pending attachments to deleted objects resume their normal detach on
the receiving particle manager's next attachment check.

The session camera record stores the current view, motion, rotation, settings,
and pending camera commands. The archive can also carry native input state.

The loader validates the archive, ownership references, and receiving
templates before applying the snapshot. Post-load processing restores
client drawables against the receiving objects and restarts eligible
ambient audio on the receiving mixer.

## Determinism

Persist maps as a BTreeMap or as sorted rows. Encode object records by
ObjectId and admit them in the saved global list order. This preserves
the original game's object and team visitation rules. Identical typed
records produce identical archive bytes. Save/load tests also exercise
continued simulation after restore in independent worlds.
