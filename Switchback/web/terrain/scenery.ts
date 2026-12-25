import { Shapes, type Ground, type Point } from './shapes'
import type { Palette } from './palette'
import type { Surface } from './surface'

export class Scenery extends Shapes {
  constructor(
    private readonly p: Palette,
    private readonly floor: Surface,
    private readonly rnd: () => number,
  ) {
    super()
  }

  // Reuse one irregular outline across the strata, so a mesa reads as one rock.
  rock(x: number, z: number, radius: number, height: number) {
    const { p, floor, rnd } = this
    const n = radius > 0.6 ? 8 : 6
    const angle = rnd() * Math.PI
    const profile: Ground[] = Array.from({ length: n }, (_, i) => {
      const a = angle + ((i + rnd() * 0.38) * 2 * Math.PI) / n
      const r = radius * (0.8 + rnd() * 0.26)
      return [r * Math.cos(a), r * Math.sin(a) * 0.85]
    })
    const ring = (scale: number, level: number): Point[] =>
      profile.map(([dx, dz]) => [
        x + dx * scale,
        height * level * (1 + (dx / radius) * 0.055),
        z + dz * scale,
      ])
    const rock = p.rock
    const tone = 0.84 + rnd() * 0.24
    floor.shade(x, z, radius * 1.5, radius * 1.26)
    let prev = ring(1, -0.015)
    const layer = (scale: number, level: number, index: number) => {
      const next = ring(scale, level)
      this.band(prev, next, rock[index], tone)
      prev = next
    }
    if (radius > 0.7) {
      layer(0.92, 0.28, 0)
      layer(0.87, 0.42, 1)
      layer(0.75, 0.44, 2)
      layer(0.79, 0.55, 1)
      layer(0.77, 0.64, 2)
      layer(0.74, 0.81, 1)
      layer(0.76, 0.91, 2)
      layer(0.65, 1, 3)
    } else {
      layer(0.86, 0.59, 1)
      layer(0.55, 1, 2)
    }
    this.lid(prev, rock[3], tone)
    if (radius > 1.1) {
      // A wind-carved lip, broken by small loose stones on the summit.
      const lip = ring(0.53, 1.012)
      this.band(prev, lip, rock[3], tone * 1.12)
      this.lid(lip, rock[3], tone * 0.96)
      for (let i = 0; i < 3; i++) {
        const u = x + Math.cos(angle + i * 0.51) * radius * 0.31
        const v = z + Math.sin(angle + i * 0.51) * radius * 0.26
        const y = height * (1.012 + ((u - x) / radius) * 0.055)
        const r = (0.081 - 0.021 * i) * radius
        this.tube([u, y - 0.034, v], [u, y + r * 0.69, v], r, r * 0.6, rock[2], 5)
      }
    }
  }

  private bloom(x: number, y: number, z: number, r: number, color: number) {
    this.tube([x, y, z], [x, y + r * 0.8, z], r * 0.43, r, color, 6)
    this.tube([x, y + r * 0.8, z], [x, y + r * 1.2, z], r * 0.41, r * 0.31, 0xffdf56, 5)
  }

  cactus(x: number, z: number, s: number) {
    this.floor.shade(x, z, 0.57 * s, 0.33 * s)
    const cactus = 0x328365
    const stem = (a: number, b: number, height: number, r: number) => {
      const u = x + a * s,
        v = z + a * s * 0.48
      const y = (b + height) * s
      this.tube([u, b * s, v], [u, y, v], r * s, r * s * 0.94, cactus, 8)
      this.tube([u, y, v], [u, y + r * s * 0.74, v], r * s * 0.94, r * s * 0.56, 0x7aae57, 8)
      for (let i = 0; i < 3; i++) {
        const t = (i - 1) * 0.79
        const du = r * s * 0.94 * Math.sin(t)
        const dv = r * s * 0.94 * Math.cos(t)
        this.block(u + du, b * s, v + dv, 0.022, height * s, 0.022, 0x91bb59)
      }
    }
    stem(0, 0, 0.95, 0.147)
    for (const side of [1, -1]) {
      const u = x + side * s * 0.29
      const v = z + side * s * 0.14
      const y = side === 1 ? 0.34 : 0.49
      this.tube([x, y * s, z], [u, (y + 0.089) * s, v], 0.128 * s, 0.09 * s, cactus, 7)
      stem(side * 0.29, y + 0.083, 0.29, 0.094)
    }
    this.bloom(x, s * 1.01, z, s * 0.096, 0xe43e75)
    this.bloom(x + 0.29 * s, s * 0.75, z + 0.14 * s, s * 0.069, 0xff647e)
  }

  wildflowers(x: number, z: number, s: number) {
    this.floor.shade(x, z, s * 0.55, s * 0.36)
    for (let i = 0; i < 8; ++i) {
      const a = 2.4 * i
      const r = (0.18 + i * 0.021) * s
      const u = x + Math.cos(a) * r
      const v = z + Math.sin(a) * r * 0.74
      const h = (0.08 + i * 0.028) * s
      const color = this.p.leaves[1 + (i % 2)]
      this.tube([x, 0, z], [u, h, v], s * 0.061, s * 0.086, color, 5)
      this.tube([u, h, v], [u, h + s * 0.055, v], s * 0.086, s * 0.029, color, 5)
      if (i % 2) this.bloom(u, h + s * 0.032, v, s * 0.076, i % 3 === 1 ? 0xff5a7b : 0xffa92c)
    }
  }

  tuft(x: number, z: number, size: number) {
    const { rnd, p } = this
    this.floor.shade(x, z, size * 1.5, size)
    const gold = rnd() < 0.33 && p.tree === 'palm'
    for (let i = 0; i < 7; ++i) {
      const a = 2.4 * i
      const dx = Math.cos(a) * size
      const dz = Math.sin(a) * size
      const light = 0.62 + rnd() * 0.65
      const tip: Point = [x + dx * 0.83, size * light, z + dz * 0.83]
      const spine: Point = [x + dx * 0.5, size * light * 0.35, z + dz * 0.5]
      const color = gold ? 0xe6ab39 : p.leaves[1 + (i % 3)]
      this.tri([x + dz * 0.35, 0, z - dx * 0.35], spine, tip, color, 0.75)
      this.tri([x - dz * 0.35, 0, z + dx * 0.35], tip, spine, color)
    }
  }

  tree(x: number, z: number, height: number) {
    const { rnd, p, floor } = this
    const s = height / 2
    floor.shade(x, z, s * 0.71, s * 0.63)
    if (p.tree === 'spire') {
      // Dark crystal clusters on the basalt maps.
      for (let i = 0; i < 4; ++i) {
        const dx = Math.cos(i * 2.4) * 0.45 * s
        const dz = Math.sin(i * 2.4) * 0.45 * s
        const h = height * (i === 0 ? 0.87 : 0.27 + rnd() * 0.36)
        const point: Point = [x + dx, h, z + dz]
        this.tube([x + dx * 0.52, 0, z + dz * 0.52], point, 0.23 * s, 0.165 * s, p.rock[1], 5)
        this.tube(point, [point[0], h + 0.2 * s, point[2]], 0.165 * s, 0.01, p.leaves[2], 5)
      }
    } else if (p.tree === 'pine') {
      this.tube([x, 0, z], [x, height * 0.5, z], 0.105 * s, 0.075 * s, 0x754738)
      for (let i = 0; i < 4; i++) {
        const y = height * (0.17 + 0.15 * i)
        const r = (0.62 - 0.077 * i) * s
        this.tube([x, y, z], [x, y + height * 0.38, z], r, 0.015, p.leaves[i], 9)
      }
    } else {
      const lean = (rnd() - 0.5) * 0.41 * s
      const crown: Point = [x + lean, height * 0.8, z]
      const bend: Point = [x + lean * 0.32, height * 0.48, z]
      this.tube([x, 0, z], bend, 0.12 * s, 0.079 * s, 0x804627)
      this.tube(bend, crown, 0.086 * s, 0.066 * s, 0xbd7541)
      const cool = Math.cos(x * 17.3 + z) > 0.42
      for (let i = 0; i < 11; i++) {
        const angle = i * 2.4 + x
        const length = (0.73 + rnd() * 0.24 - i * 0.018) * s
        const dx = Math.cos(angle) * length
        const dz = Math.sin(angle) * length
        const leaf = (along: number, up: number, side = 0): Point => [
          crown[0] + dx * along - dz * side,
          crown[1] + s * up,
          z + dz * along + dx * side,
        ]
        const rise = -0.22 + i * 0.061
        const mid = leaf(0.49, rise)
        const end = leaf(1, rise * 1.75 - 0.2)
        const tone = (cool ? [0x134844, 0x157456, 0x38a65a, 0x92c955] : p.leaves)[Math.floor(i / 3)]
        for (const side of [-1, 1]) {
          const edge = leaf(0.51, rise - 0.12, side * 0.24)
          const tip = leaf(0.81, rise * 1.38 - 0.184, side * 0.15)
          const split = leaf(0.59, rise - 0.068, side * 0.08)
          this.tri(crown, mid, edge, tone, side === 1 ? 0.98 : 0.83)
          this.tri(edge, mid, split, tone)
          this.tri(split, mid, end, tone, 1.06)
          this.tri(split, end, tip, tone, side === 1 ? 1.24 : 0.85)
        }
      }
    }
  }

  // A little pump house with a ribbed awning, freight and a raised cistern.
  house(x: number, z: number) {
    const white = 0xffcf96
    const roof = 0xb97347
    const trim = 0xe3a76c
    const shade = x > 16 ? 0xc7662e : 0x397763
    this.block(x, 0, z, 1.57, 0.88, 1.26, white)
    this.block(x, 0.87, z, 1.68, 0.1, 1.37, trim)
    this.block(x, 0.968, z, 1.56, 0.024, 1.24, roof)
    for (const side of [-1, 1]) {
      this.block(x + side * 0.758, 0.98, z, 0.058, 0.104, 1.26, trim)
      this.block(x, 0.98, z + side * 0.608, 1.56, 0.102, 0.058, trim)
    }
    this.block(x + 0.31, 0, z + 0.643, 0.37, 0.61, 0.04, 0x754a38)
    this.block(x - 0.34, 0.27, z + 0.643, 0.38, 0.31, 0.04, 0x4a4340)
    for (let i = 0; i < 7; ++i) {
      const stripe = i % 2 ? shade : 0xffe2a9
      this.block(x - 0.6 + i * 0.2, 0.66, z + 0.84, 0.2, 0.07, 0.5, stripe)
      this.block(x - 0.6 + i * 0.2, 0.57, z + 1.08, 0.2, 0.112, 0.038, stripe)
    }
    for (const sign of [-1, 1]) {
      this.block(x + sign * 0.645, 0, z + 1.04, 0.049, 0.68, 0.049, 0x7b4730)
      this.block(x + sign * 0.806, 0.31, z, 0.048, 0.28, 0.47, 0x684944)
    }
    this.tube([x - 0.36, 0.97, z - 0.15], [x - 0.36, 1.36, z - 0.15], 0.265, 0.258, 0x716959, 10)
    this.tube([x - 0.36, 1.35, z - 0.15], [x - 0.36, 1.4, z - 0.15], 0.27, 0.27, 0xaea493, 10)
    this.tube([x - 0.36, 1.4, z - 0.15], [x - 0.36, 1.43, z - 0.15], 0.126, 0.126, 0x706758)
    this.tube([x - 0.36, 1.09, z - 0.15], [x - 0.36, 1.13, z - 0.15], 0.267, 0.267, 0xa7967f, 10)
    // Sun collector and feed pipe.
    this.block(x + 0.31, 0.98, z - 0.08, 0.58, 0.119, 0.71, 0xb8b3a3)
    for (const side of [-1, 1]) {
      for (let k = 0; k < 3; k++) {
        this.block(x + 0.31 + side * 0.132, 1.096, z - 0.29 + k * 0.21, 0.236, 0.018, 0.187, 0x3e596b)
      }
    }
    this.block(x - 0.36, 1, z + 0.32, 0.048, 0.047, 0.49, white)
    this.block(x - 0.187, 1, z + 0.46, 0.37, 0.048, 0.048, white)
    this.block(x - 0.009, 1, z + 0.27, 0.049, 0.049, 0.4, white)
    this.block(x + 1, 0, z + 0.42, 0.4, 0.41, 0.4, 0x94603e, 0.1)
    this.block(x + 1.04, 0, z - 0.15, 0.45, 0.4, 0.44, 0xc48648, -0.06)
    this.block(x + 1, 0.41, z + 0.4, 0.37, 0.27, 0.4, 0xc78a51, -0.02)
    for (const s of [-1, 1]) {
      this.block(x + 1 + s * 0.118, 0.68, z + 0.4, 0.04, 0.026, 0.4, 0x835438)
    }
  }

  dock(x: number, z: number, side: number) {
    for (let i = 0; i < 12; ++i) {
      this.block(x, 0.085, z + side * i * 0.15, 0.87, 0.07, 0.14, i % 2 ? 0xb3784d : 0xbb8653)
    }
    for (let i = 0; i <= 2; ++i) {
      const a = z + side * i * 0.785
      for (const sign of [-1, 1]) {
        this.tube([x + sign * 0.41, 0, a], [x + sign * 0.41, 0.27, a], 0.07, 0.07, 0x71452c)
      }
    }
  }
}
