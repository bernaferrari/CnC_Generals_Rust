# Frontier Isles

## Operation Breakwater

From GeneralsRust run

```sh
cargo run --locked -p generals_frontier_isles
```

Escort three trucks through the pass, across the river and into the depot. At least two must survive. The convoy stops at each checkpoint. You can issue orders during a stop or pause at any time with **Space**. Press Space again to continue.

- Click a green vehicle to select it. Click terrain to send the selection there. Right-click always issues a move. **Esc** selects all and cancels targeting.
- Escorts engage nearby raiders automatically. **F** returns the selected units to convoy duty.
- Send an escort to either supply post to collect two supplies once. Each checkpoint also grants one supply.
- Repair restores up to 40 health per surviving friendly vehicle. Reinforce adds one escort up to six. Air support takes a second to arrive and hits enemy vehicles inside the marked area.
- Zoom toward the pointer with the wheel, drag to pan and press **0** to fit the valley.

Use `--silent` to disable audio or `--demo` for an automated opening you can take over. The mission uses its own fixed-step simulation, WGPU terrain, installed W3D models, cached directional views and GPUI controls. It requires a GPU. It is a single scenario with no persistent campaign or saved progress.

## Frontier Isles board

A standalone turn-based island economy for two to six commanders. From GeneralsRust run

```sh
cargo run --locked -p generals_frontier_isles -- --board --players=6 --setup
```

Click a faction to cycle USA, China and GLA. Every seat has its own number, color, roads, buildings, supplies and score. Even six commanders from the same faction compete independently. P1 is human. Click AI on any other seat to share the screen locally. Pass the device when prompted.

Choose **Shuffle island** to preview another layout. Every island has 19 adjoining hexes, even with six seats. Every home borders three different resources. Drag the board to pan. The wheel zooms toward the pointer. Select a commander in the roster to inspect their base, then select them again or press **Fit** to return to the island. The curved arrows turn the board in 30° steps.

## Play

Spend up to three actions per turn. Click a junction and confirm in the sidebar. A road costs one timber and one fuel. At a road end, an outpost costs one timber, one steel and one grain. Upgrade an outpost to a city with two steel and two grain.

The next harvest lists the two producing resources. Each adjacent outpost collects one per producing tile at round end, each city two. Forests supply timber, mountains steel, refineries fuel and farms grain.

Use **+1** for a supply drop or select a resource to offer and another to receive. The port trades two for two. Either costs one action. A consenting player can trade one for one once on your turn without spending an action. An accepted player trade commits your earlier moves.

### Factories and conquest

Select **Forces** to start at home. A factory costs one timber and two steel at any owned outpost or city. Produce a squad there for one steel and one grain. A junction holds up to six squads. Select a stack and choose an adjacent destination. Check the outcome, then confirm for one fuel. **Select** switches to a friendly destination instead of moving there.

All squads at the origin travel together. Claiming an empty junction creates a road. On attack, defense equals the stationed squads plus one for an outpost or two for a city. A larger force takes the junction and its factory, loses squads equal to the defense and replaces the old road connections with a road from the origin. Otherwise the defenders lose one squad per attacker and keep the junction. Home bases are protected.

**Raid convoy** spends one fuel and one action for three of the displayed resource, once per turn.

### The depot

Select **Depot** to inspect the six central corners. Hold at least one to deliver two of the requested resource for one point and one action. Each commander can deliver once per scoring period. At the end of rounds 3, 6, 9 and 10 the sole leader in corners gains two extra points. Ties cancel that bonus. Contract points are yours to keep even if someone captures the junction.

After ten rounds the highest score wins. Each outpost scores two, each city four and every three roads one. Tied leaders share victory.

## Implementation

The game uses the Generals installation finder, BIG archive reader, W3D mesh loader and GPUI stack. The mode renders its own depth-tested WGPU scene. GPUI displays a cached frame between camera and board changes. The board’s software fallback draws simpler, untextured models.

Point `GENERALS_ASSETS_DIR` at the Zero Hour installation and `GENERALS_BASE_DIR` at the base game if automatic discovery misses either. Both installations contribute W3D models and textures. Loose files in `FRONTIER_W3D` override archive entries. Missing models have procedural substitutes. No game assets are bundled.

Moving vehicles and aircraft use cached views of W3D models, with separate projected shadows. Combat resolves in the turn rules independently of presentation time. The prototype supports local play only and has no saved matches.

## Verification

Run `cargo test --locked -p generals_frontier_isles` for portable rules and camera tests. With both games installed and a GPU available, add `-- --include-ignored` to verify the texture bindings and render all six vehicle portraits.

For reproducible board starts with `--board` use `--seed=7` and `--theme=0` (Emerald Coast), 1 (Desert Dawn) or 2 (Frost Harbor). The optional `--round=5` simulates four rounds using AI decisions. Use `--focus=1` to open on P1's base or `--depot` for the central corners. The optional `--demo-raid` spends the first action on a convoy raid after two seconds when available.
