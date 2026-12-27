# Share a Generals blueprint

In a skirmish or single-player game with GPUI and Modern controls, select your buildings and press **Ctrl+C** or **Cmd+C**. Copying a preview works too. **Share** copies the staged layout. Paste the code with **Ctrl+V** or **Cmd+V** over the battlefield. The first compatible building anchors the preview. Rotate with **R**, mirror with **F**, and use **Ctrl+Alt+V** to move it again.

Try the [USA air base](air-base.txt) with a USA builder and command center. The [editable plan](air-base.json) includes two Raptor orders. Use a clear area with room for the airfield, power plant and supply center.

**Build next** places a single building without buying its production list. **Queue** authorizes the entire plan, including future purchases and required research. When all prices are known the button shows an estimate for the buildings and explicit orders. Hover for the total time if everything ran in sequence. Builders can work in parallel. Travel and extra research are excluded.

Set **Blueprint cash reserve** in Options to protect $500, $1,000, $2,000 or $5,000. Scheduled purchases wait until the price leaves that amount available. The reserve defaults to off and does not restrict manual purchases. Pasting alone never places a building, issues orders or spends supplies.

- The active builders and command sets determine which templates and jobs can be used. Unavailable entries are skipped. Mods should use their exact INI identifiers.
- The game checks nearby builders and construction rules. A locked building can wait for a prerequisite. A building order does not invent extra structures, spend promotion points or bypass build restrictions.
- Production starts after the planned factory exists and finishes construction. Each factory waits for its normal queue to clear. A unit with a NEED_UPGRADE command button waits for the indicated research. Player upgrades can use another eligible building. Object upgrades run on the relevant producer.
- The plan shows each building and its follow-up orders as icons. Repeated units share a quantity badge. Hover an icon to see what it needs. Clear in the Planned row cancels all unpaid requests. The row sits above the selection panel or beside it on short displays. A blocked site returns to the editable plan. Paid orders stay in their normal queues. Unissued requests expire after ten minutes of simulation time. When a builder is lost the game tries a nearby replacement. If none is available, the site returns to the editable plan. Losing a scheduled factory returns its remaining requests to the plan for manual rebuilding.
- Manual saves and autosaves keep staged buildings, queued construction and factory jobs in the same `.sav` file. You can move the save on its own. A builder that already has an order resumes it once, with the planned factory’s production list attached.

## GEN1 for website authors

The [reference module](codec.mjs) uses browser APIs and works in Node 20+. No server or package installation is required. Render template names as plain text.

```js
import { encodeBlueprint, decodeBlueprint } from "./codec.mjs"
const sites = await fetch("./air-base.json").then(response => response.json())
const code = await encodeBlueprint(sites)
const preview = await decodeBlueprint(code)
```

The text contains the literal prefix `GEN1:` followed by unpadded URL-safe Base64 of a zlib stream containing UTF-8 JSON. Use DEFLATE with a zlib wrapper. JSON whitespace, key order and compression level may vary.

The root is an ordered array of 1–64 sites. Each site has a `building` with a `template` string and finite `facing` in radians, and a `position` array of three finite numbers in world units. Use the first building as the origin. X and Z are horizontal. The game samples Y on the destination terrain. Each coordinate has a maximum magnitude of 8192.

Optional `jobs` contains at most 16 entries per site. Each entry is a single-key object with either `unit` or `upgrade` set to an INI name. Repeat entries for additional units. Use nonblank names up to 128 UTF-8 bytes without control characters. Both the code and uncompressed JSON are limited to 65,536 bytes. Do not embed file paths, costs, player IDs, commands or executable logic. The game resolves actions and prices locally.

## Run the editor

Serve this directory as static files, or run `node standalone.mjs > Blueprint.html` and open the resulting file directly. The editor works offline and handles codes locally. Run `node --test codec.test.mjs` to check the format and example.
