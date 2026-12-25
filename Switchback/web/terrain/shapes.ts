import * as THREE from 'three'

export type Point = [number, number, number]
export type Ground = [number, number]

// Static scenery shares one set of buffers. Split vertices at every edge for
// flat normals and let each triangle carry its own tint.
export class Shapes {
  private readonly positions: number[] = []
  private readonly colors: number[] = []
  private readonly tint = new THREE.Color()

  tri(a: Point, b: Point, c: Point, color: number, light = 1) {
    this.positions.push(...a, ...b, ...c)
    this.tint.setHex(color).multiplyScalar(light)
    const { r, g, b: blue } = this.tint
    this.colors.push(r, g, blue, r, g, blue, r, g, blue)
  }

  quad(a: Point, b: Point, c: Point, d: Point, color: number, light = 1) {
    this.tri(a, b, c, color, light)
    this.tri(c, d, a, color, light)
  }

  band(base: Point[], top: Point[], color: number, light = 1) {
    for (let i = 0; i < base.length; ++i) {
      const j = (i + 1) % base.length
      this.quad(base[i], top[i], top[j], base[j], color, light)
    }
  }

  lid(top: Point[], color: number, light = 1) {
    for (let i = 2; i < top.length; ++i) {
      this.tri(top[0], top[i], top[i - 1], color, light)
    }
  }

  block(x: number, y: number, z: number, w: number, h: number, d: number, color: number, angle = 0) {
    const c = Math.cos(angle)
    const s = Math.sin(angle)
    const corners: Ground[] = [
      [-1, -1],
      [1, -1],
      [1, 1],
      [-1, 1],
    ]
    const base: Point[] = corners.map(([u, v]) => [
      x + (w * u * c - d * v * s) / 2,
      y,
      z + (w * u * s + d * v * c) / 2,
    ])
    const roof: Point[] = base.map(([a, b, c]) => [a, b + h, c])
    this.band(base, roof, color)
    this.lid(roof, color)
  }

  // A stack of horizontal polygons centered on a (possibly leaning) axis.
  tube(a: Point, b: Point, bottom: number, top: number, color: number, n = 7) {
    const ring = ([x, y, z]: Point, r: number): Point[] =>
      Array.from({ length: n }, (_, i) => {
        const t = (i * Math.PI * 2) / n
        return [x + Math.cos(t) * r, y, z + Math.sin(t) * r]
      })
    const roof = ring(b, top)
    this.band(ring(a, bottom), roof, color)
    this.lid(roof, color)
  }

  mesh() {
    const g = new THREE.BufferGeometry()
    g.setAttribute('position', new THREE.Float32BufferAttribute(this.positions, 3))
    g.setAttribute('color', new THREE.Float32BufferAttribute(this.colors, 3))
    g.computeVertexNormals()
    const m = new THREE.Mesh(
      g,
      new THREE.MeshLambertMaterial({ vertexColors: true, side: THREE.DoubleSide }),
    )
    m.castShadow = m.receiveShadow = true
    return m
  }
}
