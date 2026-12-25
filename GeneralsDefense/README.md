# Generals Defense · Operation Switchback

This is the Generals edition of [Switchback](../Switchback/README.md). It launches its own Rust skirmish and renders the battlefield with the repository's GeneralsThree renderer. Buildings, vehicles, terrain, textures and command portraits come from your local Zero Hour installation.

## Play

On macOS, double-click **play.command**. From a terminal at the repository root, run the following.

```sh
./GeneralsDefense/play.command
```

Open [the command post](http://127.0.0.1:4191/) in a WebGL 2 browser. Leave the terminal open and press Ctrl-C there to stop the game. The first build needs the Rust port's build prerequisites, Node.js 22.12 or later and npm. Compiling the full engine can take a while. Subsequent launches reuse the executable and web build.

The launcher uses the Rust port’s install discovery. If needed, set `GENERALS_RETAIL_CONTENT_ROOT` to the Zero Hour installation directory. Keep the base game next to it as `Command & Conquer Generals`, `Command and Conquer Generals` or `Generals`. The expansion alone lacks some shared models and textures. Use `DEFENSE_PORT` to select another port. No retail data is packaged here. Only this project needs an npm install. You can play the [standalone edition](../Switchback/README.md) without the retail files.

### First defense

In Copper Bend, place a Gattling Cannon inside the first bend and a Laser on the pad directly below it. Start the convoy with **Space**. Watch for the first Technical to round the bend. Hit **Q** and click the two guns to trade positions and double their rate of fire for four seconds. You can move a weapon onto an empty foundation the same way.

| Control | Command |
| --- | --- |
| 1–6, then a + | Deploy Gattling, Fire Base, EMP, Laser, Stinger or Patriot |
| Select a defense | Upgrade, specialize, change target priority or sell |
| Q, then two sites | Swap or transfer. Free in planning, 11-second cooldown in combat |
| E, then terrain | Call a strike. Aim at a tight convoy or a merge |
| I | Read the next three wave manifests and active bonuses |
| Space / F | Start or pause the action / cycle 1×, 2× and 3× speed |
| Mission name | Choose a region, mission and ruleset |
| Escape / right-click | Go back or cancel targeting |

Defend the command center for 36 missions across six regions. Each win opens Rush hour and Siege on that map. Choose a supply drop after every third nonfinal wave. A shielded Battle Bus column calls for a Laser. Rocket Buggies shrug off EMP slowdown but take extra Patriot damage. When Radar Vans jam your guns, swap them to fresh ground.

The [duration measurements](../Switchback/README.md#verification-and-pacing) cover the shared Rust rules across all 108 encounters. Speed controls, retries and planning affect real play time. Each browser profile and origin has its own stars and planning checkpoints, independent of the standalone edition. Reloading during a wave returns to its last planning checkpoint. The local server owns one skirmish. Opening a second tab takes over that session.

## How the two games fit together

* `src/operation.rs` boots a fresh `HeadlessSkirmish` from GeneralsRust. It selects a sector on Tournament Desert, Lone Eagle, Green Pastures, Bitter Winter, BarrenBadlands or Dark Mountain. The authored convoy roads and build sites are specific to this mode.
* `src/actors.rs` creates retail templates through GameLogic, updates transforms, bodies, turret poses and veterancy, and retires objects. Each 30 Hz director tick advances one native simulation frame. The independent Switchback crate owns the route schedule, targeting, damage, economy, progression and victory rules. Skirmish AI is disabled for the scripted encounter.
* `src/main.rs` imports the existing three_bridge readers and world exporter directly because the bridge is a binary crate. The browser uses `GeneralsRenderer`, W3D models, height-field picking, terrain, roads, lighting, shadows, damage feedback and the tactical overlay. This is a separate local application with a browser display. It leaves the native game's menu, parity workspace and network code alone.
* `web/stage/` dresses each sector and builds the projected sites and previews. `web/effects.ts` adds weapon trails, ability targeting and status cues. The HUD, sound, mission data and campaign panels are shared with Switchback. Each edition has its own launcher and save namespace.

## Development and verification

Run these from this directory. Force a rebuild after changing upstream engine or renderer code.

```sh
./play.command --build
```

In another terminal, run the native retail check and browser test. The browser test takes over the active skirmish, so run it between play sessions.

```sh
./play.command --verify
npx playwright install chromium
npm test
```

The native check loads each map, validates the six emplacement and eight enemy models and portraits, checks movement in the engine, exercises a live transfer and strike, clears a wave and restores its checkpoint. An HTTP playthrough wins all six waves of Copper Bend after restoring the mid-mission supply drop. The browser test checks real WebGL pixels, model and texture requests, deployment through the projected battlefield, upgrades, targeting, pause and recovery. Use `npm run dev` for live client changes with the native server running on its default port.
