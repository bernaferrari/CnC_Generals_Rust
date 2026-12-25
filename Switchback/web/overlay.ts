import type { Aim, Frame, Mission, Point, Shot } from './types'

const colors = [
  '#fff4a1',
  '#ff9647',
  '#74faff',
  '#ff7056',
  '#b7a3ff',
  '#fff8d4',
  '#ff8c42',
  '#ff503b',
  '#ffbc46',
  '#61ffe8',
  '#8bff8a',
]
const durations = [0.12, 0.38, 0.33, 0.24, 0.23, 0.32, 0.72, 0.82, 0.9, 0.45, 0.25]
const tau = Math.PI * 2
type Project = (p: Point, y?: number) => Point
interface Effect {
  shot: Shot
  age: number
  seed: number
}
interface Dust {
  pos: Point
  born: number
  size: number
}
export class Overlay {
  private c: CanvasRenderingContext2D
  private map!: Mission
  private effects: Effect[] = []
  private paths: { a: Point; b: Point; start: number; length: number }[][] = []
  private time = 0
  private dust: Dust[] = []
  private lastDust = 0
  constructor(
    private canvas: HTMLCanvasElement,
    private project: Project,
    private reduce: MediaQueryList,
  ) {
    this.c = canvas.getContext('2d')!
  }
  resize(w: number, h: number, ratio: number) {
    this.canvas.width = w * ratio
    this.canvas.height = h * ratio
    this.c.setTransform(ratio, 0, 0, ratio, 0, 0)
  }
  reset(map: Mission) {
    this.effects = []
    this.dust = []
    this.map = map
    this.paths = map.roads.map((road) => {
      let start = 0
      return road.slice(1).map((b, i) => {
        const a = road[i],
          length = Math.hypot(b[0] - a[0], b[1] - a[1])
        const part = { a, b, start, length }
        start += length
        return part
      })
    })
  }
  add(events: Shot[]) {
    for (const shot of events) {
      this.effects.push({ shot, age: 0, seed: Math.random() * tau })
    }
  }
  landing(center: Point, delay: number) {
    for (let i = 0; i < 10; i++) {
      const a = (i * tau) / 10
      this.dust.push({
        pos: [center[0] + Math.cos(a) * 0.73, center[1] + Math.sin(a) * 0.73],
        born: this.time + delay,
        size: 0.3,
      })
    }
  }
  private trails(frame: Frame, scale: number) {
    const c = this.c
    if (this.reduce.matches) {
      this.dust.length = 0
      return
    }
    if (this.time - this.lastDust > 0.105) {
      this.lastDust = this.time
      for (const u of frame.units) {
        if (u.kind === 5 || u.stun || this.dust.length >= 128) continue
        const [x, z] = u.pos
        const length = u.kind === 7 ? 1.1 : 0.53
        const dx = Math.cos(u.facing),
          dz = Math.sin(u.facing)
        const spread = (Math.random() - 0.5) * 0.48
        this.dust.push({
          pos: [x - dx * length - dz * spread, z - dz * length + dx * spread],
          born: this.time,
          size: u.kind === 7 ? 0.37 : 0.22,
        })
      }
    }
    c.save()
    c.fillStyle = ['#ffe6b7', '#ffe1a6', '#ffecc3', '#f4fcff', '#d39579', '#f9bfd5'][this.map.biome]
    this.dust = this.dust.filter(({ pos, born, size }) => {
      const t = (this.time - born) / 0.46
      if (t < 0) return true
      if (t >= 1) return false
      const [x, y] = this.project(pos, 0.08 + 0.39 * t)
      const r = scale * size * (0.44 + t)
      c.globalAlpha = 0.39 * (1 - t)
      c.beginPath()
      c.ellipse(x, y, r, r * 0.69, 0, 0, tau)
      c.fill()
      return true
    })
    c.restore()
  }
  private routes(wave: number, scale: number) {
    const c = this.c
    const used = new Set(this.map.waves[wave]?.spawns.map((s) => s.lane))
    for (const [lane, path] of this.paths.entries()) {
      if (!used.has(lane)) continue
      c.lineJoin = 'round'
      c.lineCap = 'round'
      const last = path.at(-1)!
      for (
        let d = 1.4 + (this.reduce.matches ? 0 : (this.time * 1.65) % 3.5);
        d < last.start + last.length - 2;
        d += 3.5
      ) {
        const s = path.find((p) => d < p.start + p.length)!
        const a = this.project(s.a),
          b = this.project(s.b)
        const t = (d - s.start) / s.length
        c.save()
        c.translate(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
        c.rotate(Math.atan2(b[1] - a[1], b[0] - a[0]))
        c.scale(scale, scale)
        for (const dx of [-0.075, 0.13]) {
          c.beginPath()
          c.moveTo(dx - 0.08, -0.125)
          c.lineTo(dx + 0.04, 0)
          c.lineTo(dx - 0.08, 0.125)
          c.lineWidth = 0.096
          c.strokeStyle = 'rgba(167,67,28,.68)'
          c.stroke()
        }
        c.restore()
      }
    }
  }
  draw(frame: Frame, aim: Aim, s: number, dt: number) {
    const c = this.c
    this.time += dt
    c.clearRect(0, 0, innerWidth, innerHeight)
    this.trails(frame, s)
    const circle = ([x, y]: Point, r: number, color: string, alpha = 0, line = 2) => {
      c.beginPath()
      c.ellipse(x, y, Math.max(0, r), Math.max(0, r * 0.824), 0, 0, tau)
      c.strokeStyle = color
      c.lineWidth = line
      c.stroke()
      if (alpha) {
        c.save()
        c.globalAlpha *= alpha
        c.fillStyle = color
        c.fill()
        c.restore()
      }
    }
    if (frame.phase === 'Plan') this.routes(frame.wave, s)
    if (aim.pad >= 0) {
      const p = this.project(this.map.pads[aim.pad], 0.18)
      if (aim.radius) {
        c.setLineDash([7, 4])
        circle(p, aim.radius * s, '#efffff', 0.11)
        c.setLineDash([])
      }
      circle(p, s * 0.96, '#78ffee', 0.12, 3)
    }
    if (aim.swap >= 0) {
      const a = this.project(this.map.pads[aim.swap], 0.18)
      circle(a, s, '#ffe363', 0.1, 3)
      if (aim.pad >= 0 && aim.pad !== aim.swap) {
        const b = this.project(this.map.pads[aim.pad], 0.18)
        c.save()
        c.beginPath()
        c.moveTo(...a)
        c.quadraticCurveTo((a[0] + b[0]) / 2, (a[1] + b[1]) / 2 - s * 2, ...b)
        c.strokeStyle = '#523710bb'
        c.lineWidth = 4
        c.stroke()
        c.strokeStyle = '#ffed99'
        c.lineWidth = 2
        c.setLineDash([7, 5])
        c.lineDashOffset = this.reduce.matches ? 0 : -this.time * 24
        c.stroke()
        c.restore()
      }
    }
    if (aim.strike) {
      const a = this.project(aim.strike)
      circle(a, s * aim.radius, '#ff493a', 0.16, 3)
      circle(a, 12, '#fff')
    }
    frame.towers.forEach((t, i) => {
      if (!t) return
      const p = this.project(this.map.pads[i], 0.1)
      if (t.jammed || t.boost > 0) {
        circle(p, s * 0.95, t.jammed ? '#ff6363' : '#65fffa', 0.12, 3)
        if (!t.jammed && !this.reduce.matches)
          circle(p, (1 + ((this.time * 2) % 1) * 0.35) * s, '#fff8', 0, 1)
      }
      const [x, y] = p
      for (let j = 0; j < t.level; j++) {
        const a = x + (j - (t.level - 1) / 2) * 8
        c.fillStyle = '#182029'
        c.fillRect(a - 4, y + s * 0.53, 8, 7)
        c.fillStyle = t.level === 3 ? '#ffd661' : '#7bfff2'
        c.fillRect(a - 3, y + s * 0.53 + 1, 6, 4)
      }
    })
    for (const u of frame.units) {
      const boss = u.kind === 7
      const [x, y] = this.project(u.pos, boss ? 2.35 : u.kind === 5 ? 2.1 : 1.32)
      if (u.shield || u.slow || u.stun || u.marked) {
        circle(
          this.project(u.pos, 0.1),
          s * (boss ? 1 : 0.68),
          u.stun ? '#fff783' : u.marked ? '#f6b5ff' : u.slow ? '#96faff' : '#5896ff',
          0.25,
        )
      }
      const w = Math.max(17, s * (boss ? 2 : 1) * 0.68)
      c.fillStyle = '#18202b'
      c.fillRect(x - w / 2 - 1, y - 1, w + 2, boss ? 8 : 5)
      c.fillStyle = u.shield ? '#74caff' : boss ? '#ffbd45' : '#ff664b'
      c.fillRect(x - w / 2, y, (w * u.hp) / u.max, boss ? 6 : 3)
    }
    c.lineCap = 'round'
    this.effects = this.effects.filter((fx) => {
      const [k, a, b, value] = fx.shot
      const t = fx.age / durations[k]
      fx.age += dt
      if (t >= 1) return false
      c.save()
      const [x, y] = this.project(a, k === 8 ? 10 : k === 10 ? 0.45 : 1.25)
      const [u, v] = this.project(b, k === 9 ? 0.95 : 0.45)
      const color = colors[k]
      c.globalAlpha = 1 - t
      if (k <= 5 || k >= 8) {
        c.beginPath()
        c.moveTo(x, y)
        if (k === 4) {
          for (let i = 1; i < 9; i++)
            c.lineTo(
              x + ((u - x) * i) / 9 + Math.sin(i * 5 + fx.seed) * 6,
              y + ((v - y) * i) / 9 + Math.cos(i * 4 + fx.seed) * 6,
            )
        }
        if (k === 1 || k === 5 || k === 9) c.quadraticCurveTo((x + u) / 2, (v + y) / 2 - s * 2, u, v)
        else c.lineTo(u, v)
        c.strokeStyle = color
        c.lineWidth = k === 8 ? 10 : k === 0 ? 2 : 4
        c.stroke()
        c.strokeStyle = '#fff'
        c.lineWidth = k === 8 ? 5 : 1.3
        c.stroke()
      }
      if (k === 6 || k === 7 || k === 8 || (k <= 5 && value)) {
        const r = (value > 0 && k !== 6 && k !== 7 ? value : 0.84) * s
        circle([u, v], r * (0.24 + 0.76 * Math.sqrt(t)), color, 0.27, 3 * (1 - t))
        if (k !== 2 && !this.reduce.matches)
          for (let i = 0; i < 11; i++) {
            const angle = i * 2.4 + fx.seed,
              length = r * (0.26 + t * (i % 4) * 0.35)
            const px = u + Math.cos(angle) * length,
              py = v + Math.sin(angle) * length - t * 15
            c.fillStyle = i % 2 ? '#ffdf86' : t > 0.4 ? '#624a40' : color
            c.beginPath()
            c.arc(px, py, s * (0.04 + (i % 4) * 0.035) * (1 - t * 0.7), 0, tau)
            c.fill()
          }
        if (k === 6 || k === 7) {
          c.font = 'bold 16px "Barlow Condensed", sans-serif'
          c.lineWidth = 3
          c.fillStyle = k === 6 ? '#ffdc70' : '#ff7662'
          c.strokeStyle = '#1a212a'
          c.textAlign = 'center'
          const label = (k === 6 ? '+' : '−') + value
          const labelY = v - 14 - (this.reduce.matches ? 0 : t * 34)
          c.strokeText(label, u, labelY)
          c.fillText(label, u, labelY)
        }
      }
      c.restore()
      return true
    })
  }
}
