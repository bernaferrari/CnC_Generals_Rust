import type { Frame, Mission, Point } from '../../Switchback/web/types'
import type { Site, Squad } from './operation'
import type { Stage } from './stage'

export interface GroundSpot {
  point: Point
  screen: Point
  bonus: number
}

// Project the survey once when the camera or layout changes. Resolve clicks
// in screen space so the pointer and the hologram agree along steep banks.
export class FieldOrders {
  open: GroundSpot[] = []
  constructor(
    private stage: Stage,
    private map: Mission,
    private sites: Site[],
    private spacing: number,
  ) {}

  survey(state: Frame) {
    const used = this.map.pads.filter((_, i) => state.towers[i])
    this.open = this.sites
      .filter(([x, z]) => used.every(([u, v]) => Math.hypot(x - u, z - v) >= this.spacing))
      .map(([x, z, bonus]) => ({ point: [x, z], screen: this.stage.project([x, z]), bonus }))
  }
  closest(cursor: Point | null) {
    if (!cursor) return
    let best: GroundSpot | undefined
    let distance = Math.max(13, Math.min(33, Math.max(innerWidth, innerHeight) / 46))
    for (const spot of this.open) {
      const d = Math.hypot(cursor[0] - spot.screen[0], cursor[1] - spot.screen[1])
      if (d < distance) {
        best = spot
        distance = d
      }
    }
    return best
  }
  squad(cursor: Point, squads: Squad[]) {
    return squads.find(({ position }) => {
      const [x, y] = this.stage.project(position, 0.72)
      return Math.hypot(x - cursor[0], y - cursor[1]) < 26
    })
  }
  road(cursor: Point | null): Point | null {
    if (!cursor) return null
    const [x, z] = this.stage.ground(...cursor)
    let distance = 2.2
    let point: Point | null = null
    for (const route of this.map.roads) {
      for (let i = 1; i < route.length; i++) {
        const [a, b] = route[i - 1]
        const dx = route[i][0] - a,
          dz = route[i][1] - b
        const t = Math.max(0, Math.min(1, ((x - a) * dx + (z - b) * dz) / (dx * dx + dz * dz)))
        const q: Point = [a + t * dx, b + t * dz]
        const d = Math.hypot(x - q[0], z - q[1])
        if (d < distance) {
          distance = d
          point = q
        }
      }
    }
    return point
  }
}
