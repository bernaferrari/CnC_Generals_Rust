// Exercise the actual packaged binary and JS frame decoder before publishing.
import assert from "node:assert/strict"
import { courses } from "./courses"
import { Camera } from "./camera"
import { open } from "./engine"

for (const [course, { id, count }] of courses.entries()) {
  for (let planner = 0; planner < 4; planner++) {
    const world = await open(course, planner)
    try {
      assert.equal(world.hz, 30)
      assert.equal(world.units.length, count)
      assert.equal(world.walls.length, world.cols * world.rows)
      if (id === "mixed-armor") {
        assert.deepEqual(
          world.groups.map(({ kind, length, width, speed }) => [kind, length, width, speed]),
          [
            ["light", 22, 14, 68],
            ["medium", 32, 20, 48],
            ["heavy", 44, 28, 30],
          ],
        )
      }
      if (id === "right-of-way") assert.equal(world.units.filter((a) => a.status === 3).length, 3)
      const start = structuredClone(world.units)
      assert.equal(world.advance(0), 0)
      assert.deepEqual(world.units, start)
      for (let t = 0; t < world.duration; t += 8) {
        const steps = Math.min(8, world.duration - t)
        assert.equal(world.advance(steps), t + steps)
      }
      assert.ok(world.units.some((a, i) => a.x !== start[i].x || a.y !== start[i].y))
      for (const a of world.units) {
        assert.ok(
          Number.isFinite(a.angle) &&
            a.x >= 0 &&
            a.y >= 0 &&
            a.x < world.width &&
            a.y < world.height,
        )
        assert.ok([0, 1, 2].includes(a.status))
      }
      assert.equal(
        world.settledAt > 0,
        world.units.every((a) => a.status === 1),
      )
      assert.ok(world.settledAt <= world.duration)
      if (id === "regroup") assert.equal(world.units[0].gx - start[0].gx, 367)
      if (id === "gate") {
        const before = structuredClone(world.units)
        assert.equal(world.aim(0, -10, 12), null)
        assert.equal(world.aim(0, 380, 215)?.[0], 0)
        const preview = world.aim(0, 140, 120)!
        assert.equal(preview.length, 1 + 3 * world.groups[0].count)
        assert.deepEqual([...preview.slice(0, 4)], [1, 120, 80, 0])
        world.advance(0)
        assert.deepEqual(world.units, before)
        assert.equal(world.order(0, 380, 215), false)
        assert.equal(world.order(0, 140, 120), true)
        assert.equal(world.advance(0), world.duration)
        assert.equal(world.settledAt, 0)
        assert.equal(world.units[0].gx, 120)
        assert.equal(world.units[0].gy, 80)
      }
    } finally {
      world.close()
    }
  }
}
// The player can rescue a trapped column without changing the planner.
const rescue = await open(
  courses.findIndex((c) => c.id === "backout"),
  3,
)
try {
  rescue.reverse(0, true)
  for (let t = 0; t < rescue.duration; t += 8) rescue.advance(Math.min(8, rescue.duration - t))
  assert.ok(rescue.units.every((a) => a.status === 1))
} finally {
  rescue.close()
}
console.log(`Playground verified all ${courses.length * 4} course and planner combinations`)

const camera = new Camera(800, 400)
assert.deepEqual(camera.transform(400, 300), { scale: 0.5, left: 0, top: 50 })
camera.setZoom(2)
camera.pan(-9000, 9000)
assert.deepEqual(camera.transform(400, 300), { scale: 1, left: -400, top: 0 })
assert.deepEqual(camera.transform(800, 600), { scale: 2, left: -800, top: 0 })
camera.setZoom(1)
assert.deepEqual([camera.x, camera.y], [400, 200])

// A scrub replays accepted edits at the exact tick, including multiple changes
// at one tick. A failed order must never erase a future command.
const history = await open(
  courses.findIndex((c) => c.id === "gate"),
  0,
)
try {
  assert.throws(() => history.seek(1.5), RangeError)
  assert.throws(() => history.seek(history.end + 1), RangeError)
  history.advance(91)
  history.reverse(0, true)
  assert.ok(history.order(0, 140, 120))
  history.advance(20)
  history.reverse(0, false)
  history.advance(100)
  const after = structuredClone(history.units)
  assert.equal(history.end, history.duration + 91)
  history.seek(30)
  assert.equal(history.reversed, 0)
  assert.equal(history.order(0, -1, 0), false)
  history.seek(91)
  assert.equal(history.reversed, 1)
  assert.equal(history.units[0].gx, 120)
  history.seek(211)
  assert.deepEqual(history.units, after)
  assert.equal(history.reversed, 0)
  history.seek(0)
  history.reverse(0, true)
  history.seek(211)
  assert.equal(history.reversed, 1)
  assert.equal(history.end, history.duration)
  assert.notDeepEqual(history.units, after)
} finally {
  history.close()
}
