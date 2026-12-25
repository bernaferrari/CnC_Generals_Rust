# GeneralsThree

A fast, modular **TypeScript + Three.js** renderer for **Command & Conquer: Generals – Zero Hour** connected to the unchanged **Rust simulation engine** (`GeneralsRust/`) via a thin local HTTP + WebSocket bridge (`generals-three-bridge`).

Everything outside the renderer — `GameLogic`, `Sim`, AI, physics, combat, economy, INI/BIG/W3D/map loading, and `PresentationFrame` generation — remains authoritative inside `GeneralsRust/`.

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

### 2. Offline Shader Prototype Mode (No Rust build needed)
Visit http://localhost:5173/?demo=1 for the procedural river skirmish. With no bridge, the default URL first looks for a local `.local/packs/lone-eagle` recording and falls back to this demo.

### 3. Capture a battle for offline viewing

Run these commands from `GeneralsThree` with the retail assets installed.

```bash
npm run bridge -- --export-pack .local/packs/lone-eagle-enhanced --export-frames 75
npm run dev
```

Open [the captured match](http://localhost:5173/?pack=/.local/packs/lone-eagle-enhanced). A capture that starts with a fade holds on its last frame. Press Play to restart or enable Loop to repeat it. Older packs still load. Re-export them with the current bridge to include per-face W3D textures and bridge models.

Use the default WebGL 2 backend for layered terrain, flowing water, projected fog of war, contact shading and FXAA. The experimental `?backend=webgpu` path uses simpler terrain and water materials and skips the WebGL post-processing pass. To run a second live bridge on a different port, use `BRIDGE_PORT=4181 ./dev.sh` and open the URL Vite prints.

### 4. Preview a strike

Press **F1 → Replay & Perf → Preview Combat Effects**. Use the timeline to switch effects, pause, step by one logic tick or change speed. The preview plays a synthetic 30 Hz recording over the current offline pack or the procedural river map. It never issues orders or changes game state. A connected live match keeps running while you preview.

| Scene | Paused example |
|---|---|
| Nuclear missile, pressure wave, mushroom cloud and fallout | [Frame 125](http://localhost:5173/?effects=nuke&tick=125) |
| Guided missile volley and dispersing wakes | [Frame 97](http://localhost:5173/?effects=missile&tick=97) |
| Chain reaction, fuel explosion and napalm | [Frame 62](http://localhost:5173/?effects=explosion&tick=62) |
| Toxin, anthrax and gamma clouds | [Frame 117](http://localhost:5173/?effects=toxin&tick=117) |
| Tactical nuclear shell and radiation field | [Frame 137](http://localhost:5173/?effects=radiation&tick=137) |

Remove `&tick=…` to autoplay. Combine with a [local scene pack](http://localhost:5173/?pack=/.local/packs/lone-eagle-enhanced&effects=nuke) to use its assets. Replay and live rendering use the same combat effects. For the full lighting, depth-aware smoke, bloom and heat distortion, keep post processing on in WebGL 2. Disabling post processing or using WebGPU switches the gas to a less expensive sprite approximation.

For a demolition scene with the retail buildings, run this from `GeneralsThree` and open [Tournament Desert](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke).

```bash
npm run bridge -- --map "maps/tournament desert/tournament desert.map" --export-pack .local/packs/desert-damage --export-frames 4
```

Compare [the intact site](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke&tick=44), [the blast](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke&tick=67) and [the ruins after fallout clears](http://localhost:5173/?pack=/.local/packs/desert-damage&effects=nuke&tick=1020). The missile hits at tick 45. The pressure wave reaches the outermost targets 28 ticks later. The 200-unit radiation field starts at tick 98 and lasts 30 seconds. The tactical cannon leaves a smaller 50-unit field. Both pulse every 23 ticks. Ordinary buildings resist radiation. The blast can still bring them down.

Live games use Rust’s damage results. The bridge reports visible deaths, missile paths, hazard doses, wind and pressure fronts. Three.js reconstructs static scenery damage from impacts and estimates the ground film on a 16-unit grid using source strength, terrain and elapsed ticks. Rust keeps its own evolving landscape simulation.

Only the standalone preview computes hits against stationary actors. New packs provide Rust armor multipliers, airborne status and collision bounds on the last recorded frame, plus available damaged and ruined W3D models. Older packs use stock armor estimates, selection bounds and procedural rubble. Seeking back before the strike restores the scene.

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
  src/combat.rs                         # Visible missile history, strikes, damage fields and wind
  src/wire.rs                           # Y-up wire protocol (World, Frame, W3DModel, Commands)
  src/assets.rs                         # BIG archive mounting, W3D->JSON, DDS/TGA->PNG decode
  src/session.rs                        # HeadlessSkirmish + PresentationFrame 30 Hz driver
  src/server.rs                         # Hyper HTTP/1.1 + Tokio-Tungstenite WebSocket server

GeneralsThree/src/
  protocol/                             # Wire types, base64 TypedArray codecs, FrameInterpolator, OfflineDemoProvider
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
