# Comparing GPUI and WND on desktop

From `GeneralsRust`, build the desktop binary with your retail assets configured. The default feature set includes the game client. This command also enables GPUI and networking.

```sh
cargo +1.100.0 build --locked -p generals_main --bin generals --features network
```

To play, run `cargo play`.

Use `--ui gpui` or `--ui wnd` to switch the entire interface at launch. Both use the same binary and save format. An explicit `-menu_backend` or `-hud_backend` takes precedence over the preset in either order.

| Menus | Match HUD | Launch command |
| --- | --- | --- |
| Original | Original | `./target/debug/generals --ui wnd` |
| GPUI | Original | `./target/debug/generals --ui gpui --hud-backend wnd` |
| GPUI | Native GPUI | `./target/debug/generals --ui gpui` |

The macOS host presents Metal directly under GPUI. Windows and Linux use the
portable compositor, which transfers completed offscreen frames to GPUI with
at most two outstanding GPU copies. A slow transfer can skip a displayed
frame. It must never skip a simulation tick. On macOS, set
`GENERALS_GPUI_COMPOSITOR=portable` to exercise the same path.

For single-window testing on macOS, run `./scripts/run_gpui_macos.sh -win` after building. It wraps the debug executable in `GeneralsPlaytest.app` under the debug target directory and forwards extra game arguments. Select **GeneralsPlaytest** in the window-sharing tool. The launcher does not start sharing or request screen access.

Use `-win` or `-fullscreen` to select the initial window mode. The macOS green window button switches modes during play. With no explicit window flag, the GPUI host opens windowed.

In GPUI, Display settings remain available while paused. Detail offers the original presets and Custom opens the advanced settings. Window resolution sets the content size in logical points. The list includes the current size and presets that fit the display. Fullscreen keeps native display density and applies the selected window size on return to windowed mode. An explicit startup width or height takes precedence over the saved size. The WND menu retains the original in-match restrictions.

In **Options → Controls → Control style**, choose **Modern** or **Legacy** and press Accept to save the choice for this profile. The setting uses `ModernCamera` and defaults to Modern in the GPUI host. The WND host keeps the original controls. Zoom follows the terrain or bridge under the pointer, up to 2.5 times the map’s original camera height limit. Map boundaries still apply. **Legacy** restores continuous panning and the original zoom range.

**Right-click orders** defaults to on in Modern and off in Legacy. Turn it off to keep left-click orders with the Modern camera. Each style remembers its own choice (`ModernRightClickOrders` or the original `UseAlternateMouse`). Loading a save in GPUI keeps the local order button.

| Modern action with default settings | Input |
| --- | --- |
| Select units | Left-click or drag a box |
| Give a context order or set a factory rally point | Right-click without dragging |
| Queue moves or contextual orders | Hold Shift while issuing orders |
| Copy a building | Q over your own building, or Alt + Q in Grid mode |
| Rotate the preview 90° clockwise or counterclockwise | R or Shift + R |
| Queue a row of buildings | Hold Shift and drag from the first site. Release the mouse before Shift |
| Cycle building grid modes during placement | G |
| Queue five units | Shift-click the training button |
| Inspect all production | Hover over the cash display |
| Toggle tactical pause when enabled | P |
| Cancel building placement and keep the builder selected | Right-click |
| Pan | Two-finger scroll, middle-drag, right-drag, or Space + left drag |
| Keep the hand tool active | Shift + Space toggles left-drag panning in Modern controls. Escape exits. A custom shortcut takes priority. |
| Rotate the camera | Alt + middle drag |
| Back or forward through camera jumps | Alt + Left or Alt + Right |
| Mute or unmute music while keeping unit sounds | M when no custom binding takes priority |
| Cancel the first production order or the entire queue | Delete or Control + Delete. Holding Shift leaves both the units and the queue intact. |
| Cancel a queued unit | Right-click its production icon. Hold Shift to cancel up to five. |
| Pan horizontally | Shift + wheel |
| Zoom at the pointer | Pinch, mouse wheel, or Command/Control + scroll |
| Zoom in or out | Command + plus or minus, or Control if the shortcut is unassigned |
| Reset zoom to the map’s standard maximum height | Command + 0 |
| Frame your forces, within map zoom limits | Command + 1 |
| Frame the current selection | Command + 2 |
| Swap between the current view and the one before framing or following | Command + 3 |
| Toggle follow on the first selected friendly unit | Command + 4 |
| Cycle builders or units | Control + Up/Down for builders, Control + Left/Right for units |
| Cycle damaged units or buildings | Control + Alt + Up/Down for units, Control + Alt + Left/Right for buildings |
| Cycle through groups with selectable units | Control + Shift + Tab. Add Alt to go backwards. |
| Assign a group | Control + number |
| Add selected units to a group | Control + Shift + number |
| Add a group to the current selection | Shift + number |
| Select a group and center on the squad | Double-tap its number |
| Look at a group without changing selection | Alt + 0–9 |

With Modern selected, **Options → Shortcuts** uses group 1 as an example. The same shortcuts work for 0 through 9. When a settings tab has keyboard focus, Up and Down switch tabs.

Group jumps preserve zoom and favor the main squad when a scout splits off. Command + 3 takes you back. Holding the right button still counts as a click. Once a pan starts, releasing the button issues no order, even if the pointer returns to its starting point. Manual panning releases camera follow. Tapping Space keeps its original game action. Control + 0 still assigns a control group. Fullscreen edge scrolling is opt-in under Gameplay.

Give a moving ground unit another move order to redirect it. When the new destination is ahead, the unit keeps rolling along its current route while the pathfinder checks the turn. A reversal can still require braking. Hold **Shift** to add a waypoint instead. **Stop** cancels the move, including pending redirects.

In a native skirmish or campaign save, queued Shift orders keep their order and the original points you clicked. On load, a group can continue without a member it lost. Targets hidden by fog keep their last clicked marker. A factory still waiting for its builder keeps the production jobs from the matching build plan.

### In a browser

The same menus, HUD and simulation run in any browser with WebGPU. From `GeneralsRust`:

```sh
python3 Code/Main/scripts/run_browser_game.py "<Zero Hour folder>" "<Generals folder>"
```

The script builds the page, prints its address and streams the archives from
your install. It needs `wasm-bindgen` at the version in `Cargo.lock` and a
clang that targets WebAssembly. `--skip '^(Speech|Music)'` leaves archives out
for a faster start. Sound begins after the first click. Saves, campaign
progress and recent maps stay in the browser's storage. Replays and network
play are not available there.

### HUD and settings

In skirmish and multiplayer, the native GPUI minimap shows unexplored terrain in dark gray with muted blue water. The cover remains opaque to contacts. Scouted ground and visible areas retain their normal colors. Campaign minimaps retain black unexplored areas. Skirmish and multiplayer battlefields also lift the darkest terrain and water slightly. Custom shroud tints, detection and targeting keep their original behavior.

**Options → Display → HUD position** moves the native GPUI radar and commands to the **Bottom**, **Right** or **Left**. Bottom is the default. Press **Accept** to apply the change to this profile. On either side, the radar and commands sit at the top and the selection panel sits at the bottom. The battlefield between them accepts orders and selection. Press **Esc** for the pause menu or **Tab** for the player roster or mission briefing. With modern controls, right-click the house to switch between compact and regular panel sizes. The vertical gauge beside the radar shows generated power and marks consumption. Hover it for exact values. The house beside the balance returns the camera to your base while preserving selection. Hover a command to see its description on the battlefield side of the panel. Click the balance to open production even when the queue is empty. Replay playback uses the bottom layout for its observer controls. The original WND HUD has no docking setting.

**Double-click selection** can select matching units on screen, nearby or across the map. On screen is the default. The [blueprint guide](blueprints/README.md) covers plan sharing, spending limits and save files.

Use **Ctrl+F** or **Command+F** in Options to find settings across tabs. **Escape** clears a search first. The shortcut guide follows the pending bindings so you can review them before accepting.

**Particle effects** offers Enhanced, Gentle and Original. Gentle reduces motion inside effects. Original uses the image sprites. The choices leave particle timing and gameplay unchanged. In Audio, **Unit chatter** spaces out replies. **Battle mix** controls overlapping effects separately. Balanced reduces bursts, and Night also lowers the starting volume of ordinary battlefield effects. Original is the default mix.

The main menu’s **Options → Mods** page shows the current profile’s Mods folder. Add a BIG archive or a mod folder there and reopen Options. Select a game, accept and restart. An explicit `-mod` argument takes priority. Choose Zero Hour to clear the saved override. **F12** saves PNG captures in the GPUI profile’s Screenshots folder when available.

**Promote** opens the current faction’s rank choices. Connected cards show upgrade prerequisites from top to bottom. Hover for the effect and cost. Selecting an available card spends its points immediately. Acquired choices show a checkmark.

### Modern play

An ordinary **Attack** order applies to each selected unit that can engage the target. An unarmed builder keeps working when the tanks beside it receive an attack order. Changing a worker’s stance or weapon setting also leaves construction in progress. **Stop** still cancels the worker’s task.

Native saves use a single v1 format. A saved match includes its custom map. Two maps with the same filename can coexist because the game caches each distinct map under its own directory in `Save/.maps`. If the active map cannot be read, the save fails and the previous slot stays intact.

**Options → Gameplay** controls autosave interval and retention, ground orders, simulation speed, tactical pause, contextual tips, edge scrolling, drag tolerance, wheel sensitivity, trackpad sensitivity and keyboard layout. GPUI uses a five-minute interval for profiles without an explicit setting. Choosing Off keeps it disabled. If the game is interrupted and the latest save matches its automatic checkpoint, the main menu offers **Recover Game**. Its intervals use elapsed simulation time and rotate only designated autosave slots. Frame rate remains a separate Display preference.

**Key bindings** swaps letter shortcuts in Classic shortcuts mode. The same swap applies to modified letter shortcuts. Grid follows the two visible command rows from left to right with QWERTYU and ASDFGHJ. WASD swaps those four letters with the arrow keys for camera movement. The original actions remain accessible on the arrows. Text entry retains the normal keyboard layout.

**Accessibility** offers health bar visibility, team contrast, offscreen damage alerts, reduced motion, pointer highlights and separate battlefield text and cinematic caption sizes.

With modern controls, **Offscreen damage alerts** defaults to **Radar preview**. When a local unit or building takes damage outside the view, the screen edge shows a magnified section of the live radar for up to four simulation seconds after the latest hit. Click it to focus the location and keep your selection. The preview respects fog of war and falls back to a direction arrow when radar is offline or space is limited. Choose **Arrow only** or **Off** for fewer interruptions.

**Options → Gameplay → Building grid** is available with Modern controls and the native GPUI HUD. **Off** is the default. A freehand row still previews individual footprints without grid lines. **Guides** shows a local grid while preserving free placement. **Snap** aligns building centers to the nearest diamond tile center. The grid extends about four tiles beyond small buildings and continues across roads. Red tiles mark blocked sites for the current footprint and facing. Press **G** before dragging or click the grid icon at the lower right of the battlefield to cycle from Off to Snap, Guides, then Off. In Snap mode, dragging turns a building in 45° steps. **Shift-click** to keep placing the same building with its current facing. Near either diamond axis, the next preview lines up with the last site and a thin ground guide marks the row. After two placements, move close to the next evenly spaced site to repeat the interval. Move farther away to start a different spacing or direction. Guides and Off retain free rotation.

In Snap mode the faint outer tiles show **candidate centers** for the selected building. Neutral tiles show open sites, red means blocked, and faint tiles are unchecked or hidden. Checks refresh in batches. The stronger central footprint shows the current placement.

**Shift-drag** from the first site to preview up to 12 buildings. Release the mouse while holding Shift to queue the green sites in order. Red sites are skipped without moving the rest. Spacing follows the rotated footprint and any required factory exit clearance. Press R or Shift + R before starting to choose the facing. This works with or without snapping in Modern GPUI single-player and skirmish games. Walls keep their own line tool. Normal placement checks and costs still apply when each order runs. Queued sites do not reserve resources.

### High ground and sight

In offline games a steep uphill step or a rising cliff blocks a ground scout’s view across the ridge. A gradual ramp can carry sight uphill along its length. High ground can see downhill, and aircraft can see over terrain below them. Radar and satellite reveals retain their circular coverage. Previously explored terrain keeps its normal fog history.

### Planning and recovery

Use Modern controls and the native GPUI HUD in offline matches. A new match clears the in-game clipboard and staged orders. The v1 save contains the active plan, future orders and factory repeat settings. Named layouts and the four shortcut slots are stored in your profile in `BuildLibrary.json`.

| Action | Control |
| --- | --- |
| Share selected buildings or a preview | Ctrl + C, Cmd + C or Share |
| Preview a [blueprint code](blueprints/README.md) | Ctrl + V or Cmd + V over the map |
| Pin a building or saved layout | Ctrl + Alt + 1–4 while placing or hovering your building or previewing a saved layout |
| Save a staged layout | Save or Ctrl + Alt + S, then type a name and press Enter. Esc cancels |
| Cycle saved layouts | Library or Ctrl + Alt + L. This replaces the staged preview |
| Edit a route | Select one ground unit with Shift waypoints. Hold Ctrl + Alt and drag a stop to move it, drag a segment to insert a stop, or click a stop to remove it |
| Repair an area | With no active single-unit waypoint route selected, hold Ctrl + Alt and drag a box around your damaged buildings |
| Recall a favorite | Choose its slot with a builder selected, or press Alt + Shift + 1–4 |
| Copy a layout | Select buildings and press Ctrl + Alt + C. With no buildings selected, point at one of your buildings |
| Place or reposition a plan at the pointer | Ctrl + Alt + V |
| Switch between up to eight copied layouts | Ctrl + Alt + [ or ] while planning |
| Rotate a staged layout | R or Shift + R |
| Mirror a staged layout along either ground axis | F or Shift + F |
| Choose the next site and rotation center | Click its number |
| Undo or redo a plan edit | Ctrl + Z or Ctrl + Shift + Z |
| Remove the last waiting order | Undo last, or Ctrl + Z with no staged layout |
| Unpin a favorite | Right-click its slot |
| Copy a factory's rally point and active repeat preference | Select one completed factory and press Ctrl + Shift + C |
| Apply factory settings | Select the destination factories and press Ctrl + Shift + V. Repeat requires a compatible unit already queued |
| Inspect idle, paused, disabled and underpowered buildings | Hold Alt |
| Review recent damage | Ctrl + H. Select an entry to focus its location or choose Rebuild for a lost structure |

Before you copy your first layout, Ctrl + Alt + V retains its original action of cycling ready special-power buildings.

Hover **Library** or a pinned layout to see the arrangement before placing it. Gold marks the anchor.

**Queue** assigns sites to nearby eligible builders. The picker weighs route length, worker speed and a three-second penalty per waiting site so a second local crew can help. Auto-assignment uses a straight-line radius of 18% of the shorter map dimension, capped at 300 world units. This also applies to **Build next** and area repair. A distant idle builder stays put even when there is no local crew. Move one closer and retry. Manual placement still uses the selected builder.

**Alt + right-drag** balances the ranks and reduces crossing on approach. For single-unit ground moves and formation slots the game checks for crossing friendly traffic at order time. It can insert a short pathfinder-checked bend before the original destination. A change of direction later in the trip still uses normal collision handling.

**Queue layout** keeps sites that lack an eligible builder. Rejected sites stay on the map for correction. Bright numbers mark waiting orders, and the first waiting site is gold. Undo leaves construction already in progress alone. **Build next** uses an eligible idle builder and the normal placement checks. **Skip** removes the first planned site. **Clear** discards the remaining plan. None of these controls undo orders already sent to the simulation. **Rebuild** opens a placement preview with the original facing. Confirm it like any other building.

The building picker uses the nearest idle local builder authorized to build the sampled structure. It preserves the orientation, leaves the camera alone and uses normal cost and placement checks. Press the picker again to cancel. Shift keeps the placement tool active. A queued follow-up that has not yet entered the simulation is local input and is dropped on load. Already-issued orders use the normal game archive and recorder.

Use Period and Comma to cycle through idle builders. With right-click orders enabled in single player or skirmish, Alt-drag with the right button to preview a formation for two or more ground units. In the skirmish map gallery, use the star or press F on the selected map to update Favorites.

In Modern offline play, select units and click **+ Group** to assign the first free number. **+ Nearby** expands the selection with nearby ungrouped combat units on the ground or in the air, matching the first unit. The selection limit still applies. Assign when the selection looks right.

Click a group or press its number to recall it. Double-tap to center the camera. The gold digit is the shortcut, the adjacent number counts surviving members and the bar shows average health. Ctrl + number replaces a group, Ctrl + Shift + number reinforces it, and Shift + number adds the group to the current selection. The selection tray groups mixed selections by type, showing count and average health. Click a type to see individual portraits and health, or Shift-click to remove that type. Within a type, click an individual to isolate it or Shift-click to remove it. Click the page indicator to advance or Shift-click to go back. Multiple selected factories share a training batch across available queues.

Click the cash display to review production across your base. In supported offline matches, use the up arrow to swap waiting units, or **Repeat** to keep one extra batch queued at that factory. Active work keeps its place. Canceling an order stops repeat. Reloading keeps repeat active at a factory you still own while the matching unit is in its paid queue. The next purchase waits for the saved retry time. The income figure estimates recent earnings in simulation time.

Recordings that use the new factory-specific queue actions require a Rust build with the `PRD1` replay extension. Existing retail command IDs and the network protocol are unchanged.

### Replay practice

Load a skirmish replay in the Modern GPUI HUD. Choose a player from the roster, pause or use the time bar, then choose **Take control** and an opponent difficulty. With no explicit player, the recorded local slot is preferred when playable. Practice starts from the current world and can be saved separately. The source recording stays intact.

Timeline markers identify recorded orders and let you jump between events. Seeking forward applies recorded commands in bounded batches. Seeking backward reopens the recording and reconstructs the match from its original seed, so a long rewind can take time. The progress bar depends on a known replay duration. The takeover requires a surviving player and opponent and does not enable network play.

To check placement, choose a building, hold the left button on clear ground and drag at least five points. The footprint should stay at the press point and rotate toward the pointer. Releasing should build where the preview stood. Modern keeps the original ground point if the camera moves during rotation. Legacy reprojects the original screen point. Walls still use the other end of the drag to set their length.

For a selection check, park two dozers behind the USA Command Center. Hover over each cab, then click. Both actions should target the same vehicle. The visible roof and radar tower should still select the Command Center. Both HUD modes use the same world picking code. It checks the rotated building bounds first, then the rendered rigid meshes when available.

The host measures controls in logical points and renders the scene in backing pixels. A change of display size rescales existing WND controls from their reference rectangles, including hidden controls. The original control bar artwork and the collapsed bar use the new screen dimensions. GPUI adjusts the roster and tooltip text using logical size so Retina scaling is applied once.

For a live comparison, load a skirmish, open the roster and switch between a small window and fullscreen. Close the roster with the mouse, queue a unit, collapse the HUD, return to windowed mode and expand it again. The bottom edge, command icons, queue and radar should stay aligned. Press Control + Shift + H twice with the roster open to check that the original layout is restored in WND.

During a match with GPUI menus, press **Control + Shift + H** to switch the HUD in place. Close any menus first. The shortcut affects only the current session. To compare, select the Command Center, hover over a production command, and switch while the description is visible. The price, selection and queue should stay the same.

GPUI is the default for a build that includes it. Pass `--ui wnd` for the original interface. With GPUI menus, the HUD follows the menu style unless explicitly selected. Set `GENERALS_GPUI_STYLE=classic` for the classic GPUI style. The GPUI HUD requires the single-window GPUI host.

## Local multiplayer

Open **Multiplayer** on computers running the same build on the same LAN. Use **Host lobby** on one computer and share its displayed IPv4 address. On each other computer enter a name and that address, then press **Join lobby** or Enter. Your name appears in gold. The host can click a battlefield or press Tab to focus the map gallery and use the arrow keys. Each preview shows the player limit. Maps too small for the lobby are dimmed. Changing maps clears guest readiness. **Start game** becomes available with two or more players once everyone has the map and is ready.

Each computer needs its own LAN IPv4 address. The lobby uses UDP 8086, discovery uses UDP 8087, and the match uses UDP 8088. During loading, the game waits up to 60 seconds for all players. **Leave game** returns to the menu. Internet matchmaking is unavailable.

**Direct 1v1** also supports manual setup without the lobby. Enter the other computer’s address on each machine, choose the same map, and compare the eight-digit codes before both pressing **Start game**. Player 1 has the lower IPv4 address. Both use random factions and a shared deterministic seed. The code compares setup choices, including the map CRC when available. It does not confirm that the peer has connected.

For an offline build, drop `--features network`. The Multiplayer page explains why LAN play is unavailable.

## Offline presentation coverage

| Area | GPUI presentation | Original behavior retained |
| --- | --- | --- |
| Shell | Main menu, Solo Play with campaign insignias, difficulty, general roster, skirmish, map selection, options, honors and credits | Shared campaign and exit requests, authored child-screen actions |
| Match transitions | Startup, deployment with map start positions, mission briefings, pause, mission dialogs and score summaries | Engine progress, mission callbacks and movies |
| Replays | Recording list, map information, playback and named copy, delete and overwrite prompts | Selected filename, recorder admission and confirmation callbacks |
| Saved games | Continue, save browser, load, rename, overwrite and deletion prompts | Save manager, game data and file format |
| Control bar | Native command grid, shortcuts, tooltips, selection, control groups, production queue, funds, power, rank and idle builders | Receiving command definitions, availability, pricing and the match command bridge |
| Promotions and outcomes | Rank progress, available points, faction insignia, purchased powers and victory, defeat or observer banners | Rank thresholds, purchase eligibility, original artwork, callbacks and animation timing |
| Mission overlays | Scripted popups, military captions and cursor, messages, named counters, countdowns and superweapon timers | Script triggers, placement, text and blink timing |
| Radar | Terrain, shroud, markers, hero and camera indicators | Game radar frame, visibility, input and audio |

The modern GPUI shell builds its pages from the current game. Options, skirmish,
the general picker, saved games, replays, pause and score reports use native
actions. Some controls retain names ending in `.wnd` as action identifiers for
localization and comparison. They do not require corresponding windows.
The receiving game owns preferences, recording, saves, campaign state and orders.

The default GPUI host disables script layout construction on its own window
manager. An unexpected request logs the filename and fails before widget creation.
The command grid, radar, promotions, mission notices, briefing and replay controls
use GPUI hit testing. Switch to the original HUD with Ctrl+Shift+H or start
with `--hud-backend wnd` to compare the same game using authored layouts.
Use `--ui wnd` for the original shell and HUD. The legacy path retains its
widget callbacks and ordered painting, including mod-provided layouts.

WGPU supplies the 3D scene and annotations. Both modes draw unit labels once, aligned to the same projected health region. GPUI overlays the native controls and receives pointer input in logical pixels.

In skirmish, moving an eight-player roster to a two-player map shows the localized capacity warning in the header. Returning to a larger map clears the warning without discarding opponents. The original start callback still validates the lobby. In-game options continue the current match’s pause backdrop behind the hidden control bar.

The general picker follows its visible columns with the arrow keys. Home and End focus the first and last available generals. With the pause menu itself focused, Enter resumes play. Multi-choice prompts require an explicit choice.

During playback, drag the timeline to preview a destination and release to seek. **Bookmark** marks the current position for this playback session. Rewinding keeps the marks. The battle report can copy results to a spreadsheet.

In the modern replay library, use Up and Down to move through recordings or Home and End to jump to either end. The selection scrolls into view. Enter or a double-click starts the selected replay when playback is enabled.

The battle report keeps Save Replay beside the match clock. In replay observer mode, select a player in the control bar to inspect their statistics and choose whose position to take over.

The credits lead with the 2026 Rust rewrite by Bernardo Ferrari. Original Game Credits uses the installed Credits.ini and localized game text in the original order.

Restart Mission requires confirmation. A loaded skirmish uses its saved map, player slots, armies, starting positions and rules.

Continue, Load Game and Ctrl+L present the saved battlefield in GPUI before the synchronous restore. If the battlefield preview is unavailable, the menu can show the map preview. The original pump runs its callbacks and audio, then GPUI shows the admitted roster before handing off to the restored world.

Campaign and Challenge loading use the active decoder’s frames, briefing
text and timed portrait layers. A missing movie keeps the static briefing.
Command buttons retain their native actions while the atlas loads.

## Campaign data and playback

The movie player looks for loose movies under the installation containing the mounted INIZH.big. An explicit `GENERALS_ASSETS_DIR` or `GENERALS_RETAIL_DIR` takes precedence. Mod movies take priority over localized and shared movies. GPUI sends initial focus and subsequent activation changes to the engine. As in LoadScreen.cpp, losing focus skips a campaign prelude and advances Challenge playback offscreen.

To inventory the installed English Zero Hour missions, run the following from `GeneralsRust`.

```sh
python3 -B Code/Main/scripts/inventory_mission_ui.py "$GENERALS_RETAIL_DIR" --check-retail
```

Add `--json` to inspect map names, script branches, action parameters and unresolved labels. The inventory includes dormant scripts. In the English retail archive, eight unresolved labels belong to disabled scripts with no references. Three more are in a disabled group shadowed by an earlier group of the same name. Inspect the script and group offsets again for modified maps. It checks the installed data independently of whether a player reaches a branch. Verify playback in the focused game window by watching a campaign introduction and both general portraits in Challenge, then check that the map starts.

## Retail window inventory for the comparison backend

To classify every layout in the installed Zero Hour archive and inspect the offline widget trees, run this from `GeneralsRust` on a desktop host.

```sh
GENERALS_RETAIL_CONTENT_ROOT="$GENERALS_RETAIL_DIR" cargo test --locked -p generals_main --lib gpui_menu_host::layout_inventory:: --include-ignored --nocapture --test-threads=1
```

The English retail archive contains 80 layouts. The test parses 921 authored windows across 37 offline layouts. Forty network layouts, two Windows IME overlays and an unused marketing screen are classified separately.

| Offline layouts | Count | Presentation |
| --- | ---: | --- |
| Shell, loading and dialogs | 23 | Ten shell screens, five loading screens and eight dialogs use GPUI views. |
| Gameplay panels | 5 | GeneralsExpPoints, Defeat, LocalDefeat, ObserverQuit and Victorious use dedicated snapshots. |
| HUD | 6 | ControlBar, ControlBarPopupDescription, Diplomacy and the three faction shortcut bars combine GPUI controls and ordered window painting. |
| InGamePopupMessage | 1 | Modal messages use the dialog view. Nonmodal notices use a gameplay panel. |
| BlankWindow | 1 | GPUI paints the solid reset cover in stack order after the engine clears the image flag. Custom borders and images use ordered painting. |
| ReplayControl | 1 | The transparent input tree has no visible controls. A visible descendant restores normal painting. |

The inventory instantiates the reset window, replay controls, message boxes, notices, promotions and outcome panels against retail layouts. It checks routing, visible actions, text and artwork selection. Live checks still matter for clipping, input and animation.

Save and load controls are resolved within the live layout by decorated name. Their notification IDs come from the same widgets, since a restored world can have a different name-key table. To check this path, load a skirmish from the browser, exit through the battle report, load a campaign from the returning browser, exit again and use Back.

## Desktop icons

Open `Code/Main/assets/icons/Generals.icon` in Apple Icon Composer. The star,
wings and chevron are separate SVG layers. The macOS launcher compiles the
document with Xcode's `actool` when it changes. AppKit handles the layered
Dock and Finder icon, including the selected appearance. Older Xcode versions
and unbundled launches use the flat ICNS fallback.

The other desktop exports use the same three layers on `desktop-template.svg`.
To regenerate the flat SVG, PNG, ICO and ICNS files, install
`@resvg/resvg-js@2.6.2` on the Node module path and run
`node Code/Main/assets/icons/render.cjs` with macOS `iconutil` available.

Native Windows builds embed a multiresolution
ICO and update the running window and taskbar icons with theme changes.
On Linux, put `generals` on PATH and run `scripts/install_linux_launcher.sh`
to install the user desktop entry and hicolor icons. Desktops that report theme
changes and honor window icons can use the dark variant. Wayland shells may
use the static launcher artwork throughout. Pass `--dark` to the installer to
use the dark launcher artwork, or `--light` to restore the default.

## Checking a build

Run the Main library tests with the same features and filter on `gpui_menu::`, `gpui_menu_host::`, `gpui_single_host::` and `graphics::ui_radar::`. In GameClient, `video_texture_reuse_tests::` checks that projection leaves scene annotations and unclaimed draws intact. The Challenge callback tests exercise the hidden roster after a game reset.

To audit a native run, launch with
`RUST_LOG=info,game_client_rust::gui::window_manager=debug` and `--ui gpui`.
Check for `layouts=0, WND roots=[]` on shell activation. Any subsequent
`Creating window` or `Unexpected WND layout request` before switching to the
legacy backend indicates a regression.

For a comparison-backend paint audit, set `RUST_LOG=warn,generals_main::cnc_game_engine::gpui_menu_host::surface=trace`. Each `GPUI winRepaint` record counts projected primitives, retained GPU draws and images accepted before tessellation. Compare the same scene with both HUD settings. A zero fallback count alone cannot detect an omitted callback. Verify the frame, command icons, tooltip, clocks and radar visually.

For radar alerts, compare the same match with each HUD. A message alone should never trigger a chirp. The first visible draw plays RadarEvent once for each new marker except beacon pulses. Fake events never draw. Check that the marker rotates, shrinks, fades and disappears even when no unit moves. The GPUI test `marker_rotation_fade_and_expiry_are_independent_of_object_uploads` checks these stages, texture reuse and the next changed object layer. The in-game log should contain no failed RadarGeneric, RadarAlly, RadarAttack or DeathSmoke requests.

For a repeat-match check, start a skirmish and verify the map preview, roster and faction features appear during the load. Exit through the pause menu, dismiss the score screen, reopen the map picker, cancel and start another match. Return to Solo Play and launch Challenge in the same process. This exercises the retained shell window IDs and ensures a cleared match cannot prevent the next launch from reaching GameLogic.

For a replay check, use a random opponent and leave start positions unassigned. Compare the final report with the replay summary, including the opponent name, elapsed time, map and zero scores. Check the log for replay desyncs even if the scores match. Repeat after relaunching the game to catch IDs that depend on startup order. Older port recordings may have lost random lobby choices, selected objects or the original template identities. Their missing data cannot be reconstructed reliably.

At a 120 Hz frame limit, queue a unit and watch its progress while moving the pointer. Check for a stable production strip, portrait and spy satellite shortcut.

Unlock a power and clear the selection. The shortcut should stay above the HUD status row. Switch HUDs during recharge and verify that the timer continues.

For replay file dialogs, use a temporary profile and an isolated Desktop. Verify the full filename before confirming a copy, deletion or overwrite. Move the selected file away while its delete dialog is open. Closing the resulting error should return to a refreshed list without affecting another recording.

At 1344×756, compare funds, available commands, health and radar with the original interface. Repeat in a small window and at high display density.

Open Promotions from the HUD. Hold a purchase across multiple updates. One accepted click should deduct the correct number of points exactly once.

In Challenge, select a general twice, hover a different portrait and then select it. Hover should leave the first checkmark in place. Selecting the second portrait should move the checkmark and leave Play available.

At the end of a replay, compare the first statistic with its header across short and long player names. Replay Summary and Battle Report share a measured roster column with a cap for long names. Tactical Analysis sits directly below the last row. The classic score layout retains its own spacing.

Select a single builder with an active construction site on either side HUD. The selection panel shows the site's name and percentage. The matching command tile uses the same clockwise progress sweep as unit production. The lower portrait only shows a sweep when the tile is absent. Cancel stops only that site through the ordinary construction refund command. After the site disappears, its portrait briefly rewinds and fades back to the selected builder. Check that switching sites or finishing construction removes the previous action.

Set a rally flag behind a ground factory. The preview should pass through the authored exit before turning around the factory. The bends estimate clearance around the producer. The live pathfinder handles other obstacles when the unit emerges.

For each faction, check the empty command grid, a builder, a production structure and a mixed selection. Clicking a portrait narrows the selection. Shift removes a unit and Control selects matching units.

Start the USA campaign with the briefing enabled. Adjacent identical opaque tiles can share a canvas within one clip. A late video decode consumes its frame interval without skipping packets. Check the transition into the mission, including translated military captions and the reopened briefing history. The receiving window manager resolves map strings before the base catalog. The native pass submits full-screen movie, copyright, letterbox bars and cinematic captions after the HUD and cursor. The video texture reuse tests check this order with a synthetic movie and a bold caption.

In a USA skirmish, select the dozer and issue a move order. The destination ring should shrink and fade in place while the unit moves. Switch the HUD with Control + Shift + H and repeat. The GPUI pass starts before the order hints, retaining the original 16 segments and center dot, then draws the window tree above them. In the live Alpine Assault check the idle dozer HUD emitted 34 primitives, rising to 51 for the marker and returning to 34 after expiry.

Select the China and GLA command centers in consecutive matches. Compare their portraits, cash and available commands before and after the HUD switch.

In skirmish, press Tab or click Roster to open the match roster. Verify one row per occupied slot and check that Escape and the close button dismiss it without issuing a battlefield order.

The modern report shows the player count in the first column heading. The first statistic stays close to the longest visible player name as the window widens.

### Full lobbies and campaign history

In Select Map, scroll the official list and choose **8** in the Players filter. The English retail catalog shows six of 62 maps. Choose Twilight Flame and confirm that the preview has eight start positions. Filtering preserves the original WND list indices and leaves the selected map in place until a tile is chosen. **All** restores the list, including custom maps with no capacity suffix.

Start with one fixed opposing general and six random opponents. The loading panel and match roster share the original GameInfo rules for apparent sides and colors. Opposing random armies keep their question mark when ShowRandomPlayerTemplate is enabled. Allied players and observers can see the resolved armies. The report after the match shows the actual factions. Verify all eight rows, Tactical Analysis and Exit at 1280 × 800.

Start the first GLA mission and keep the game focused through the prelude. During the street-level shot, check the ground beneath the distant buildings behind the hills. The opening script requests four extra terrain blocks per axis (257 samples total on this map), then two, then zero. The test `cinematic_horizon_keeps_ground_under_distant_buildings` checks the distant ground and the oversize limits. Check the log for missing MisGLA01 speech files during the sequence.

Compare mission labels across saves, Continue, the briefing and the score screen. A map-specific title takes precedence over the retail script label. The first GLA map has two conflicting unused titles, so it keeps the numbered fallback unless the map supplies a title. In the briefing, check that completed numbered orders move into history and subsequent orders can reuse the number.

In the first USA mission, wait for player control. Open the briefing, read the complete first objective, scroll through earlier captions, close with Escape, then reopen with Tab. Check the equal right and bottom insets of Close.

Open Exit Game and cancel. Repeat in a paused campaign with Exit Mission. Confirm Restart Mission after Continue. Check that the original map loads with its clock reset. Repeat with a saved Challenge and check the selected general and starting cash.

Capture successive frames entering and leaving pause. Check for a frame of colored rectangles or a partially populated menu. During campaign footage, scripts disabling icon UI should suppress new floating income labels while the economy continues.

Save after receiving an objective, return to the shell, then Continue. Compare the selected side, cash, radar, fog, view and briefing history. The campaign's map chooses the local human when there is no saved skirmish slot. The gallery and Continue card look up the retail mission title in the receiving game text catalog.

With the campaign briefing open, close it with the mouse. Pause and load a skirmish quicksave captured with Ctrl+S. Press Tab immediately after the load. The roster should appear on the first press, without a trip through pause to clear the saved modifiers. Close it, load the campaign again and verify that Tab shows only the campaign's own entries. Raw camera continuations retain their recorded keys for deterministic checks. A successful interactive restore clears the old keyboard state.


### Window-local HUD checks

In debug builds with the GPUI runtime host enabled, send `gpui_pointer|move|806|265` or `gpui_pointer|click|870|442` to the session control file. Coordinates are logical pixels from the content area’s upper left. The host dispatches these events to its own GPUI window without moving the system pointer. For the right HUD at 960 × 600, select the USA builder and check that the first position shows the command description to the left of the grid. The second position should clear the selection on empty terrain between the two panels.

For an offline debug playtest, send `gpui_blueprint|GEN1:…` to preview a code at the pointer. Use `gpui_blueprint|1290,1840|GEN1:…` to anchor it at world X and Z when testing without pointer input. Send `gpui_queue_blueprint` separately to exercise the Queue button. The log reports staged sites, unissued sites and deferred requests.

Production counts on command buttons include the active order and the waiting copies of that unit or upgrade at the selected friendly factories. A clockwise sweep reveals the active icon as production advances. If several selected factories are producing the same type, the sweep tracks the most advanced order. The portrait queue groups consecutive identical orders. Its upper-left count includes the active unit. Clicking a group cancels its last copy, keeping active progress until only one remains. The production overview still lists individual orders for reordering or cancellation. Unpaid blueprint requests stay in the separate plan until a factory accepts them.
