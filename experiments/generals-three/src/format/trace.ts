export type Point = [number, number, number]
export interface Actor {
  id: number
  template: string
  team: string
  position: Point
  orientation: number
}
export interface Frame {
  frame: number
  objects: Actor[]
}
export interface Trace {
  scenario: string
  frames: Frame[]
}

export const maxBytes = 32 * 1024 * 1024
export const maxActors = 4096

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value))
    throw Error('Expected a JSON record.')
  return value as Record<string, unknown>
}
function name(value: unknown): string {
  if (typeof value !== 'string' || !value.trim() || value.length > 256)
    throw Error('Invalid trace label.')
  return value
}
function uint(value: unknown): number {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < 0 || value > 0xffffffff)
    throw Error('Invalid tick or object ID.')
  return value
}
function coordinate(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || Math.abs(value) > 1e7)
    throw Error('Invalid position or heading.')
  return value
}

// Copy only presentation inputs. Commands and game state never drive viewer behavior.
export function parseTrace(input: unknown): Trace {
  const root = record(input)
  if (root.schema !== 'generals.frame_trace.v2') throw Error('Expected generals.frame_trace.v2.')
  if (!Array.isArray(root.frames) || !root.frames.length || root.frames.length > 3600)
    throw Error('Choose a trace of 1 to 3,600 frames.')
  let previous = -1
  const frames = root.frames.map((raw: unknown): Frame => {
    const row = record(raw)
    const frame = uint(row.frame)
    if (frame <= previous) throw Error('Ticks must increase.')
    previous = frame
    if (!Array.isArray(row.objects) || row.objects.length > maxActors)
      throw Error('Invalid or oversized object list.')
    const seen = new Set<number>()
    const objects = row.objects.map((value: unknown): Actor => {
      const o = record(value)
      const id = uint(o.id)
      if (seen.has(id)) throw Error('Duplicate object ID at tick ' + frame)
      seen.add(id)
      if (!Array.isArray(o.position) || o.position.length !== 3) throw Error('Expected XYZ.')
      return {
        id,
        template: name(o.template),
        team: name(o.team),
        position: o.position.map(coordinate) as Point,
        orientation: coordinate(o.orientation),
      }
    })
    return { frame, objects }
  })
  if (uint(root.final_frame) !== previous) throw Error('Incomplete trace. Check final_frame.')
  return { scenario: name(root.scenario), frames }
}

export function generated(): Trace {
  const frames = Array.from({ length: 300 }, (_, i) => {
    const objects = Array.from({ length: 18 }, (_, id): Actor => {
      const sign = id < 9 ? 1 : -1
      const row = (id % 3) - 1
      const column = Math.floor((id % 9) / 3)
      const angle = (i / 299) * Math.PI * 2 + column * 0.35
      return {
        id,
        template: 'Marker',
        team: sign > 0 ? 'Blue' : 'Red',
        position: [
          sign * (-6 - 4 * column + 3 * Math.sin(angle)),
          row * 4 + sign * 2 * Math.cos(angle),
          0,
        ],
        orientation: (sign > 0 ? 0 : Math.PI) - 0.32 * Math.sin(angle),
      }
    })
    return { frame: i + 1, objects }
  })
  return { scenario: 'Formation study', frames }
}
