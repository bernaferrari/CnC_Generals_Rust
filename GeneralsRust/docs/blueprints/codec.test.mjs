import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import test from "node:test"
import { encodeBlueprint, decodeBlueprint } from "./codec.mjs"

const read = name => readFile(new URL(name, import.meta.url), "utf8")
const sites = JSON.parse(await read("air-base.json"))

test("published USA code matches the editable example", async () => {
  assert.deepEqual(await decodeBlueprint(await read("air-base.txt")), sites)
})
test("mod templates and ordered upgrades round trip", async () => {
  const plan = structuredClone(sites)
  plan[0].building.template = "ModFactory"
  plan[0].jobs = [{upgrade:"ModUpgrade"}, {unit:"ModUnit"}]
  assert.deepEqual(await decodeBlueprint(await encodeBlueprint(plan)), plan)
})
test("invalid or oversized codes are refused", async () => {
  for (const code of ["other", "GEN1:!", "GEN1:A", "GEN1:" + "A".repeat(65536)]) {
    await assert.rejects(decodeBlueprint(code))
  }
})
test("site and job limits apply before compression", async () => {
  await assert.rejects(encodeBlueprint(Array(65).fill(sites[0])))
  await assert.rejects(encodeBlueprint([{...sites[0], jobs:Array(17).fill({unit:"jet"})}]))
  await assert.rejects(encodeBlueprint([{...sites[0], jobs:[{unit:"a",upgrade:"b"}]}]))
})
