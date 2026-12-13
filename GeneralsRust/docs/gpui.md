# Comparing GPUI and WND on desktop

From `GeneralsRust`, build the debug binary with your retail assets configured. The default features include networking.

```sh
cargo +1.100.0 build --locked -p generals_main --bin generals --features gpui-menu,network
```

Use `--ui gpui` or `--ui wnd` to switch the entire interface at launch. Both use the same binary and save format. An explicit `-menu_backend` or `-hud_backend` takes precedence over the preset in either order.

| Menus | Match HUD | Launch command |
| --- | --- | --- |
| Original | Original | `./target/debug/generals --ui wnd` |
| GPUI | Original | `./target/debug/generals --ui gpui --hud-backend wnd` |
| GPUI | GPUI overlay | `./target/debug/generals --ui gpui` |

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
| Rotate the preview | R or Shift + R |
| Queue five units | Shift-click the training button |
| Inspect all production | Hover over the cash display |
| Toggle tactical pause when enabled | P |
| Cancel building placement and keep the builder selected | Right-click |
| Pan | Two-finger scroll, middle-drag, right-drag, or Space + left drag |
| Rotate the camera | Alt + middle drag |
| Pan horizontally | Shift + wheel |
| Zoom at the pointer | Pinch, mouse wheel, or Command/Control + scroll |
| Zoom in or out | Command + plus or minus, or Control if the shortcut is unassigned |
| Reset zoom to the map’s standard maximum height | Command + 0 |
| Frame your forces, within map zoom limits | Command + 1 |
| Frame the current selection | Command + 2 |
| Swap between the current view and the one before framing or following | Command + 3 |
| Toggle follow on the first selected friendly unit | Command + 4 |
| Assign a group | Control + number |
| Add selected units to a group | Control + Shift + number |
| Add a group to the current selection | Shift + number |
| Select a group and center on the squad | Double-tap its number |
| Look at a group without changing selection | Alt + 0–9 |

With Modern selected, **Options → Shortcuts** uses group 1 as an example. The same shortcuts work for 0 through 9. When a settings tab has keyboard focus, Up and Down switch tabs.

Group jumps preserve zoom and favor the main squad when a scout splits off. Command + 3 takes you back. Holding the right button still counts as a click. Once a pan starts, releasing the button issues no order, even if the pointer returns to its starting point. Manual panning releases camera follow. Tapping Space keeps its original game action. Control + 0 still assigns a control group. Fullscreen edge scrolling is opt-in under Gameplay.

### Modern play

**Options → Gameplay** controls autosave interval and retention, ground orders, simulation speed, tactical pause, contextual tips, edge scrolling, drag tolerance, wheel sensitivity, trackpad sensitivity and keyboard layout. Autosave is off by default. Its intervals use elapsed simulation time and rotate only designated autosave slots. Frame rate remains a separate Display preference.

**Key bindings** swaps letter shortcuts in Classic shortcuts mode. The same swap applies to modified letter shortcuts. Grid follows the two visible command rows from left to right with QWERTYU and ASDFGHJ. WASD swaps those four letters with the arrow keys for camera movement. The original actions remain accessible on the arrows. Text entry retains the normal keyboard layout.

**Accessibility** offers health bar visibility, team contrast, offscreen damage alerts, reduced motion, pointer highlights and separate battlefield text and cinematic caption sizes.

The building picker uses the nearest idle local builder authorized to build the sampled structure. It preserves the orientation, leaves the camera alone and uses normal cost and placement checks. Press the picker again to cancel. Shift keeps the placement tool active. A queued follow-up that has not yet entered the simulation is local input and is dropped on load. Already-issued orders use the normal game archive and recorder.

Click a group above the cash display to recall it. In a mixed selection, click a portrait to isolate a unit, Shift-click to remove it, Ctrl-click to isolate that type, or Ctrl+Shift-click to remove the type. Multiple selected factories share a training batch across available queues.

### Replay practice

Load a skirmish replay in the Modern GPUI HUD. Choose a player from the roster, pause or use the time bar, then choose **Take control** and an opponent difficulty. With no explicit player, the recorded local slot is preferred when playable. Practice starts from the current world and can be saved separately. The source recording stays intact.

Seeking forward applies recorded commands in bounded batches. Seeking backward reopens the recording and reconstructs the match from its original seed, so a long rewind can take time. The progress bar depends on a known replay duration. The takeover requires a surviving player and opponent and does not enable network play.

To check placement, choose a building, hold the left button on clear ground and drag at least five points. The footprint should stay at the press point and rotate toward the pointer. Releasing should build where the preview stood. Modern keeps the original ground point if the camera moves during rotation. Legacy reprojects the original screen point. Walls still use the other end of the drag to set their length.

For a selection check, park two dozers behind the USA Command Center. Hover over each cab, then click. Both actions should target the same vehicle. The visible roof and radar tower should still select the Command Center. Both HUD modes use the same world picking code. It checks the rotated building bounds first, then the rendered rigid meshes when available.

The host measures controls in logical points and renders the scene in backing pixels. A change of display size rescales existing WND controls from their reference rectangles, including hidden controls. The original control bar artwork and the collapsed bar use the new screen dimensions. GPUI adjusts the roster and tooltip text using logical size so Retina scaling is applied once.

For a live comparison, load a skirmish, open the roster and switch between a small window and fullscreen. Close the roster with the mouse, queue a unit, collapse the HUD, return to windowed mode and expand it again. The bottom edge, command icons, queue and radar should stay aligned. Press Control + Shift + H twice with the roster open to check that the original layout is restored in WND.

During a match with GPUI menus, press **Control + Shift + H** to switch the HUD in place. Close any menus first. The shortcut affects only the current session. To compare, select the Command Center, hover over a production command, and switch while the description is visible. The price, selection and queue should stay the same.

WND is the default menu backend. With GPUI menus, the HUD follows the menu style unless explicitly selected. Set `GENERALS_GPUI_STYLE=classic` for the classic GPUI style. The GPUI HUD requires the single-window GPUI host.

## Local multiplayer

Open **Multiplayer → Direct 1v1** in the modern GPUI shell. Use two computers on the same LAN with the same game version and map files. Enter the other computer’s displayed IPv4 address on each computer. Choose the same map and compare the eight-digit codes before both pressing **Start game**. Each computer needs UDP port 8088 available. The game waits up to 60 seconds for players to load.

Direct setup assigns Player 1 to the lower IPv4 address and Player 2 to the higher one. Both use random factions and the same deterministic seed. The code compares setup choices, including the map CRC when available. It does not confirm that the peer has connected.

**Host game** and **Join game** use the experimental LAN lobby. The current discovery and lobby listeners can compete for port 8086, and a guest may receive an incomplete roster. The UI requires a complete roster, installed map and readiness before starting a lobby match. Internet matchmaking is unavailable.

For an offline build use `--no-default-features --features gpui-menu`. The Multiplayer page explains why LAN play is unavailable.

## Offline presentation coverage

| Area | GPUI presentation | Original behavior retained |
| --- | --- | --- |
| Shell | Main menu, Solo Play with campaign insignias, difficulty, general roster, skirmish, map selection, options, honors and credits | Shared campaign and exit requests, authored child-screen actions |
| Match transitions | Startup, deployment with map start positions, mission briefings, pause, mission dialogs and score summaries | Engine progress, mission callbacks and movies |
| Replays | Recording list, map information, playback and named copy, delete and overwrite prompts | Selected filename, recorder admission and confirmation callbacks |
| Saved games | Continue, save browser, load, rename, overwrite and deletion prompts | Save manager, game data and file format |
| Control bar | Frame, selected-unit grid, portraits, veterancy, upgrades, power and rank meters, faction grille, replay flag and general portrait, queued production, cash, construction, descriptions, disabled states, promotion alerts, flashes, shortcut tray slides and countdown clocks | WND screen coordinates, hit targets, pricing and actions |
| Promotions and outcomes | Rank progress, available points, faction insignia, purchased powers and victory, defeat or observer banners | Rank thresholds, purchase eligibility, original artwork, callbacks and animation timing |
| Mission overlays | Scripted popups, military captions and cursor, messages, named counters, countdowns and superweapon timers | Script triggers, placement, text and blink timing |
| Radar | Terrain, shroud, markers, hero and camera indicators | Game radar frame, visibility, input and audio |
| Other visible windows | Ordered fills, clipped atlas artwork, video frames and text from the original draw callbacks | Original layout, animation timing and event dispatch |

GPUI owns focus, scrolling, gestures and presentation. GameClient routes each projected press through `menu_button_route`. Ordinary buttons use the existing gadget directly. Options, restart and replay actions borrow the current game’s services for the callback. A rejected press ends there. Keep gameplay decisions in that shared callback so switching UI cannot change an order, spend money twice or confirm the wrong dialog.

Modern GPUI owns startup, the main, Solo Play, difficulty, Multiplayer and saved-game pages, the
exit confirmation and the credits roll. Their action IDs retain the decorated
retail names so keyboard navigation, save previews and artwork work across
both backends. These IDs do not require a corresponding window instance.
The receiving game still owns campaign launch, saved games, music and exit.

Opening Options, skirmish, the general roster or the replay browser still admits
an authored child layout. Match control state, promotions and interactive
mission dialogs also use WND. Static outcome banners read the original
geometry without creating a widget tree. Classic GPUI and WND retain the
original shell for comparison.

For projected layouts, GPUI handles menu hit testing and resolves button, checkbox and radio actions by control identity. It checks visibility, capture and modal scope before dispatching to the original gadget. Options, replay loading and restart use the named gadget with the current host’s preferences, recorder and game state. They no longer simulate clicks at WND coordinates. Skirmish start markers accept right clicks only when the original button enables them. WND retains the match hit targets, callbacks and control state. GPUI reads each supported panel as a complete snapshot and paints it at the corresponding position in the window stack. Promotions and the command bar share one icon reader. An unsupported child or missing required image leaves the panel on the ordered paint path so a partial projection cannot hide a control. Additive effects stay in WGPU because their color depends on the underlying scene.

WGPU supplies the 3D scene and annotations. The final unit text pass draws group numbers and formation letters once using the same projected health region as the icon pass. Both UI modes use this pass. GPUI handles menu composition and projects the original window paint commands for the match HUD. GPUI receives clipped atlas rectangles, rotation, tint and opacity directly from DrawImage, including the control bar frame and meters. The renderer builds triangles for a rejected image at its original position in the draw order. The control bar projects button captions, shortcut counts, three-piece button artwork and delivery progress directly. The control bar and radar follow their original draw order, so later windows can cover them. Mission text persists between simulation updates and clears when the world changes. Gameplay still runs through the receiving game instance. Switching the renderer does not rebuild the match.

In skirmish, moving an eight-player roster to a two-player map shows the localized capacity warning in the header. Returning to a larger map clears the warning without discarding opponents. The original start callback still validates the lobby. In-game options continue the current match’s pause backdrop behind the hidden control bar.

The general picker follows its visible columns with the arrow keys. Home and End focus the first and last available generals. With the pause menu itself focused, Enter resumes play. Multi-choice prompts require an explicit choice.

In the modern replay library, use Up and Down to move through recordings or Home and End to jump to either end. The selection scrolls into view. Enter or a double-click starts the selected replay when playback is enabled.

The modern battle report keeps Save Replay beside the match clock. The replay summary shows only the applicable exit action. In the observer list, clicking a name or its faction icon selects the same player. The label uses the player color as an accent. An unassigned team leaves the name alone. The classic GPUI style and original WND retain the authored labels.

The credits lead with the 2026 Rust rewrite by Bernardo Ferrari. Original Game Credits then uses the installed Credits.ini and localized game text in its original order. The replay browser sends Load through the original gadget and its forwarding panels. A full shell reset shuts down each stacked layout without restarting the main menu background map. Ordinary Back still initializes the newly exposed layout.

Restart Mission goes through the original confirmation gadget in both modes. For a loaded skirmish, the new match takes its map, player slots, resolved armies, start positions and rules from the saved initial setup.

Continue, Load Game and Ctrl+L present the saved battlefield in GPUI before the synchronous restore. Older saves use the map preview when available. The original pump runs its callbacks and audio, then GPUI shows the admitted roster before handing off to the restored world.

When the campaign or Challenge player provides a visible video buffer, GPUI projects the loading window repaint with its timed labels and portraits. A missing movie keeps the static briefing. The synchronous map load can hold the last frame until control returns to the window. Skirmish start markers use the visible WND button centers and the map rectangle excluding letterboxing. An empty assignment never reveals a player number.

Unsupported textures or blend modes stay with WGPU. A missing portrait leaves the original command button in charge until the GPUI artwork is ready. The live 3D view and these fallbacks are separate from menu navigation.

## Campaign data and playback

The movie player looks for loose movies under the installation containing the mounted INIZH.big. An explicit `GENERALS_ASSETS_DIR` or `GENERALS_RETAIL_DIR` takes precedence. Mod movies take priority over localized and shared movies. GPUI sends initial focus and subsequent activation changes to the engine. As in LoadScreen.cpp, losing focus skips a campaign prelude and advances Challenge playback offscreen.

To inventory the installed English Zero Hour missions, run the following from `GeneralsRust`.

```sh
python3 -B Code/Main/scripts/inventory_mission_ui.py "$GENERALS_RETAIL_DIR" --check-retail
```

Add `--json` to inspect map names, script branches, action parameters and unresolved labels. The inventory includes dormant scripts. In the English retail archive, eight unresolved labels belong to disabled scripts with no references. Three more are in a disabled group shadowed by an earlier group of the same name. Inspect the script and group offsets again for modified maps. It checks the installed data independently of whether a player reaches a branch. Verify playback in the focused game window by watching a campaign introduction and both general portraits in Challenge, then check that the map starts.

## Retail window inventory

To classify every layout in the installed Zero Hour archive and inspect the offline widget trees, run this from `GeneralsRust` on a desktop host.

```sh
GENERALS_RETAIL_CONTENT_ROOT="$GENERALS_RETAIL_DIR" cargo test --locked -p generals_main --no-default-features --features gpui-menu --lib gpui_menu_host::layout_inventory:: --include-ignored --nocapture --test-threads=1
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

For a live audit, set `RUST_LOG=warn,generals_main::cnc_game_engine::gpui_menu_host::surface=trace`. Each `GPUI winRepaint` record counts projected primitives, retained GPU draws and images accepted before tessellation. Compare the same scene with both HUD settings. A zero fallback count alone cannot detect an omitted callback. Verify the frame, command icons, tooltip, clocks and radar visually.

For radar alerts, compare the same match with each HUD. A message alone should never trigger a chirp. The first visible draw plays RadarEvent once for each new marker except beacon pulses. Fake events never draw. Check that the marker rotates, shrinks, fades and disappears even when no unit moves. The GPUI test `marker_rotation_fade_and_expiry_are_independent_of_object_uploads` checks these stages, texture reuse and the next changed object layer. The in-game log should contain no failed RadarGeneric, RadarAlly, RadarAttack or DeathSmoke requests.

For a repeat-match check, start a skirmish and verify the map preview, roster and faction features appear during the load. Exit through the pause menu, dismiss the score screen, reopen the map picker, cancel and start another match. Return to Solo Play and launch Challenge in the same process. This exercises the retained shell window IDs and ensures a cleared match cannot prevent the next launch from reaching GameLogic.

For a replay check, use a random opponent and leave start positions unassigned. Compare the final report with the replay summary, including the opponent name, elapsed time, map and zero scores. Check the log for replay desyncs even if the scores match. Repeat after relaunching the game to catch IDs that depend on startup order. Older port recordings may have lost random lobby choices, selected objects or the original template identities. Their missing data cannot be reconstructed reliably.

At a 120 Hz frame limit, queue a unit and watch its radial shading and progress strip. Both use one sample from the control bar. The spy satellite button and shortcut must keep their cooldown shading through repeated repaints, including when switching HUDs. When a queue slot empties or a power becomes ready, the next update clears the shading. Use `generals_main::cnc_game_engine::gpui_menu_host::hud=trace` to inspect the sampled percentages.

For the shortcut tray, unlock a power and clear the selection. Check that the tray slides into place and the recharge clock continues. Switch HUDs during recharge. When several sources provide the same power, the most ready source should determine the clock. Check that the tray slides out when the last source is lost.

For replay file dialogs, use a temporary profile and an isolated Desktop. Verify the full filename before confirming a copy, deletion or overwrite. Move the selected file away while its delete dialog is open. Closing the resulting error should return to a refreshed list without affecting another recording.

At 1344×756, compare the China cash frame, command cameos and radar against WND. GPUI images use the destination rectangle’s aspect ratio before fitting the atlas crop. This keeps the artwork aligned with the original hit targets on wide screens.

Open promotions with the stars button while the HUD is refreshing. The nine-frame fade should finish, then a press held across multiple updates should purchase exactly one eligible promotion. Check the point balance, disabled alternatives and Done. Start a second match with a different faction to verify the window art changes with the control bar.

In Challenge, select a general twice, hover a different portrait and then select it. Hover should leave the first checkmark in place. Selecting the second portrait should move the checkmark and leave Play available.

At the end of a replay, compare the first statistic with its header across short and long player names. Replay Summary and Battle Report share a measured roster column with a cap for long names. Tactical Analysis sits directly below the last row. The classic score layout retains its own spacing.

For each faction, compare the empty command grid with WND. The GPUI copy of the retail base texture extends the interior scanlines over the inset bevel. The metal trim, minimap, buttons and hit targets should stay fixed. Inspect occupied and empty transport slots after changing factions. The empty exit image comes from the active scheme.

Start the USA campaign with the briefing enabled. Adjacent identical opaque tiles can share a canvas within one clip. A late video decode consumes its frame interval without skipping packets. Check the transition into the mission, including translated military captions and the reopened briefing history. The receiving window manager resolves map strings before the base catalog. The native pass submits full-screen movie, copyright, letterbox bars and cinematic captions after the HUD and cursor. The video texture reuse tests check this order with a synthetic movie and a bold caption.

In a USA skirmish, select the dozer and issue a move order. The destination ring should shrink and fade in place while the unit moves. Switch the HUD with Control + Shift + H and repeat. The GPUI pass starts before the order hints, retaining the original 16 segments and center dot, then draws the window tree above them. In the live Alpine Assault check the idle dozer HUD emitted 34 primitives, rising to 51 for the marker and returning to 34 after expiry.

Select the China and GLA command centers in consecutive matches. Compare the frame, portrait, cash and available commands before and after the HUD switch. A disabled grayscale upgrade uses half the incoming image opacity. The frame and the cooldown artwork keep their own opacity. In GLA, check the small upgrade next to the building portrait.

In skirmish, press Tab or click the speech bubble to open the match roster. The compact GPUI panel has one row per occupied slot. Each row pairs the faction emblem with the player name and army, with team and status on the right. The top-right × uses the live Diplomacy.wnd Close button. Try Tab again, Escape and a mouse click on Close separately. The original HUD and classic style retain the original layout. Check that only occupied slots appear, that computer names are localized and that local and computer slots have no mute buttons. Campaign games use the same communicator to open the mission history. A modal window or focused text field retains its keyboard input.

The modern report shows the player count in the first column heading. The first statistic stays close to the longest visible player name as the window widens. In replay observer mode the CPU or team label follows the name inside the original click target. The player detail panel reads the player name, four translated headings and four live counts independently. The player color underlines the name. Headings and counts share four equal columns, with the faction flag above Back. The original controls retain their draw order.

### Full lobbies and campaign history

In Select Map, scroll the official list and choose **8** in the Players filter. The English retail catalog shows six of 62 maps. Choose Twilight Flame and confirm that the preview has eight start positions. Filtering preserves the original WND list indices and leaves the selected map in place until a tile is chosen. **All** restores the list, including custom maps with no capacity suffix.

Start with one fixed opposing general and six random opponents. The loading panel and match roster share the original GameInfo rules for apparent sides and colors. Opposing random armies keep their question mark when ShowRandomPlayerTemplate is enabled. Allied players and observers can see the resolved armies. The report after the match shows the actual factions. Verify all eight rows, Tactical Analysis and Exit at 1280 × 800.

Start the first GLA mission and keep the game focused through the prelude. During the street-level shot, check the ground beneath the distant buildings behind the hills. The opening script requests four extra terrain blocks per axis (257 samples total on this map), then two, then zero. The test `cinematic_horizon_keeps_ground_under_distant_buildings` checks the distant ground and the oversize limits. Check the log for missing MisGLA01 speech files during the sequence.

Compare mission labels across saves, Continue, the briefing and the score screen. A map-specific title takes precedence over the retail script label. The first GLA map has two conflicting unused titles, so it keeps the numbered fallback unless the map supplies a title. In the briefing, check that completed numbered orders move into history and subsequent orders can reuse the number.

In the first USA mission, wait for player control. Open the communicator, read the complete first objective, scroll back to earlier location captions, close with Escape, then reopen with Tab. The GPUI briefing uses the current map title and local faction emblem. It separates orders from other translated ListboxSolo entries, newest first in each section. WND supplies plain text, so the view recognizes multiline objective headings and numbered headings ending in a colon. If none match, it highlights the latest entry. Below 670 logical pixels the log follows the orders in one scrollable column. The briefing and roster keep the authored slide. The briefing keeps the bottom-right Close button. Check the equal right and bottom insets and click Close with window animations disabled to exercise synchronous dismissal. The WND backend keeps the original list.

In the modern shell, open Exit Game. Tab should select No first. Move right to Yes, left to No and press Enter. Repeat in a paused campaign with Exit Mission, then press Escape on Yes to cancel. Confirm Restart Mission after Continue. The receiving WND should invoke the same restart handler as a physical click and return to the original map through Loading, with the mission clock reset. Repeat with a saved Challenge and check the selected general and starting cash.

Capture successive frames while entering and leaving pause. QuitFull and QuitNoSave update their authored transition state, while the GPUI menu owns the button artwork. Check for a frame of colored rectangles or a partially populated menu. During campaign footage, scripts disabling icon UI also suppress new floating income labels while the economy keeps running.

Save after receiving an objective, return to the shell, then Continue. Compare the selected side, cash, radar, fog, view and briefing history. The campaign's map chooses the local human when there is no saved skirmish slot. The gallery and Continue card look up the retail mission title in the receiving game text catalog.

With the campaign briefing open, close it with the mouse. Pause and load a skirmish quicksave captured with Ctrl+S. Press Tab immediately after the load. The roster should appear on the first press, without a trip through pause to clear the saved modifiers. Close it, load the campaign again and verify that Tab shows only the campaign's own entries. Raw camera continuations retain their recorded keys for deterministic checks. A successful interactive restore clears the old keyboard state.
