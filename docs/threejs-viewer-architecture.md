# A standalone Three.js renderer for Generals

**Decision proposal** · TypeScript, Three.js, local browser · Based on [the shared Rust branch at 18f71ddfff](https://github.com/bernaferrari/CnC_Generals_Rust/tree/18f71ddffff0d0f70a2e8de44fb08e988880a7bd)

Develop the viewer as an independent project named `generals-three`. Give it a folder of captured data and let it draw, pause, scrub, inspect, and compare a battle. The first useful result is a reproducible scene where we can change a shadow or material, reload it, and see exactly what changed at the same tick. The Rust game keeps shipping with wgpu.

The experiment asks two questions. Can we fix visible defects faster in Three.js? Can it sustain the same scene complexity at a comparable frame cost? An attractive still answers neither. The decision needs a moving scene, a reproducible defect, and measurements.

[Isolation](#isolation) · [Available inputs](#available-inputs) · [Application design](#application-design) · [Capture format](#capture-format) · [Rendering](#rendering) · [Evaluation](#evaluation) · [Delivery stages](#delivery-stages) · [Live integration](#live-integration)

## Included prototype

The [standalone project](../experiments/generals-three/README.md) runs without game data. Open the portable `field-view.html` build and choose **Open trace** to read a local JSON file. The initial adapter consumes only identity, team, position, template, and yaw. It uses a single session with in-memory playback, anonymous vehicle markers, and a generated grid. It does not decode retail actors, run gameplay, or implement the proposed capture pack. The remaining sections describe the target design.

## Isolation

The only shared interface is a set of files. Open a short trace directly or import copies into a viewer-owned directory. The game never imports the viewer or waits for it. The viewer has no access to a running game.

```text
Existing game or offline tools                 Separate repository
                                               generals-three/
  Gameplay trace JSON  ──── copy ───────┐       tools/import/  (Node, TypeScript)
  Actor library        ──── copy ───────┼───────────┘  │
  Optional map data    ──── copy ───────┘              ▼
                                                .local/packs/<id>/
  Reference PNG        ──── copy ──────────────►       │
                                                       ▼
  No game installed?                            Browser viewer
  Generated fixtures  ─────────────────────────► replay → scene → canvas
                                                          │
                                                          ▼
                                                .local/reports/<run>/
```

| Boundary | Rule | Verification |
| --- | --- | --- |
| Source | The prototype lives on a separate branch under `experiments/generals-three`. Copy that directory into its own Git root alongside the game for ongoing work. | Clone the viewer alone and run its generated scene. |
| Build | Own package manifest, lockfile, TypeScript settings, dependencies, and CI. No Cargo dependency, workspace membership, source generation into Rust, root scripts, or shared build cache. | Run install, type check, test, and build on a machine without a Rust toolchain. |
| Files | Import an explicit copy of selected inputs. Write exclusively under the viewer root or a new viewer-owned temporary directory. Reject symlinks and paths escaping the selected input. | Run the importer against read-only inputs and compare file digests before and after. |
| Runtime | Use a local browser tab. No native window embedding, process injection, IPC, shared memory, or game launch. No writes to game options, saves, archives, caches, or logs. | Start with the game closed, then open and close the viewer during a game. The game has no dependency on the viewer. |
| Distribution | Commit only code, generated test data, and fixtures approved for redistribution. Keep local packs, references, traces, and reports ignored. Serve only the chosen pack and viewer build on loopback. | Check the release archive and reject any dependency on a local game path. |
| Removal | Delete the viewer checkout and its own output. | No game rollback, configuration change, or rebuild is required. |

Running two GPU applications can still change frame times. Run benchmarks sequentially. Keep the native game, network code, and sealed modules outside the experiment.

## Available inputs

There are three different levels of evidence. A **fixture** tests a rendering technique. A **gameplay trace** reproduces recorded object state. A **visual capture** reproduces the decisions a particular camera and player actually saw. The viewer displays the level and any missing inputs on every comparison report.

| Existing input | What we can use | What remains unknown |
| --- | --- | --- |
| [Trace writer](../GeneralsRust/Code/Main/src/bin/deterministic_trace_dump.rs) and [TraceObject](../GeneralsRust/Code/Main/src/deterministic_trace.rs) | `generals.frame_trace.v2` has numbered frames, object IDs, templates, teams, positions, orientation, health, commands, and events. The writer supports `smoke_attack` and `lone_eagle.v1`. | Final model choice, per-player visibility, displayed bones, camera, shadow policy, and particles. A trace can contain units a player cannot see. |
| [Bundled Ranger](../GeneralsRust/Code/Tools/field_models/README.md) | A convenient local GLB for inspecting material colors, joint-local geometry, and orientation. | The model relies on the game's rig. Its preview pose cannot validate a walk cycle. |
| [Actor library writer](../GeneralsRust/Code/Main/src/assets/models/convert.rs) and [GLB format](../GeneralsRust/Code/Main/src/assets/models/geometry_glb.rs) | Standard vertex attributes and indices plus version 2 of `GENERALS_actor`. The extension contains compressed metadata. Texture and clip records can live in separate packages. | A conventional glTF loader alone cannot reconstruct the W3D material passes, attachment rules, or joint-local animation. |
| [Map data](../GeneralsRust/Code/GameEngine/Common/src/map_data.rs) | Reference for height samples, borders, water, tile classes, and cliffs. | The actor converter does not export a renderable terrain pack. Getting real terrain into the viewer is a separate deliverable. |
| [Golden capture](../GeneralsRust/Code/Main/src/bin/golden_capture.rs) | Reference images for Shell and Lone Eagle at a requested frame. | A matching frame number across two tools does not establish a matching camera, viewer, scenario, or tick phase. |
| [PresentationFrame](../GeneralsRust/Code/Main/src/presentation_frame/frame.rs) and [NativeFrameRenderReceiver](../GeneralsRust/Code/Main/src/graphics/render_pipeline/native_frame_receiver.rs) | Design references for a future visual capture. | Serialization skips dynamic lights, ghost state, and other fields. Native drawing still resolves poses, filters, tree motion, and water tracks. No complete portable visual stream is assumed. |

### A verified first scene

I ran the existing local debug binary with the arguments below in an empty temporary directory. It wrote six frames, numbered 1 through 6. At frame 1, object 1 was `TraceHumvee` at `[0, 0, 0]`, targeting object 2, `TraceTechnical` at `[10, 0, 0]`. This gives the importer an exact, small acceptance case. It does not establish retail asset compatibility.

```sh
# Optional input generation with an existing binary. Run in a viewer-owned folder.
"$TRACE_DUMP" --scenario smoke_attack --frames 6 --output smoke.json
```

Here `TRACE_DUMP` is the absolute path to an existing `deterministic_trace_dump` executable. This is a manual source of test data. The viewer never invokes it. For a clean checkout, generate an equivalent two-object fixture in TypeScript with an additional moving object and a known turn. Keep generated and captured data separately labeled.

## Application design

Use strict TypeScript, Vite, a single npm package, and a small DOM inspector. Pin an exact Three.js release and compatible types in the viewer lockfile. Use the Node test runner for data and math tests, and Playwright for browser behavior and captures. A single imperative render loop owns the canvas. UI controls send commands such as `seek(120)` or `isolate(actorKey)` to the viewer session. They never allocate per-unit UI components.

Use [WebGPURenderer](https://threejs.org/docs/pages/WebGPURenderer.html) and await initialization before loading a scene. Record the actual backend. Three.js can fall back to WebGL 2. Run a separate compatibility smoke test there and keep those timings separate. Begin with built-in materials. Introduce Three.js Shading Language (TSL) only for a demonstrated missing effect, such as a team-color mask or a terrain blend.

### Proposed source layout

```text
generals-three/
  package.json, package-lock.json, tsconfig.json, vite.config.ts
  src/
    format/       pack schemas, version checks, canonical units
    playback/     frame index, seeking, interpolation, event sampling
    scene/        entity identities, view state, attachment transforms
    three/        renderer, camera, GPU resources, passes, picking
      actors/     rigid batches, skeletons, pose palettes, team colors
      world/      terrain chunks, roads, vegetation, water, shroud
      effects/    decals, lights, particle pools, trails
    inspector/    playback controls, overlays, frame comparisons
    app/          viewer session, input, resize, startup and teardown
  tools/
    import/       trace-v2, actor-v2, map, visual-capture adapters
    fixtures/     generated rigs, ramps, shoreline, moving crowds
    compare/      capture runner, image differences, timing reports
  tests/          contract, transform, lifecycle, browser, performance
  .local/         inputs, packs, reports, and temporary files, all ignored
```

`format` and `playback` have no DOM, Node, or Three.js imports. Node tools read files and emit packs. The browser consumes packs through a narrow reader that can fetch a manifest, a chunk, or an asset by ID. Only `three` owns Three.js objects. The inspector reads plain summaries and never traverses the scene graph to discover state.

### One viewer session owns one scene

1. A session validates the manifest and opens the selected tick range. A worker decodes the next chunk while the main thread prepares visible assets. Transfer decoded buffers once and keep a bounded cache.
2. Playback samples the selected time. The scene reconciler creates, updates, and removes entries by identity. It shares immutable meshes and textures between actors. Each actor owns its pose, visibility, and instance slot.
3. The renderer updates only changed instance ranges, joint palettes, and world textures. All passes use the same sampled pose. Picking resolves a batch slot back to the same entity identity.
4. The inspector receives counters after rendering. Updating charts at a lower rate keeps the DOM out of the frame loop.
5. On pack change, cancel pending reads, increment the session generation, and discard late worker replies. Release instance slots, materials, textures, render targets, and listeners. On device loss, pause and rebuild from the last accepted pack and tick. Closing one viewer must leave a second viewer untouched.

## Capture format

The proposed `viewer-pack/1` is owned by the viewer. The first implementation can read a short trace directly in memory. Introduce a pack when the first scene needs external assets or seeking through a long recording. Never copy internal Rust structs, pointer identities, or GPU handles into the format.

### Manifest and streams

| File | Required content |
| --- | --- |
| `manifest.json` | Format version, source kind and revision if known, scenario, capture ID, tick rate, first and last tick, coordinate conventions, enabled streams, bounds, and an index of files with byte counts and digests. |
| `assets.json` | Stable asset IDs mapped to local files, format versions, units, pivot, model basis, submeshes, material slots, and missing dependencies. Keep template-to-model overrides in a separate, explicit table. |
| `frames/000000.json` | A chunk of full snapshots with ordered ticks. Start with 30 ticks per chunk. Include camera and player ID only when recorded. |
| `world/` | Optional terrain vertices or height samples, cell diagonals, tile layers, roads, water polygons, static placements, and origin. |
| `poses/`, `fx/`, `visibility/` | Optional displayed joint transforms, submesh visibility, ordered effect events, and player-specific shroud updates. Each record carries the same capture ID, epoch, and tick as its frame. |
| `reference/` | Optional images with projection, viewport, tick phase, quality settings, and source renderer. Keep C++ and Rust references distinct. |

The following sketch describes the normalized values after decoding. The browser never needs a game archive path.

```ts
type Vec3 = readonly [number, number, number]
type Quat = readonly [number, number, number, number] // x, y, z, w

interface ActorSample {
	readonly id: number
	readonly generation: number
	readonly template: string
	readonly modelId?: string
	readonly position: Vec3
	readonly rotation: Quat
	readonly scale: Vec3
	readonly team: string
	readonly poseId?: string
	readonly discontinuity: boolean
}

interface VisualFrame {
	readonly epoch: number
	readonly tick: number
	readonly actors: readonly ActorSample[]
	readonly cameraId?: string
	readonly visibilityId?: string
	readonly effects: readonly { ordinal: number, assetId: string, position: Vec3 }[]
}
```

A missing stream means *unknown*. The importer records whether each channel is captured, derived, generated, or absent. A yaw-only trace can supply a derived quaternion. It cannot supply a tank's turret orientation. The diagnostic view may use a gray proxy for an unknown template. A fidelity run must report that object as unresolved.

Reject unsupported major versions, invalid lengths, duplicate IDs within a tick, non-finite transforms, and references outside the pack. The pack builder writes into a new directory and publishes its manifest last. Keep the last working session if validation fails. For larger captures, measure JSON decode and memory before introducing little-endian typed arrays. A buffer descriptor must specify component type, stride, count, byte range, and semantic. Keep the same logical schema and round-trip a known frame through both encodings.

### Time, identity, and seeking

Use the original 30 logic ticks per second unless the source explicitly specifies another rate. A request for tick 37 displays exactly tick 37. Normal playback derives fractional tick time from a monotonic clock and a playback origin. Rendering 120 frames per second never advances gameplay.

- Key an object by capture, world epoch, object ID, and birth generation. When a trace lacks birth information, start a new lifetime after absence or a template change. An ID reused without an observable break remains ambiguous.
- Interpolate only between consecutive ticks of the same continuous lifetime. Use linear interpolation for position and shortest-path rotation for orientation. Snap at teleports, spawns, resets, and gaps. Hold discrete values until their tick. Capture mode disables interpolation.
- A full snapshot owns membership. If an object disappears, release its slot. Preserve the recorded death pose until removal if the source supplies one. Health alone cannot decide when to hide a body.
- Identify an effect by epoch, tick, and ordinal. Seek by restoring a checkpoint and replaying its ordered events through the requested tick. Repeated draws of a paused frame never spawn effects again. Until checkpoints exist, recompute from the start of a short clip.
- Preload adjacent chunks. When input falls behind, pause at the last complete frame and show buffering. Never extrapolate a battle or silently drop a capture tick.

### Coordinates and projection

Keep input data in game coordinates. At the scene boundary map a game point `(x, y, z)` to Three.js `(x, z, -y)`. This rotates the ground into XZ, preserves handedness, and maps positive game height to positive Y. One scene unit equals one game unit. For a transform expressed in game axes use `B M B⁻¹`, where `B` is that basis rotation. A glTF asset already in viewer axes needs only the declared asset-local correction. Applying the conversion again to a child joint causes mirrored or drifting attachments.

Treat trace yaw as radians with forward `(cos θ, sin θ, 0)` for the proxy. Validate the actor's authored forward direction separately using cardinal headings and an asymmetric model. Test an elevated muzzle, a sloped cell, a projected shadow, and a known pixel under the cursor. For exact camera matching, record eye, target, up, vertical field of view or orthographic bounds, clipping planes, viewport, and any projection offset. Rebuild the projection for the active backend. Validate projected landmarks before comparing shading.

## Rendering

### Three asset paths

1. **Generated fixtures** use simple geometry, known colors, and prescribed transforms. They exercise the full playback loop without game data.
2. **Ordinary glTF** uses [GLTFLoader](https://threejs.org/docs/pages/GLTFLoader.html) for a self-contained preview. Inspect the Ranger's `extras.joint` bindings in its authored preview pose. Load a separate rigged test file to verify skinning. Only admit local buffers and textures.
3. **Original actor packages** go through an offline TypeScript adapter. Scan a copy of `original/v2` for extension keys. Read the GLB header, JSON, binary ranges, and trailing `GCRC`. Check the checksum and bound decompression before decoding Zstandard and MessagePack. Validate the exact record shape for each supported version. Follow clip and texture keys, preserve texture origin and mip levels, and emit resolved asset records. Reject unsupported encodings with the offending key. Never repair the source cache.

[Package lookup](../GeneralsRust/Code/Main/src/assets/models/packages.rs) derives filenames from normalized keys. The importer reads the embedded keys instead of guessing names from filenames. A cache populated during play can be incomplete. Record missing dependencies before benchmarking. If generating a separate library manually, use an absolute viewer-owned `GENERALS_MODEL_LIBRARY` for that command only. Keep game settings unchanged.

Prefer captured joint palettes for a fair renderer comparison. Implementing a second W3D animation evaluator introduces a separate source of pose errors. For an authored joint-local vertex, apply its recorded joint transform and then the actor root exactly once. Mark world-space palettes explicitly. A muzzle flash, weapon, selection marker, and shadow must all agree on the same displayed root and attachment transform.

### World and passes

| Stage | Implementation | First diagnostic |
| --- | --- | --- |
| Terrain | Start with a flat grid. Next use a generated sloped patch. For retail terrain, import a copied map offline into indexed chunks with a shared edge sample, explicit diagonals, border offset, and tile UVs. Support one map version first. | Show wireframe, tile IDs, and seam heights. Verify the reference spacing of 10 world units and height scale of 10/16 for the applicable map data. |
| Visibility | Resolve per-view membership before populating color, shadow, selection, and picking lists. Use a world-projected shroud texture. Only display a remembered building from its recorded ghost state. | Toggle one unseen unit and check all passes for leaks. Without this stream the viewer is omniscient. |
| Opaque actors | Group repeated rigid parts by geometry, material, layer, and shadow settings with [InstancedMesh](https://threejs.org/docs/pages/InstancedMesh.html). Keep independent poses for animated actors. Start with small CPU-updated rigs. | Compare unit counts, root axes, team masks, and draw calls. Refresh batch bounds when actors move. |
| Lighting and shadows | Start with one directional light and ambient fill. Use a stable shadow region around the camera. Keep optional projected contact shadows separate. Reuse the color pass pose for casters. | Freeze the first airborne frame, landing, and fade. Check foot contact and double darkening. |
| Water, decals, and effects | Separate opaque depth, terrain overlays, shoreline, water, blended particles, and additive lights. Store blend mode, depth writes, alpha test, and sort key per material. Match source ordering on tested scenes. | Isolate a shoreline with a blast behind it. Verify transparency and shroud at the water edge. |
| Output | Mark color textures as sRGB and masks as data. Light in linear space and convert once for display. Disable exposure effects and post-processing in reference mode. | Compare an unlit color strip, then ambient, directional, shadow, and final color outputs. |

The pass order is a starting design. Verify it against the [native forward pass](../GeneralsRust/Code/Main/src/graphics/render_pipeline/forward_render/frame_render.rs) and original observations for each scene. Keep one renderer with named comparison settings. An optional art-direction preset may add soft shadows, grading, and richer water after the reference capture is stable.

### Diagnose a defect before changing a shader

For a soldier whose shadow separates in flight, pause on the first bad tick. Display the recorded root, foot joints, caster bounds, terrain sample, light direction, and resulting shadow. If the root and joint data are missing, report a capture gap. If the mesh and caster use different samples, fix scheduling. If the caster is correct but the projected edge detaches, inspect bias and filtering. Save the tick and camera as a regression case. This is the kind of investigation the viewer needs to make faster.

## Evaluation

### Compare the same work

Use the smoke trace for importer correctness and generated crowds for stress testing. Use Lone Eagle for the first map comparison if matching world data exists. Heartland is the desired crowded combat case. The inspected trace tool has no Heartland switch, so its capture is a separate dependency. Do not label generated movement as a recorded Heartland battle.

For each comparison, save the revision, source kind, asset and input digests, camera, viewer, viewport in physical pixels, tick range, interpolation setting, renderer backend, GPU, browser and OS versions, quality settings, and missing channels. Reject a visual comparison when required fields differ. A Rust screenshot is a regression reference. Only a matched original capture supports a claim about C++ parity.

| Question | Evidence | Proposed pass condition |
| --- | --- | --- |
| Did import change the scene? | Compare every input ID, template, position, and heading at the same integer tick. Test empty frames, removal, reappearance, rewind, and yaw wraparound. | Exact membership and no deviation beyond floating-point conversion tolerance. |
| Are the cameras aligned? | Project at least four widely separated landmarks, including one elevated point. | Each lands within one physical pixel at the comparison resolution. Otherwise stop before shading comparisons. |
| Are transitions correct? | Film a turn, fire, launch, landing, disappearance, and a shroud boundary. Review adjacent ticks and masked differences for actors, water, and terrain. | No one-tick early or late event, leaked hidden actor, persistent duplicate effect, or detached attachment. |
| Does the viewer scale? | Compare generated 128 and 1,024 actor clips. Capture import latency, peak memory, CPU preparation, submission, GPU timing when available, draw calls, upload bytes, and frame intervals. | No sustained memory growth after ten reloads. For the agreed scene and hardware, target p95 frame intervals of 16.67 ms at 60 Hz. Evaluate 8.33 ms at 120 Hz separately. |
| Does Three.js save engineering time? | Fix the same reproducible material and shadow problems on each path. Include capture preparation, debugging, and regression tests. | Both fixes take less total time in the viewer and pass the same visual checks. Report actual hours. |

Warm up for 10 seconds, then collect three 60-second runs per configuration at 1920×1080 and 3840×2160. Report median, p95, p99, worst frame, and cold-start shader stalls separately. Keep the tab visible, set a fixed drawing-buffer size, and state the refresh cap. If timestamp queries are unavailable, mark GPU time unknown. CPU submission time does not measure GPU completion.

Compare renderer-only work with renderer-only work. A trace viewer excludes pathfinding, simulation, and native UI. Its FPS cannot establish how fast a live replacement would run. When measuring the whole application becomes possible, include extraction, transport, decoding, the game tick rate, and host compositing.

### What would justify a migration?

Keep the viewer as an inspection tool if it makes diagnosis easier but cannot reproduce the real scene. Stop expanding it if matching one actor requires duplicating the entire native draw-state machine. Consider live integration only once a real map, one animated unit with attachments, a visibility transition, and one crowded clip pass the relevant checks. Require a separate decision before replacing any production renderer.

## Delivery stages

These are engineering estimates for one developer familiar with this repository. They describe effort per stage, exclude waiting for unavailable capture inputs, and do not promise a complete rewrite. Track implementation work in Beads.

| Stage | Deliverable and decision | Estimated effort |
| --- | --- | --- |
| 0. Standalone replay | The accompanying prototype opens a local short trace, draws team-colored proxies, and supports pause, step, orbit, zoom, and seek. It includes a generated formation. | Included |
| 1. Actor inspection | Load an ordinary GLB, then one copied original package. Show the binding hierarchy, material slots, missing dependencies, and a verified rest pose. Decide if metadata decoding is affordable. | 2–5 days |
| 2. Terrain and camera | Validate one slope and a chunk seam, then import one real map patch with correct spacing, borders, blend layers, and camera landmarks. | 4–10 days |
| 3. Motion and visibility | Obtain a self-contained visual clip with pose palettes and per-view visibility. Draw one moving actor, muzzle attachment, shadow, and shroud transition. If the capture is missing, stop the parity claim here. | 5–10 days after data exists |
| 4. Battle evaluation | Add limited effects and water, profile both crowd sizes, reproduce two visual bugs, and produce a matched comparison report. | 5–10 days |
| 5. Optional live feasibility | Test the cost of transporting already-resolved visual data outside the production game. Make a separate decision on host integration. | Scope after stage 4 |

The first three to five days can establish import feasibility and iteration speed. A matched battle requires more evidence. The highest-risk dependency is obtaining final draw decisions without rebuilding the pipeline in TypeScript.

## Live integration

This section describes a possible later design. The file-based viewer remains useful without it. The current scope excludes changes to the Rust game.

A future producer would need to expose **resolved visual data** after the client has selected models, transforms, visibility, attachments, and effects for the same tick. A separate tool may consume a documented public output if one becomes available. If the only way to obtain it is to add a Rust exporter, that requires a new decision. Never read process memory or silently add capture hooks to the renderer.

- Start with a TypeScript replay server that streams an existing pack over a loopback-only connection to exercise buffering. Keep all gameplay input disabled. This measures delivery cost without running the game.
- Send a manifest once, bind immutable assets by ID, and identify each frame by capture, epoch, sequence, and tick. Begin with full snapshots. Add deltas only after profiling, with a required base sequence and a full snapshot after reconnect or reset.
- Keep a bounded queue. For interactive inspection, skip superseded complete snapshots and mark the discontinuity. For exact capture, fail the recording on a gap. A slow viewer must never stall simulation.
- Measure bytes before choosing a transport. At 1,024 actors, a 64-byte root record at 30 Hz costs about 1.88 MiB/s. Adding 48 joints per actor at 48 bytes per joint costs another 67.5 MiB/s before framing or compression. Record only the needed palettes and measure CPU copying before pursuing shared memory.
- Keep the game authoritative for gameplay, simulation time, model selection, and line of sight. Camera inspection is local. Desktop input routing, UI composition, audio, command submission, and multiplayer remain outside this design.

If the live experiment fails, the team still has reproducible captures and an independent viewer. No game code needs to be reverted.
