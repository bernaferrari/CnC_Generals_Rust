import type { Ground, Point, Shapes } from './shapes'

// Locations vary by mission. The skyline and the work being done on shore
// distinguish each region even on a small screen.
export function launch(s: Shapes, x: number, z: number, arctic: boolean) {
  const outline: Ground[] = [
    [-0.33, -0.5],
    [0, -0.92],
    [0.33, -0.5],
    [0.33, 0.71],
    [-0.33, 0.71],
  ]
  const hull = (height: number, scale: number): Point[] =>
    outline.map(([a, b]) => [x + a * scale, height, z + b * scale])
  const paint = arctic ? 0xea7925 : 0x245662
  s.band(hull(0.01, 0.88), hull(0.21, 1), paint)
  s.band(hull(0.21, 1), hull(0.26, 1.04), 0xfff1c4)
  s.lid(hull(0.26, 1.04), 0xca8c57)
  s.block(x, 0.26, z - 0.16, 0.51, 0.17, 0.52, 0xffeac8)
  s.block(x, 0.43, z - 0.16, 0.47, 0.18, 0.45, 0x354855)
  s.block(x, 0.61, z - 0.16, 0.55, 0.061, 0.54, arctic ? 0xfcefde : 0xffb349)
  s.block(x, 0.66, z - 0.2, 0.038, 0.33, 0.04, 0x363136)
  s.block(x, 0.23, z + 0.73, 0.23, 0.17, 0.18, 0x463b34)
  for (const side of [-1, 1]) s.block(x + side * 0.205, 0.26, z + 0.4, 0.123, 0.082, 0.46, 0x995f3a)
}

export function mill(s: Shapes, x: number, z: number, snow: boolean) {
  s.block(x, 0, z, 1.72, 0.76, 1.08, 0x945233)
  const roof = snow ? 0xeffcff : 0xb74f30
  for (const side of [-1, 1]) {
    const edge = x + side * 1.01
    s.tri([edge, 0.7, z - 0.64], [edge, 0.7, z + 0.64], [edge, 1.3, z], 0x75402a)
    s.quad(
      [x - 1.01, 1.3, z],
      [x + 1.01, 1.3, z],
      [x + 1.01, 0.7, z + side * 0.64],
      [x - 1.01, 0.7, z + side * 0.64],
      roof,
    )
    s.block(x + side * 0.53, 0.2, z + 0.546, 0.35, 0.31, 0.035, 0xffc056)
    s.block(x + side * 0.53, 0.2, z + 0.57, 0.045, 0.31, 0.036, 0x61371e)
  }
  s.block(x, 1.26, z, 2.04, 0.074, 0.086, snow ? 0xffffff : 0x663632)
  s.block(x + 0.51, 0.79, z - 0.28, 0.26, 0.63, 0.26, 0x625f52)
  s.block(x + 0.51, 1.41, z - 0.28, 0.32, 0.096, 0.32, 0x434039)
  s.block(x, 0, z + 0.544, 0.38, 0.59, 0.067, 0x582d20)
  for (let i = 0; i < 3; ++i) {
    const v = z + 0.77 + (i % 2) * 0.22
    const y = i === 2 ? 0.296 : 0.11
    const end = (u: number): Point[] =>
      Array.from({ length: 7 }, (_, j) => [
        x + u,
        y + 0.11 * Math.cos((j * Math.PI * 2) / 7),
        v + 0.11 * Math.sin((j * Math.PI * 2) / 7),
      ])
    s.band(end(-0.86), end(0.087), 0x875637)
    s.lid(end(0.087), 0xe0a96b)
    s.lid(end(-0.86), 0xe0a96b)
  }
}

export function beacon(s: Shapes, x: number, z: number) {
  const stripe = (lo: number, hi: number, bottom: number, top: number, color: number) =>
    s.tube([x, lo, z], [x, hi, z], bottom, top, color, 10)
  stripe(0, 0.28, 0.88, 0.63, 0x576377)
  stripe(0.28, 0.82, 0.56, 0.47, 0xfff5d3)
  stripe(0.82, 1.22, 0.47, 0.405, 0xcc6a3c)
  stripe(1.22, 1.65, 0.405, 0.33, 0xfff5d3)
  stripe(1.65, 1.77, 0.57, 0.57, 0x424857)
  stripe(1.77, 2.1, 0.319, 0.319, 0xffd34e)
  stripe(2.1, 2.43, 0.41, 0.086, 0xad4628)
  s.block(x, 0.28, z + 0.49, 0.21, 0.38, 0.141, 0x563c32)
  for (const side of [-1, 1]) {
    s.block(x + side * 0.245, 1.77, z + 0.203, 0.048, 0.33, 0.048, 0x333943)
    s.block(x + side * 0.245, 1.77, z - 0.203, 0.048, 0.33, 0.048, 0x333943)
  }
}

export function works(s: Shapes, x: number, z: number, signal: boolean) {
  const steel = 0x514855
  const paint = signal ? 0x7b5575 : 0x994d38
  s.block(x, 0, z, 1.78, 0.71, 1.36, paint)
  s.block(x, 0.71, z, 1.83, 0.087, 1.43, steel)
  for (let i = 0; i < 8; ++i) {
    s.block(x - 0.7 + i * 0.2, 0.28, z + 0.685, 0.116, 0.269, 0.028, signal ? 0xffd693 : 0xff8e24)
  }
  s.block(x, 0.79, z + 0.408, 1.58, 0.11, 0.33, 0x817178)
  for (let i = 0; i < 10; ++i) {
    s.block(x - 0.661 + i * 0.146, 0.899, z + 0.41, 0.071, 0.036, 0.274, 0x3b3340)
  }
  for (const sign of [-1, 1]) {
    const u = x + sign * 0.44,
      v = z - 0.265
    const h = sign > 0 ? 1.73 : 2.3
    if (signal) {
      s.tube([u, 0.79, v], [u, h, v], 0.073, 0.036, 0xbdacb8)
      for (let i = 0; i < 3; ++i) {
        s.block(u, h - 0.45 + 0.14 * i, v, 0.53 - i * 0.088, 0.047, 0.047, 0xdad5cc)
      }
      s.block(u, h, v, 0.098, 0.104, 0.098, 0xffb954)
    } else {
      s.tube([u, 0.79, v], [u, h, v], 0.265, 0.153, 0x796365)
      for (const y of [h - 0.44, h - 0.22]) {
        s.tube([u, y, v], [u, y + 0.089, v], 0.22, 0.21, 0xf5ac68)
      }
      s.tube([u, h, v], [u, h + 0.066, v], 0.19, 0.19, 0x392f42)
    }
  }
}
