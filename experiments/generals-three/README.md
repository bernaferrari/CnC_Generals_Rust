# Field view

A standalone Three.js inspector for short `generals.frame_trace.v2` recordings. The self-contained distribution is `dist/field-view.html`. Open it in a browser with WebGPU or WebGL 2. It starts on a generated formation. **Open trace** reads a local JSON file in the tab. Drag to orbit, right-drag to pan, scroll to zoom, and use the arrows to step one tick. **Fit view** restores the full trace bounds.

Each marker shows a recorded root position and heading. The colors distinguish teams in encounter order and repeat after five teams. Every object uses the same proxy geometry. The flat grid, lighting, camera, and colors belong to the viewer. All recorded objects are visible. A paused viewer redraws only on changes.

## Build independently

Copy this folder outside the game repository. With Node 24 and npm, run the following commands in that copy.

```sh
npm ci
npm test
npm run build
npm run dev
```

The build also generates the portable HTML. The development server is optional. No Cargo toolchain, game installation, or game process is necessary.

## Check the portable build

The browser test requires Playwright Chromium. Run `npx playwright install chromium` if the matching browser is missing. After building, run `npm run test:browser` for a generated six-tick fixture. To validate a copy of the actual six-frame smoke trace, use `npm run test:browser -- /absolute/path/to/smoke.json`. The test expects the `smoke_attack` scenario. On a Mac with Metal, set `TEST_GPU=1` to require WebGPU in the test browser. The default test exercises WebGL 2.

## Input limits

Open trusted local recordings up to 32 MiB, 3,600 frames and 4,096 objects per frame. Parsing is synchronous. Short clips work best. The adapter checks increasing ticks, the final tick, unique object IDs, and finite coordinates. It interpolates positions and headings between adjacent ticks for a matching ID, template, and team. A trace cannot identify every teleport or ID reuse. Inspect integer ticks for exact recorded values.

The viewer never invokes game tools, reads game directories, or uploads traces. Keep local recordings outside the development server root. No game content is included.
