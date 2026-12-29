// Exercise the actual packaged binary and JS frame decoder before publishing.
import assert from "node:assert/strict"
import { open } from "./engine"

for (const [course, count] of [24, 36, 72, 432, 20].entries()) {
  for (let planner = 0; planner < 4; planner++) {
    const world = await open(course, planner)
    try {
      assert.equal(world.hz, 30)
      assert.equal(world.units.length, count)
      assert.equal(world.walls.length, world.cols * world.rows)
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
      if (course === 0) {
        assert.equal(world.order(0, 380, 215), false)
        assert.equal(world.order(0, 140, 120), true)
        assert.equal(world.advance(0), world.duration)
        assert.equal(world.units[0].gx, 120)
        assert.equal(world.units[0].gy, 80)
      }
    } finally {
      world.close()
    }
  }
}
console.log("Playground verified all 20 course and planner combinations")
