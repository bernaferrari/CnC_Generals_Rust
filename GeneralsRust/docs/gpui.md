# Comparing GPUI and WND on macOS

From `GeneralsRust`, build the offline debug binary once with your retail assets configured.

```sh
cargo build --locked -p generals_main --bin generals --no-default-features --features gpui-menu
```

Choose a renderer at launch. All three commands use the same binary and save format.

| Menus | Match HUD | Launch command |
| --- | --- | --- |
| Original | Original | `./target/debug/generals -menu_backend wnd` |
| GPUI | Original | `./target/debug/generals -menu_backend gpui -hud_backend wnd` |
| GPUI | GPUI overlay | `./target/debug/generals -menu_backend gpui -hud_backend gpui` |

During a match with GPUI menus, press **Control + Shift + H** to switch the HUD in place. Close any menus first. The shortcut affects only the current session. To compare, select the Command Center, hover over a production command, and switch while the description is visible. The price, selection and queue should stay the same.

WND is the default menu backend. With GPUI menus, the HUD follows the menu style unless explicitly selected. Set `GENERALS_GPUI_STYLE=classic` for the classic GPUI style. The GPUI HUD requires the macOS single-window host.

## What each renderer owns

- WGPU renders the battlefield. GPUI composites menus and the supported HUD controls over it.
- The original WND controls supply geometry, localized labels, prices, callbacks and hit targets. GPUI draws command and queue portraits, cash, construction and countdown text, descriptions and a production progress strip.
- The radar, frame, original production clock and special button states still draw through the game renderer. A control stays with WND if its artwork is unavailable. This lets you compare individual controls without duplicating gameplay logic.
