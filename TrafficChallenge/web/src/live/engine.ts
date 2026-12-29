// This module is imported on demand. Bundling the bytes keeps file:// installations offline.
import bytes from "../../dist/demo.wasm"

interface Simulation {
  memory: WebAssembly.Memory
  demo_open(course: number, planner: number): number
  demo_close(handle: number): void
  demo_frame(handle: number, steps: number, reverseGroups: number): number
  demo_aim(handle: number, group: number, x: number, y: number): number
  demo_order(handle: number, group: number, x: number, y: number): number
}

// Eight header words, terrain cells, then one record per vehicle (Demo::snapshot).
const stride = 11
const kinds = ["medium", "car", "infantry", "light", "heavy"] as const
const compiled = WebAssembly.compile(bytes)
export async function open(course: number, planner: number) {
  const instance = await WebAssembly.instantiate(await compiled)
  const wasm = instance.exports as unknown as Simulation
  const handle = wasm.demo_open(course, planner)
  if (!handle) throw new Error("Invalid planner or course")
  let reverseGroups = 0
  function frame(steps: number) {
    const start = wasm.demo_frame(handle, steps, reverseGroups)
    // Rust can grow linear memory during a tick. Never reuse a detached view.
    return new Float32Array(wasm.memory.buffer, start)
  }
  const data = frame(0)
  const [cols, rows, cell, count, hz, duration] = data
  const offset = 8 + cols * rows
  const walls = data.slice(8, offset)
  let settledAt = data[7]
  const units = Array.from({ length: count }, (_, id) => {
    const start = offset + id * stride
    const [x, y, angle, gx, gy, halfLength, halfWidth, classId, group, status, speed] =
      data.subarray(start, start + stride)
    const kind = kinds[classId]
    if (!kind) throw new Error("Unknown unit class")
    return { x, y, angle, gx, gy, halfLength, halfWidth, kind, group, status, speed }
  })
  const groups = [...new Set(units.map((a) => a.group))].map((group) => {
    const members = units.filter((a) => a.group === group)
    const { kind, halfLength, halfWidth, speed } = members[0]
    return {
      id: group,
      count: members.length,
      kind,
      length: 2 * halfLength,
      width: 2 * halfWidth,
      speed,
    }
  })
  return {
    width: cols * cell,
    height: rows * cell,
    cell,
    cols,
    rows,
    walls,
    units,
    groups,
    hz,
    duration,
    get settledAt() {
      return settledAt
    },
    advance(steps: number) {
      const values = frame(steps)
      for (let i = 0; i < count; i++) {
        const unit = units[i]
        const at = offset + i * stride
        unit.x = values[at]
        unit.y = values[at + 1]
        unit.angle = values[at + 2]
        unit.gx = values[at + 3]
        unit.gy = values[at + 4]
        unit.status = values[at + 9]
      }
      settledAt = values[7]
      return values[6]
    },
    reverse(group: number, enabled: boolean) {
      if (enabled) reverseGroups |= 1 << group
      else reverseGroups &= ~(1 << group)
    },
    aim(group: number, x: number, y: number) {
      const start = wasm.demo_aim(handle, group, x, y)
      if (!start) return null
      const n = groups.find((g) => g.id === group)!.count
      // Copy the small preview, which can outlive subsequent Wasm memory growth.
      return new Float32Array(wasm.memory.buffer, start, 1 + n * 3).slice()
    },
    order: (group: number, x: number, y: number) => !!wasm.demo_order(handle, group, x, y),
    close: () => wasm.demo_close(handle),
  }
}

export type World = Awaited<ReturnType<typeof open>>
