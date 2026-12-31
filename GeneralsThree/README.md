# GeneralsThree

The official game client uses Rust and wgpu in `GeneralsRust/`. GeneralsThree is an experimental TypeScript and Three.js client. It connects to the same Rust simulation through a local HTTP and WebSocket bridge (`generals-three-bridge`).

Rust owns gameplay, AI, physics, combat, economy, asset loading and `PresentationFrame` generation. Keep gameplay decisions there so both clients can display the same command availability at the same simulation tick.

## Quick Start

### 1. Live Engine Mode (Rust bridge + Three.js)
```bash
cd GeneralsThree
./dev.sh
```
Or run them separately:
```bash
# Terminal 1 — Rust simulation & retail asset bridge (port 4177)
cd GeneralsThree
npm run bridge

# Terminal 2 — Vite + Three.js dev server (port 5173)
cd GeneralsThree
npm run dev
```
Open http://localhost:5173. The top-left badge shows **`LIVE RUST BRIDGE`** when connected.

Use `./dev.sh --paused --demo-orders=false` to start without opening orders.

#### Check live construction in Chrome

Use Node 22.12+ and installed Chrome (or set `CHROME_BIN`). If retail assets are outside the usual search paths, set `GENERALS_RETAIL_CONTENT_ROOT` to Zero Hour and `GENERALS_BASE_DIR` to the separate base game installation. From the repository root run

```bash
cd GeneralsRust
cargo build --locked -p generals-three-bridge
cd ../GeneralsThree
npm ci
npm run test:live
```

The check starts its own bridge and Vite server. It steps a paused seed 42 match, changes selection during placement, builds a power plant, observes a W3D mesh draw with the game camera, then queues and cancels an upgrade and checks the refund. It defaults to WebGL 2. To choose a binary and backend, run `npm run test:live -- /path/to/generals-three-bridge webgpu-native`. The check accepts `webgl2`, `webgpu` (hybrid) or `webgpu-native` and fails on fallback.

### 2. Offline Shader Prototype Mode (No Rust build needed)
Visit http://localhost:5173/?demo=1 for the procedural river skirmish. With no bridge, the default URL first looks for a local `.local/packs/lone-eagle` recording and falls back to this demo.

### 3. Capture a battle for offline viewing

Run these commands from `GeneralsThree` with the retail assets installed.

```bash
npm run bridge -- --export-pack .local/packs/lone-eagle-enhanced --export-frames 75
npm run dev
```

Open [the captured match](http://localhost:5173/?pack=/.local/packs/lone-eagle-enhanced). A capture that starts with a fade holds on its last frame. Press Play to restart or enable Loop to repeat it. Older packs still load. Re-export them with the current bridge to include per-face W3D textures and bridge models.

The default WebGL 2 renderer runs layered terrain, projected shroud, reflections, contact shading, volumetric smoke and FXAA. `?backend=webgpu` keeps the same WebGL scene and runs the final antialiasing and detail pass in WebGPU. The badge shows **WebGL 2 + WebGPU** when available. A failed adapter request or lost device leaves the WebGL path active.

Use `?backend=webgpu-native` for Three.js WebGPURenderer. On a WebGPU device, [Twilight River](http://localhost:5173/?backend=webgpu-native&demo=1) shows flowing water, shoreline foam, caustics, rotor wash and planar reflections. The mirror captures one visible water height at a time. [Nuclear smoke](http://localhost:5173/?backend=webgpu-native&effects=nuke&tick=125) and [toxin clouds](http://localhost:5173/?backend=webgpu-native&effects=toxin&tick=117) use a depth-clipped WGSL volume pass with shared firelight and projected shadows. Disabling post processing selects smoke sprites. Native terrain blends the original layers on the GPU, including cliff projections, surface relief, shroud and track wear. If Three falls back to its WebGL backend, the badge reads WebGL 2 and this mode uses simpler water and smoke. The default WebGL 2 path retains the full GLSL effects. For a second live bridge, run `BRIDGE_PORT=4181 ./dev.sh` and open the URL Vite prints.

**F1 → Renderer → Quality** changes detail during play. Automatic starts from the available CPU threads and responds to sustained slow frames. It requires four fast sampling windows before restoring a higher tier. Use `?quality=high`, `medium` or `low` for repeatable captures. The tiers adjust scene resolution, volume resolution and steps, grass range, reflection size and refresh rate. **F1 → Replay & Perf** shows the active tier. Use the same fixed tier for comparisons.

To prepare optional KTX2 textures for an exported scene, run the following command after export.

```bash
npm run compress -- .local/packs/lone-eagle-enhanced
```

This writes UASTC textures with mipmaps beside eligible PNGs and records them in the pack manifest. It increases pack size on disk. WebGL and WebGPU transcode at load time to a supported device format. Small images, team-color palettes, terrain pixel reads, and legacy packs keep using PNGs. Keep the originals for fallback. Regenerate the sidecars after changing the source art.

In live matches the Vite development server returns PNG immediately on a cache miss and encodes eligible images in the background. Subsequent loads can use KTX2 from `.local/texture-cache-v1`. The proxy checks the bridge PNG by content so replacing the art under the same name invalidates the cache. It runs one encoder at a time and limits queued PNGs to 48 MiB. Direct connections to the Rust bridge still serve PNG.

### 4. Preview a strike

Press **F1 → Replay & Perf → Preview Combat Effects**. Use the timeline to switch effects, pause, step by one logic tick or change speed. The preview plays a synthetic 30 Hz recording over the current offline pack or the procedural river map. It never issues orders or changes game state. A connected live match keeps running while you preview.

| Scene | Paused example |
|---|---|
| Nuclear missile, pressure wave, mushroom cloud and fallout | [Frame 125](http://localhost:5173/?effects=nuke&tick=125) |
| Guided missile volley and dispersing wakes | [Frame 97](http://localhost:5173/?effects=missile&tick=97) |
| Chain reaction, fuel explosion and napalm | [Frame 62](http://localhost:5173/?effects=explosion&tick=62) |
| Toxin, anthrax and gamma clouds | [Frame 117](http://localhost:5173/?effects=toxin&tick=117) |
| Tactical nuclear shell and radiation field | [Frame 137](http://localhost:5173/?effects=radiation&tick=137) |

Remove `&tick=…` to autoplay. Combine with a [local scene pack](http://localhost:5173/?pack=/.local/packs/lone-eagle-enhanced&effects=nuke) to use its assets. Replay and live rendering use the same combat effects. Keep post processing enabled for depth-aware smoke, bloom and heat distortion. **Sound off** enables positional effects for missiles, blasts and contaminated areas. The browser remembers this preference and waits for a user gesture before playing audio.

For a demolition scene with the retail buildings, run this from `GeneralsThree` and open [Tournament Desert](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke).

```bash
npm run bridge -- --map "maps/tournament desert/tournament desert.map" --export-pack .local/packs/desert-damage --export-frames 4
```

Compare [the intact site](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke&tick=44), [the blast](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke&tick=67) and [the ruins after fallout clears](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke&tick=1020). The missile hits at tick 45. The pressure wave reaches the outermost targets 28 ticks later. The 200-unit radiation field starts at tick 98 and lasts 30 seconds. The tactical cannon leaves a smaller 50-unit field. Both pulse every 23 ticks. Ordinary buildings resist radiation. The blast can still bring them down.

Live games use Rust’s damage results. The bridge reports visible deaths, missile paths, wind, pressure fronts and the current ground cells. Each cell carries horizontal position, fallout, gas, dissolved toxin, water depth and saturation. Cleanup can remove the last visible cell while an emitter still exists. A missing grid in a legacy pack or offline rehearsal uses estimates from pulses, terrain and wind.

Static scenery has no actor in the host. Three.js schedules tree collisions along falling trunks and limits fire spread by distance and wind. A missing actor alone never triggers destruction. Confirmed deaths can produce damaged W3D parts, collapsed buildings, vehicle hulls or infantry remains. Crater relief, debris and tread marks are visual. Rewinding clears the tread history. Bridges use the reported damage stage and fall back to tinting or removing the deck when replacement art is unavailable.

Only the standalone preview computes hits against stationary actors. New packs provide Rust armor multipliers, airborne status and collision bounds on the last recorded frame, plus available damaged and ruined W3D models. Older packs use stock armor estimates, selection bounds and procedural rubble. Seeking back before the strike restores the scene.

## Live commands

Select a unit or structure to see commands from the local player’s current CommandSet. Click a queued item to cancel it. Use **Promotions** to spend points on available sciences and **Back to orders** to return. Owned superweapons also appear without selecting the launcher. A charging launcher shows its progress. Select a ready power and click the ground or a valid unit. The neutron missile cursor shows its 210-unit outer wave. Right-click or press Escape to cancel targeting.

The bridge checks the selected source, current command, target type, visibility, cooldown and player permissions before issuing a power. A promotion uses the player’s points and leaves selection alone. Previews, traces and packs send no live orders.

## Controls & Hotkeys

| Control | Action |
|---|---|
| `WASD` / Arrow Keys / `RMB` Drag | Pan camera |
| `Middle-Drag` / `Q` / `E` | Rotate & tilt camera |
| Mouse Wheel | Zoom in / out |
| `LMB` Click / Drag Box | Select unit(s) (`Shift` adds, double-click selects same type) |
| `RMB` Click | Move / Attack target order |
| `F` | Attack-Move |
| `X` | Stop selected units |
| `H` / `Home` | Snap camera to base |
| `Space` | Pause / Resume simulation |
| `F1` | Toggle **Prototype Inspector** |

## Measuring presentation

Run `await window.__generalsThree.runBenchmark(180)` in the browser console. Automatic quality changes pause during the run. Check `width`, `height`, `quality` and `settingsChanged` before comparing results. The `firstDraws` array records when each simulation tick was first drawn relative to the first sampled frame. These browser timings do not measure GPU completion or display scanout. Check `presentation.ticks`, `skippedTicks`, `rewinds` and `p95IntervalMs` before comparing a live match with a recording. A paused capture has no tick interval. Draw totals include the mirror and post passes. Use the same map, camera, resolution, visibility, simulation speed and tick window for a native comparison.

## Prototype Inspector & W3D Asset Lab (`F1`)

- **Renderer & Shaders tab**:
  - Terrain debug modes: `Lit (PBR-lite)`, `Wireframe`, `World Normals`, `Tile Class IDs`, `Height Heatmap`, `FOW Shroud`
  - Live toggles for Fog of War shroud, Real-time Shadows, Retail W3D model streaming, and Health Bar mode
  - Real-time Sun azimuth/elevation/intensity, Ambient, Fog, Camera FOV, Free-Cam unclamp
  - Water optics sliders (Caustics, Shore Foam, Clarity, Wave Speed)
  - Filmic color, exposure, contrast, saturation, vignette, contact shading and FXAA
- **W3D Asset Lab tab**:
  - Search and load **any retail W3D model** from `W3DZH.big` onto an isolated turntable
  - Switch House Color faction swatches (`ZHC*` 16-step luminance ramp + `HOUSECOLOR*` vertex tinting)
  - Inspect mesh counts, triangles, textures, bone hierarchy, animations, and bounding boxes

## Architecture

```text
GeneralsRust/Code/Tools/three_bridge/   # Thin local HTTP + WS bridge (no renderer globals)
  src/actions.rs                        # CommandSet, promotion and superweapon orders
  src/combat.rs                         # Visible missile history, strikes, damage fields and wind
  src/wire.rs                           # Y-up wire protocol (World, Frame, W3DModel, Commands)
  src/assets.rs                         # BIG archive mounting, W3D->JSON, DDS/TGA->PNG decode
  src/session.rs                        # HeadlessSkirmish + PresentationFrame 30 Hz driver
  src/server.rs                         # Hyper HTTP/1.1 + Tokio-Tungstenite WebSocket server

GeneralsThree/src/
  protocol/                             # Wire types, base64 TypedArray codecs, FrameInterpolator, OfflineDemoProvider
  audio/                                # Gesture-enabled Web Audio effects
  assets/                               # TextureCache (with ZHC house-color remap) & W3DModelCache (HTree/HLOD)
  camera/                               # RtsCameraController (RTS + turntable modes)
  input/                                # InputManager (raycast picking, box select, orders, hotkeys)
  renderer/
    terrain/                            # GLSL3 sampler2DArray multi-tile terrain + PCF shadows + roads/bridges/scorches
    water/                              # Depth-based water shader (absorption, foam, caustics, Fresnel)
    entities/                           # Entity reconciliation, interpolation, turrets/rotors/UV scroll, contact shadows
    vfx/                                # Combat history, volumetric fire and gas, ground impacts, missiles, beams and sky
    fow/                                # GPU shroud texture shared across terrain & water
    post/                               # HDR composition, pressure and heat refraction, bloom, filmic grading, FXAA
    overlays/                           # HiDPI 2D canvas (health bars, marquee, pings, floating text, RMB anchor)
    GeneralsRenderer.ts                 # Top-level renderer orchestrator + Model Lab turntable scene
  ui/                                   # Tactical HUD, interactive Minimap, Prototype Inspector
```

## Scripts

```bash
npm run dev         # Start Vite dev server
npm run bridge      # Build & run generals-three-bridge (port 4177)
npm run typecheck   # TypeScript strict type checking
npm test            # Vitest unit tests
npm run build       # Production typecheck + Vite bundle
```

## Bridge HTTP / WebSocket Endpoints

- `GET /api/status` — bridge & simulation health/counts
- `GET /api/world` — map heightmap, texture classes, roads, bridges, water, lighting, fog
- `GET /api/frame` — latest `PresentationFrame` snapshot
- `GET /api/maps` — list all `.map` entries in mounted archives
- `GET /api/models?q=&limit=` — search W3D models in mounted archives
- `GET /api/model/:name` — Y-up serialized W3D model (meshes, HTree pivots, HLOD sub-objects, animations)
- `GET /api/texture/:name` — decoded PNG from DDS (DXT1/3/5), TGA, or BMP
- `WS  /ws` — 30 Hz live frame push + inbound `ClientCommand` JSON messages
