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
      const life = [0.12, 0.29, 0.36, 0.19, 0.17, 0.24, 0.67, 0.8, 0.65, 0.48, 0.4][shot[0]]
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
    for (const unit of s.units) {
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
      if (kind === 6 || kind === 7) {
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
    if (aim.strike) {
      const [x, y] = this.stage.project(aim.strike)
      this.circle(aim.strike, aim.radius, ink[8], true)
      this.line([x - 12, y], [x + 12, y], '#fff3c0', 2)
      this.line([x, y - 12], [x, y + 12], '#fff3c0', 2)
    }
  }
}
