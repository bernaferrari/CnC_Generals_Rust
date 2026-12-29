// This module is imported on demand. Bundling the bytes keeps file:// installations offline.
import bytes from "../../dist/demo.wasm"

interface Simulation {
  memory: WebAssembly.Memory
  demo_open(course: number, planner: number): number
  demo_close(handle: number): void
  demo_frame(handle: number, steps: number): number
  demo_order(handle: number, group: number, x: number, y: number): number
}

const compiled = WebAssembly.compile(bytes)
export async function open(course: number, planner: number) {
  const instance = await WebAssembly.instantiate(await compiled)
  const wasm = instance.exports as unknown as Simulation
  const handle = wasm.demo_open(course, planner)
  if (!handle) throw new Error("Invalid planner or course")
  function frame(steps: number) {
    const start = wasm.demo_frame(handle, steps)
    // Rust can grow linear memory during a tick. Never reuse a detached view.
    return new Float32Array(wasm.memory.buffer, start)
  }
  const data = frame(0)
  const [cols, rows, cell, count, hz, duration] = data
  const offset = 7 + cols * rows
  const walls = data.slice(7, offset)
  const units = Array.from({ length: count }, (_, id) => {
    const start = offset + id * 10
    const [x, y, angle, gx, gy, length, width, kind, group, status] = data.subarray(
      start,
      start + 10,
    )
    return { x, y, angle, gx, gy, length, width, kind, group, status }
  })
  const groups = [...new Set(units.map((a) => a.group))].map((group) => {
    const members = units.filter((a) => a.group === group)
    return { id: group, count: members.length, kind: members[0].kind }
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
    advance(steps: number) {
      const values = frame(steps)
      for (let i = 0; i < count; i++) {
        const unit = units[i]
        const at = offset + i * 10
        unit.x = values[at]
        unit.y = values[at + 1]
        unit.angle = values[at + 2]
        unit.gx = values[at + 3]
        unit.gy = values[at + 4]
        unit.status = values[at + 9]
      }
      return values[6]
    },
    order: (group: number, x: number, y: number) => !!wasm.demo_order(handle, group, x, y),
    close: () => wasm.demo_close(handle),
  }
}

export type World = Awaited<ReturnType<typeof open>>
