# Match rules

New games use Enhanced rules by default. To run a desktop game with Classic rules, use Rust 1.100 or newer for the desktop menu. From `GeneralsRust`, run

```sh
cargo +1.100.0 run --locked --profile play -p generals_main --bin generals --features gpui-menu,original-rules
```

Classic selects the original behavior where the port has two implementations. It skips the extra small-arms scatter, damage and firing cadence rolls and the extra skirmish AI spending and army orders. The pathfinder uses the original saved-goal adjustment for wide units. This setting does not imply that every subsystem has been verified against C++.

Enhanced retains the additional combat and movement rules. The AI can spend surplus funds on available units after reserving construction money. A restored wide unit keeps its saved goal cell.

A native world snapshot stores the rules with the simulation state. A replay carries the selection with its starting seed. Loading either uses the recorded selection even if this executable has a different default. Clearing the match restores the build default.

For a focused comparison of saved pathfinding goals, run `python3 Code/Main/scripts/verify_saved_goal_parity.py`. The command checks the original C++ behavior and the separate Enhanced position invariant.
