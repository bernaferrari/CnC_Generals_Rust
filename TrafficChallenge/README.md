# Traffic Challenge has moved

[Play the live demo](https://traffic-challenge.vercel.app/#playground) · [Get the standalone benchmark](https://github.com/bernaferrari/TrafficChallenge) · [Read the protocol](https://github.com/bernaferrari/TrafficChallenge/blob/main/PROTOCOL.md)

Traffic Challenge now has its own repository and release history. It runs without the game.

## Export a local movement test

The optional recorder belongs to this game repository. It uses the game installation, map and retail definitions. From this repository’s root, run the movement lab with a fresh output path.

```sh
trace_dir=$(mktemp -d)
(cd GeneralsRust && cargo run -p generals_main --bin traffic_lab -- --capture army "$trace_dir/army.json")
echo "$trace_dir/army.json"
```

Use the printed path with `--trace` in the [standalone trace guide](https://github.com/bernaferrari/TrafficChallenge/blob/main/TRACES.md). The file contains terrain and movement inputs. Keep captures and derived replays private unless you have permission to distribute them. Traffic Challenge’s MIT license covers its own code and does not relicense the game or captured map data.

## Evaluate a local planner

[Run a local steering comparison](local_planner/README.md) against the standalone referee or a temporary Enhanced game build. Both require an independent local planner checkout. Ordinary builds have no additional dependencies.
