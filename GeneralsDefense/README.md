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

Copper Bend opens on two roads around the oil field. The north scouts come first, the southern column follows and the third wave hits both entrances. Each column drives in from beyond the map edge. Watch the shoulders for Rebel squads. The first wave brings 34 attackers and the last brings 85. The orange signs show the next convoy's numbers. During planning, arrows highlight the routes in use. Open **I** to see the next three waves broken down by road.

Put a Gattling near the gap between the two roads and a Laser just south of the junction. A Fire Base adds artillery and a second squad. Try holding one road with each squad, then move one team to the oil derrick when your guns can manage the traffic. A guard earns one extra credit per kill in the campaign and three in Rush Hour or Siege. Guards cannot block or shoot.

| Control | Command |
| --- | --- |
| 1–6, then terrain | Place a defense on clear ground. Gold dots give +1.55 range. Green dots have normal range |
| Select a defense | Upgrade, specialize, change priority, sell or command its Fire Base squad |
| R or select Rangers | Cycle squads, then click a road to hold it. Orders are instant in planning. In combat, squads have to travel |
| Select the derrick | Assign the selected squad or HQ Rangers to guard the site. Select again to give the guard a new rally point |
| Q, then two positions | Move a defense or trade two guns. Free in planning. In combat, get double fire rate for four seconds with an 11-second cooldown |
| E, then terrain | Call a strike on a tight convoy or a merge |
| I | Read the next three wave manifests and active bonuses |
| Space / F | Start or pause the action / cycle 1×, 2× and 3× speed |
| Mission name | Choose a region, mission and ruleset |
| Escape / right-click | Go back or cancel targeting |

Two sentries at the command center fire through the gate. They can catch stragglers, but armor needs to be stopped farther up the road. Three mobile Rangers can stop three vehicles at once. Scorpions and Battle Buses tire them twice as fast. Overlords slow down but keep moving. Once the strength bar empties the squad spends eight seconds regrouping. A Fire Base keeps its squad when moved. Selling the base withdraws the squad.

Defend the command center for 36 missions across six regions. Each win opens Rush hour and Siege on that map. Choose a supply drop after every third nonfinal wave. A shielded Battle Bus column calls for a Laser. Rocket Buggies shrug off EMP slowdown but take extra Patriot damage. When Radar Vans jam your guns, swap them to fresh ground.

The automated rules test found winning runs for all 108 encounters. At 1× speed these took 6.69 combat hours for the campaign, 5.99 for Rush Hour and 7.73 for Siege. This excludes planning, retries and menus. Human completion time has not been measured.

Each browser profile and origin has its own stars and planning checkpoints, independent of the standalone edition. Reloading during a wave returns to its last planning checkpoint. The local server owns one skirmish. Opening a second tab takes over that session.

## How the two games fit together

* `src/operation.rs` boots a fresh `HeadlessSkirmish` from GeneralsRust. It selects a sector on Tournament Desert, Lone Eagle, Green Pastures, Bitter Winter, BarrenBadlands or Dark Mountain. Copper Bend uses a hand-selected spur of Barren Badlands. For other operations, `src/field.rs` searches the retail map for a sector with drivable approaches and usable high ground. It leaves the heightmap intact. Building positions are sampled every half unit, excluding steep banks, settlements, roads and other buildings.
* `src/routes.rs` defines the opening mission and serves the operation previews. The campaign's centerlines expand into three vehicle tracks and two infantry files each for targeting, movement and damage. `src/rangers.rs` handles formation, interception, regrouping and derrick duty.
* `src/actors.rs` creates retail templates through GameLogic, updates transforms, bodies, turret poses and veterancy, and retires objects. Each 30 Hz director tick advances one native simulation frame. The independent Switchback crate owns the route schedule, targeting, damage, economy, progression and victory rules. Skirmish AI is disabled for the scripted encounter.
* Defense uses the `generals-three-bridge` library for retail asset readers and static map export. Only Switchback accepts live orders through `/api/turn`. The skirmish session and its command strip stay in the bridge executable. The browser uses `GeneralsRenderer`, W3D models, height-field picking, terrain, roads, lighting, shadows, damage feedback and the tactical overlay. This is a separate local application with a browser display. It leaves the native game's menu, parity workspace and network code alone.
* `web/stage/` dresses each sector and builds the placement and range previews. `web/effects.ts` adds weapon trails, ability targeting and status cues. The HUD, sound, mission data and campaign panels are shared with Switchback. Each edition has its own launcher and save namespace.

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

The native check loads each map, validates the six emplacement and nine enemy models and portraits, checks movement in the engine, exercises a live transfer and strike, clears a wave and restores its checkpoint. An HTTP playthrough holds all six waves of Copper Bend at full integrity after restoring the mid-mission supply drop. The browser test checks real WebGL pixels, model and texture requests, deployment through the projected battlefield, upgrades, targeting, pause and recovery. Use `npm run dev` for live client changes with the native server running on its default port.


For the optional campaign balance test, run from this directory with the retail installation available.

```sh
(cd ../GeneralsRust && cargo test --locked --manifest-path ../GeneralsDefense/Cargo.toml --target-dir target patrol::all_encounters -- --ignored --nocapture)
```

The test surveys each real skirmish once, then runs the combat rules without rendering or advancing the native skirmish. It tries alternative layouts, weapon mixes, swaps, strikes and guard assignments until it finds a win. Only the first winning run per encounter contributes to the total.
