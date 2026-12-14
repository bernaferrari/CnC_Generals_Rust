# Frontier Isles

A standalone turn-based island economy for two to six commanders. From GeneralsRust run

```sh
cargo run --locked -p generals_frontier_isles -- --players=6 --setup
```

Click a faction to cycle USA, China and GLA. Every seat has its own number, color, roads, buildings, supplies and score. Even six commanders from the same faction compete independently. P1 is human. Click AI on any other seat to share the screen locally. Pass the device when prompted.

Choose **Shuffle island** to preview another layout. Two to four seats use 19 tiles, five or six use 37. Every home borders three different resources. Drag the board to pan. The wheel zooms toward the pointer. Select a commander in the roster to inspect their vehicle, then select them again or press **Fit** to return to the island. The curved arrows turn the board in 30° steps.

## Play

Spend up to three actions per turn. Click a junction and confirm in the sidebar. A road costs one timber and one fuel. At a road end, an outpost costs one timber, one steel and one grain. Upgrade an outpost to a city with two steel and two grain.

The next harvest lists the two producing resources. Each adjacent outpost collects one per producing tile at round end, each city two. Forests supply timber, mountains steel, refineries fuel and farms grain.

Use **+1** for a supply drop or select a resource to offer and another to receive. The port trades two for two. Either costs one action. A consenting player can trade one for one once on your turn without spending an action. An accepted player trade commits your earlier moves.

After ten rounds the highest score wins. Each outpost scores two, each city four and every three roads one. Tied leaders share victory.

## Implementation

The game uses the Generals installation finder, BIG archive reader, W3D mesh loader and GPUI stack. The mode renders its own depth-tested WGPU scene. GPUI displays a cached frame between camera and board changes. A software fallback draws simpler, untextured models.

Point `GENERALS_ASSETS_DIR` at the Zero Hour installation and `GENERALS_BASE_DIR` at the base game if automatic discovery misses either. Both installations contribute W3D models and textures. Loose files in `FRONTIER_W3D` override archive entries. Missing models have procedural substitutes. No game assets are bundled.

Home vehicles are static board pieces. Upgrading a home changes its vehicle. The prototype supports local play only and has no saved matches.

## Verification

Run `cargo test --locked -p generals_frontier_isles` for portable rules and camera tests. With both games installed and a GPU available, add `-- --include-ignored` to verify the texture bindings and render all six vehicle portraits.

For reproducible starts use `--seed=7` and `--theme=0` (Emerald Coast), 1 (Desert Dawn) or 2 (Frost Harbor). The optional `--round=5` simulates four rounds using AI decisions. Use `--focus=1` to open on P1's base.
