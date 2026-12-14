# Frontier Isles

A standalone turn-based island economy for two to six commanders. From GeneralsRust run

```sh
cargo run --locked -p generals_frontier_isles -- --players=6 --setup
```

Click a faction to cycle USA, China and GLA. Every seat has its own number, color, roads, buildings, supplies and score. Even six commanders from the same faction compete independently. P1 is human. Click AI on any other seat to share the screen locally. Pass the device when prompted.

Choose **Shuffle island** to preview another layout. Two to four seats use 19 tiles, five or six use 37. Every home borders three different resources. Use the wheel or zoom buttons to inspect the terrain, the curved arrows to turn the board and **Fit** to reset.

## Play

Spend up to three actions per turn. Click a junction and confirm in the sidebar. A road costs one timber and one fuel. At a road end, an outpost costs one timber, one steel and one grain. Upgrade an outpost to a city with two steel and two grain.

The next harvest lists the two producing resources. Each adjacent outpost collects one per producing tile at round end, each city two. Forests supply timber, mountains steel, refineries fuel and farms grain.

Use **+1** for a supply drop or select a resource to offer and another to receive. The port trades two for two. Either costs one action. A consenting player can trade one for one once on your turn without spending an action. An accepted player trade commits your earlier moves.

After ten rounds the highest score wins. Each outpost scores two, each city four and every three roads one. Tied leaders share victory.

## Implementation

The mode imports Generals team types, the W3D reader and the GPUI stack. Its simulation and cached CPU 3D renderer live here. Static scenery uses simplified meshes from Code/Tools/w3d_to_gltf/W3D or the directory set by FRONTIER_W3D. Missing models have procedural substitutes. No game assets are bundled. This prototype supports local play only and has no saved matches.

For reproducible starts use --seed=7 and --theme=0 (Emerald Coast), 1 (Desert Dawn) or 2 (Frost Harbor). The optional --round=5 simulates the first four rounds using AI decisions.
