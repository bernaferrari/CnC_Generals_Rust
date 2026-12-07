# GeneralsRust save format

GeneralsRust writes one typed save layout for the initial release. The
archive and world record both use version **0**. The loader rejects any
other version before decoding that record's body. There is no converter
for development saves or retail C++ saves.

## File layout

The generals-save crate owns the envelope. An eight-byte GZHRSAV magic
value is followed by the little-endian uncompressed size, a bounded
metadata frame for save listings, and the zstd-compressed archive. Main
owns the archive body and reads it with bincode's fixed-integer,
little-endian configuration. The compressed frame must decode to exactly
the declared size, and the archive decoder must consume the entire body.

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
