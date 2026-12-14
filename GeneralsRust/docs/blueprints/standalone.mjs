// Bundle a file that can be opened directly without serving ES modules.
import { readFile } from "node:fs/promises"
const read = name => readFile(new URL(name, import.meta.url), "utf8")
const codec = await read("codec.mjs")
const example = await read("air-base.json")
const html = (await read("index.html"))
  .replace('import {encodeBlueprint,decodeBlueprint} from "./codec.mjs"', () => codec)
  .replace('await (await fetch("./air-base.json")).text()', () => JSON.stringify(example).replaceAll("<","\\u003c"))
process.stdout.write(html)
