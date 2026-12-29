import { build } from "esbuild"
import { execFileSync } from "node:child_process"
import { copyFileSync, rmSync, mkdirSync, readFileSync, writeFileSync } from "node:fs"

rmSync("dist/site", { recursive: true, force: true })
mkdirSync("dist/site", { recursive: true })
for (const asset of ["mark.svg", "intersection.webp"])
  copyFileSync("public/" + asset, "dist/site/" + asset)
execFileSync("tailwindcss", ["-i", "src/styles.css", "-o", "dist/generated.css", "--minify"], {
  stdio: "inherit",
})
const common = {
  bundle: true,
  minify: true,
  target: "es2022",
  define: { "process.env.NODE_ENV": '"production"' },
}
await Promise.all([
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
    entryPoints: ["dist/generated.css"],
    loader: { ".woff2": "dataurl" },
    outfile: "dist/site/styles.css",
  }),
])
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
