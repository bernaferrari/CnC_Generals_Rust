import { build } from "esbuild"
import { execFileSync } from "node:child_process"
import { copyFileSync, rmSync, mkdirSync, readFileSync, writeFileSync } from "node:fs"

rmSync("dist/site", { recursive: true, force: true })
mkdirSync("dist/site", { recursive: true })
// Isolate this browser build from any concurrent Wasm contestant builds.
execFileSync(
  "cargo",
  [
    "build",
    "--locked",
    "--release",
    "--lib",
    "--manifest-path",
    "../Cargo.toml",
    "--target",
    "wasm32-unknown-unknown",
    "--features",
    "demo",
    "--target-dir",
    "dist/rust",
  ],
  { stdio: "inherit" },
)
copyFileSync("dist/rust/wasm32-unknown-unknown/release/traffic_challenge.wasm", "dist/demo.wasm")
for (const asset of ["mark.svg", "intersection.webp"])
  copyFileSync("public/" + asset, "dist/site/" + asset)
execFileSync("tailwindcss", ["-i", "src/styles.css", "-o", "dist/generated.css", "--minify"], {
  stdio: "inherit",
})
const common = {
  bundle: true,
  loader: { ".wasm": "binary" },
  minify: true,
  target: "es2022",
  define: { "process.env.NODE_ENV": '"production"' },
}
await Promise.all([
  build({
    ...common,
    entryPoints: ["src/replay-controls.tsx"],
    format: "iife",
    outfile: "dist/site/replay-controls.js",
  }),
  build({
    ...common,
    entryPoints: ["src/client.tsx"],
    format: "iife",
    outfile: "dist/site/app.js",
  }),
  build({
    ...common,
    platform: "node",
    entryPoints: ["src/render.tsx"],
    outfile: "dist/render.cjs",
    packages: "external",
  }),
  build({
    ...common,
    platform: "node",
    format: "esm",
    entryPoints: ["src/live/engine.test.ts"],
    outfile: "dist/test-demo.mjs",
  }),
  build({
    ...common,
    entryPoints: ["dist/generated.css"],
    loader: { ".woff2": "dataurl" },
    outfile: "dist/site/styles.css",
  }),
])
execFileSync(process.execPath, ["dist/test-demo.mjs"], { stdio: "inherit" })
const fonts = [
  "@fontsource-variable/inter",
  "@fontsource/barlow-condensed",
  "@fontsource/ibm-plex-mono",
]
const licenses = fonts.map(
  (name) => name + "\n" + readFileSync("node_modules/" + name + "/LICENSE", "utf8"),
)
writeFileSync(
  "dist/site/licenses.txt",
  [readFileSync("NOTICE.txt", "utf8"), ...licenses].join("\n\n"),
)
