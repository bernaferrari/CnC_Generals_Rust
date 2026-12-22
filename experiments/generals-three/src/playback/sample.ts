import type { Point, Trace, Frame } from '../format/trace.ts'

export function toScene([x, y, z]: Point): Point {
  return [x, z, -y]
}

export function sample(trace: Trace, tick: number): Frame {
  const frames = trace.frames
  let lo = 0,
    hi = frames.length
  while (lo + 1 < hi) {
    const mid = (lo + hi) >>> 1
    if (frames[mid].frame <= tick) lo = mid
    else hi = mid
  }
  const current = frames[lo],
    next = frames[lo + 1]
  if (!next || tick <= current.frame || next.frame !== current.frame + 1) return current
  const end = new Map(next.objects.map((o) => [o.id, o]))
  const t = tick - current.frame
  return {
    frame: current.frame,
    objects: current.objects.map((a) => {
      const b = end.get(a.id)
      if (!b || a.template !== b.template || a.team !== b.team) return a
      const delta = b.orientation - a.orientation
      return {
        ...a,
        position: a.position.map((x, i) => x + t * (b.position[i] - x)) as Point,
        orientation: a.orientation + Math.atan2(Math.sin(delta), Math.cos(delta)) * t,
      }
    }),
  }
}
