# Supply Lines

A standalone, turn-based logistics game for two commanders. Play USA against a computer-controlled China. Your rival can be your best customer. A depot on the shortest route to a terminal earns power every time a rival convoy crosses it.

## Launch

From GeneralsRust, run the default Dust Basin scenario with

```sh
cargo run --locked -p generals_supply_lines
```

To play on the relief of a local Generals battlefield, pass an extracted map file. Both EAR compressed and plain chunky maps are supported.

```sh
cargo run --locked -p generals_supply_lines -- "/path/to/battlefield.map"
cargo test --locked -p generals_supply_lines
```

## First turn

On Dust Basin, build at A2 and A1. Select the gold terminal at C1. A Chinook can bridge the missing B1 depot for two power, earning five points immediately. Or build B1 now and keep the power for next round. Try both with Undo before ending the turn.

## Match rules

- Each side gets three actions per round. Highest delivery score after eight rounds wins. Equal scores draw.
- Click a sector to inspect it. Build along orthogonal links from your HQ. Both commanders can travel through depots, including a rival's. The other HQ is private. A ridge costs two steel. Flat sectors cost one.
- Active depots and HQs produce one of the indicated resource each round. A storm closes one sector to ground travel and production. The next storm is announced one round ahead.
- Each terminal accepts one delivery per side per round. Prices and cargo change between rounds. The displayed manifest includes the fuel cost. A rival earns one power per active relay you use. If no road connects, a Chinook can bridge a single gap for two extra power. It leaves no permanent link.
- Choose two goods of one kind to offer, then select one of the rival's available goods in return. Salvage gets one steel and one fuel without trading. Undo is available until End turn, which resolves the rival's three actions.

## Boundaries and design direction

This package owns the match, opponent, board, controls and rendering. It consumes Generals team identities, map decoding, compression and the shared GPUI stack. No Main or engine crate depends on it. The workspace registers it outside the default game build. No retail assets are bundled. Imported terrain changes ridge costs in a 5 by 5 abstraction. It does not reproduce objects, roads or the original 3D scene.

The next design milestone is to make bargaining a tactical choice. A rival could offer temporary passage through a depot in exchange for a guaranteed delivery. After testing that economy, asymmetric commander abilities and a third local seat would give negotiations more weight. Longer term, the logistics board could display convoys on the actual terrain using a read-only renderer adapter owned here. Keep match rules deterministic so saved turns can replay independently of the renderer.
