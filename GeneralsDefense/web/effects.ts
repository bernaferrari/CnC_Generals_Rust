import { approach, traffic, type Squad } from './operation'
import type { GroundSpot } from './fieldOrders'
import type { Aim, Frame, Mission, Point, Shot } from '../../Switchback/web/types'
import type { Stage } from './stage'

interface Flash {
  shot: Shot
  age: number
  life: number
}
const ink = [
  '#ffda77',
  '#ffbd59',
  '#83eeff',
  '#fc4334',
  '#faf599',
  '#ffbd8e',
  '#ffdc68',
  '#ff7647',
  '#ff9140',
  '#72ffef',
  '#87ff96',
]

// Short-lived order feedback is drawn in the same perspective as W3D actors.
// Ground blasts, model animations and smoke stay with the engine renderer.
export class Effects {
  private readonly ctx: CanvasRenderingContext2D
  private readonly active: Flash[] = []
  private map!: Mission
  private readonly reduced = matchMedia('(prefers-reduced-motion: reduce)')
  constructor(
    private canvas: HTMLCanvasElement,
    private stage: Stage,
  ) {
    this.ctx = canvas.getContext('2d')!
  }
  reset(map: Mission) {
    this.active.length = 0
    this.map = map
  }
  resize() {
    const ratio = Math.min(2, devicePixelRatio)
    this.canvas.width = Math.round(innerWidth * ratio)
    this.canvas.height = Math.round(innerHeight * ratio)
    this.ctx.setTransform(ratio, 0, 0, ratio, 0, 0)
  }
  add(events: Shot[]) {
    for (const shot of events) {
      const life = [0.12, 0.29, 0.36, 0.19, 0.17, 0.24, 0.67, 0.8, 0.65, 0.48, 0.4, 0.36][shot[0]]
      if (life) this.active.push({ shot, life, age: 0 })
    }
  }
  private circle(p: Point, r: number, color: string, fill = false) {
    const c = this.ctx
    c.beginPath()
    for (let i = 0; i <= 40; i++) {
      const a = (i * Math.PI) / 20
      c.lineTo(...this.stage.project([p[0] + Math.cos(a) * r, p[1] + Math.sin(a) * r], 0.12))
    }
    c.closePath()
    if (fill) {
      c.fillStyle = color + '26'
      c.fill()
    }
    c.strokeStyle = color
    c.lineWidth = 2
    c.stroke()
  }
  // Wheel dust follows the simulation clock, including slowdowns and pause.
  private dust([x, y]: Point, r: number, opacity: number) {
    const c = this.ctx
    const haze = c.createRadialGradient(x, y, 0, x, y, r)
    haze.addColorStop(0, 'rgba(251,230,192,' + opacity + ')')
    haze.addColorStop(1, 'rgba(251,230,192,0)')
    c.fillStyle = haze
    c.fillRect(x - r, y - r, 2 * r, 2 * r)
  }
  private line(a: Point, b: Point, color: string, size: number) {
    const c = this.ctx
    c.beginPath()
    c.moveTo(...a)
    c.lineTo(...b)
    c.lineWidth = size
    c.strokeStyle = color
    c.stroke()
  }
  private tag(p: Point, label: string, color: string) {
    const c = this.ctx
    c.lineWidth = 3
    c.strokeStyle = '#131b1a'
    c.strokeText(label, ...p)
    c.fillStyle = color
    c.fillText(label, ...p)
  }
  orders(
    squads: Squad[],
    rally: number,
    target: Point | null,
    sites: GroundSpot[],
    spot: GroundSpot | undefined,
    radius: number,
  ) {
    const c = this.ctx
    for (const {
      screen: [x, y],
      bonus,
    } of sites) {
      c.fillStyle = '#101b1bb0'
      c.fillRect(x - 2, y - 2, 4, 4)
      c.fillStyle = bonus ? '#ffdc68' : '#70ffcd'
      c.fillRect(x - 1.25, y - 1.25, 2.5, 2.5)
    }
    if (spot) {
      const [x, y] = this.stage.project(spot.point, 2.05)
      this.tag(
        [x, y],
        (spot.bonus ? 'RIDGE  ·  ' : '') + 'RANGE ' + radius.toFixed(1),
        spot.bonus ? ink[0] : ink[9],
      )
    }
    for (const squad of squads) {
      const active = squad.source === rally
      const destination = active ? target : squad.walking ? squad.goal : null
      const [x, y] = this.stage.project(squad.position, 1.02)
      const color = active ? ink[0] : '#76f5e2'
      if (destination) {
        c.setLineDash([5, 5])
        this.line(this.stage.project(squad.position), this.stage.project(destination), color, 2)
        c.setLineDash([])
        this.circle(destination, 1.15, color, true)
      }
      if (active) this.circle(squad.position, 1.3, color)
      if (squad.guarding && !squad.walking && !squad.regroup) continue
      if (squad.regroup) {
        this.tag([x, y], Math.ceil(squad.regroup / 30) + 's', ink[0])
      } else {
        c.fillStyle = '#101e21'
        c.fillRect(x - 17, y - 5, 34, 7)
        c.fillStyle = squad.strength < 90 ? ink[8] : color
        c.fillRect(x - 15, y - 3, squad.strength / 12, 3)
        if (active) this.tag([x, y - 10], squad.source ? 'RANGERS' : 'HQ', color)
      }
    }
  }
  draw(s: Frame, aim: Aim, dt: number) {
    const c = this.ctx
    c.clearRect(0, 0, innerWidth, innerHeight)
    c.lineCap = 'round'
    c.lineJoin = 'round'
    c.textAlign = 'center'
    c.font = '700 15px "Barlow Condensed",sans-serif'
    for (const [i, t] of s.towers.entries()) {
      if (!t) continue
      const pad = this.map.pads[i]
      if (t.boost) this.circle(pad, 0.97, ink[9])
      if (t.jammed || t.boost)
        this.tag(this.stage.project(pad, 1.86), t.jammed ? 'JAM' : '×2', t.jammed ? '#ff9765' : ink[9])
      if (t.level > 1) {
        const [x, y] = this.stage.project(pad, 0.06)
        for (let j = 0; j < t.level; j++) {
          const x0 = x + (j - (t.level - 1) / 2) * 7
          c.fillStyle = '#151c1a'
          c.fillRect(x0 - 3, y + 7, 7, 6)
          c.fillStyle = ink[0]
          c.fillRect(x0 - 2, y + 8, 5, 4)
        }
      }
    }
    const size = Math.min(innerWidth / 37, innerHeight / 24)
    for (const unit of s.units) {
      if (!this.reduced.matches && unit.kind !== 8 && !unit.stun) {
        const dx = Math.cos(unit.facing),
          dz = Math.sin(unit.facing)
        const cycle = (s.ticks / 14 + unit.id * 0.37) % 1
        const d = 0.55 + cycle * (unit.slow ? 0.4 : 0.98)
        this.dust(
          this.stage.project([unit.pos[0] - dx * d, unit.pos[1] - dz * d], 0.16),
          size * (0.36 + cycle * 0.42),
          0.54 * (1 - cycle),
        )
      }
      if (unit.stun || unit.shield || unit.slow || unit.marked)
        this.circle(
          unit.pos,
          0.49,
          unit.stun ? ink[0] : unit.marked ? ink[3] : unit.slow ? ink[2] : '#779dff',
        )
    }
    for (let i = this.active.length - 1; i >= 0; i--) {
      const f = this.active[i]
      const [kind, from, to, value] = f.shot
      const a = this.stage.project(from, kind === 10 ? 0.48 : 1.04)
      const b = this.stage.project(to, 0.45)
      const u = f.age / f.life
      const color = ink[kind]
      c.globalAlpha = Math.min(1, (1 - u) * 1.65)
      if (kind === 11) {
        // Rifle casualties leave a dirt puff. Reserve explosions and
        // floating bounties for vehicles so platoon hits stay readable.
        this.dust(b, size * (0.23 + 0.39 * u), 0.82)
      } else if (kind === 6 || kind === 7) {
        this.tag(
          [b[0], b[1] - 12 - (this.reduced.matches ? 0 : 24 * u)],
          kind === 6 ? '+' + value : '−' + value,
          color,
        )
      } else if (kind === 8 || kind === 2) {
        this.circle(to, value * (this.reduced.matches ? 1 : Math.sqrt(u)), color, true)
        if (kind === 2) this.line(a, b, color, 2)
        else if (u < 0.32) this.line([b[0] - 34, b[1] - innerHeight], b, '#ffe2a0', 4)
      } else if (kind === 9) {
        this.line(a, b, color, 2)
        for (const site of [from, to]) this.circle(site, 0.75 + u * 0.65, color)
      } else if (kind === 1 || kind === 5 || kind === 0 || kind === 4) {
        const tip = (t: number): Point => [
          a[0] + t * (b[0] - a[0]),
          a[1] + t * (b[1] - a[1]) - (kind === 1 ? Math.sin(t * Math.PI) * 35 : 0),
        ]
        const progress = Math.min(1, (u + 0.14) * 1.4)
        const head = tip(progress)
        this.line(tip(Math.max(0, progress - 0.34)), head, color, kind === 0 ? 1.7 : 2.5)
        c.fillStyle = '#fff8dc'
        c.beginPath()
        c.arc(...head, kind === 1 ? 3 : 1.9, 0, Math.PI * 2)
        c.fill()
      } else {
        this.line(a, b, color, kind === 3 ? 4 : 2)
        this.line(a, b, '#fff6e0', 1.1)
      }
      if ((f.age += dt) >= f.life) this.active.splice(i, 1)
    }
    c.globalAlpha = 1

    if (s.phase === 'Plan') {
      const counts = traffic(this.map, s.wave)
      const seen = new Set<string>()
      this.map.roads.forEach((road, i) => {
        const entry = road[0]
        if (seen.has(entry.join())) return
        seen.add(entry.join())
        const lanes = this.map.roads.flatMap((path, k) => (path[0].join() === entry.join() ? [k] : []))
        const total = lanes.reduce((n, k) => n + counts[k], 0)
        if (!total) return
        const label = lanes.length > 1 ? 'CONVOY' : approach(this.map, i).toUpperCase()
        const [u, v] = this.stage.project(entry, 1.36)
        c.font = '700 14px "Barlow Condensed",sans-serif'
        const banner = label + '   × ' + total
        const half = c.measureText(banner).width / 2 + 10
        const x = Math.max(half + 5, Math.min(innerWidth - 5 - half, u)),
          y = v - 12
        c.fillStyle = '#1c2525'
        c.strokeStyle = '#ffad68'
        c.lineWidth = 1.5
        c.beginPath()
        c.roundRect(x - half, y - 12, 2 * half, 24, 5)
        c.fill()
        c.stroke()
        c.fillStyle = '#ffb46d'
        c.beginPath()
        c.moveTo(x - 5, y + 12)
        c.lineTo(x, y + 18)
        c.lineTo(x + 5, y + 12)
        c.fill()
        c.fillStyle = '#ffdda2'
        c.fillText(banner, x, y + 5)
      })
    }
    if (aim.strike) {
      const [x, y] = this.stage.project(aim.strike)
      this.circle(aim.strike, aim.radius, ink[8], true)
      this.line([x - 12, y], [x + 12, y], '#fff3c0', 2)
      this.line([x, y - 12], [x, y + 12], '#fff3c0', 2)
    }
  }
}
