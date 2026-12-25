// All dimensions use world units. Each rigid part is one flat-shaded mesh.
import * as THREE from 'three'

export type Point = [number, number, number]
export const sides = [-1, 1] as const
export const ink = 0x152539,
  metal = 0x35506a,
  steel = 0x77929b,
  glass = 0x163d55
export const white = 0xfff5d8,
  cyan = 0x04b8bb,
  ice = 0x93ffff,
  teal = 0x077881,
  gold = 0xffb724
export const rubber = 0x221f2b,
  iron = 0x4b4151,
  red = 0xe3362c,
  scarlet = 0xff6042,
  rust = 0x92283b
const material = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.75 })

// Templates contain only geometry and local pivots. The caller animates a clone.
const templates = new Map<string, THREE.Group>()
export function model(key: string, make: (group: THREE.Group) => void) {
  let template = templates.get(key)
  if (!template) {
    template = new THREE.Group()
    make(template)
    templates.set(key, template)
  }
  return template.clone()
}

export class Part {
  private positions: number[] = []
  private colors: number[] = []
  private tint = new THREE.Color()

  mount(group: THREE.Group, name: string, x = 0, y = 0, z = 0) {
    const geometry = new THREE.BufferGeometry()
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(this.positions, 3))
    geometry.setAttribute('color', new THREE.Float32BufferAttribute(this.colors, 3))
    geometry.computeVertexNormals()
    const mesh = new THREE.Mesh(geometry, material)
    mesh.name = name
    mesh.castShadow = mesh.receiveShadow = true
    mesh.position.set(x, y, z)
    group.add(mesh)
  }

  private triangle(a: Point, b: Point, c: Point, color: number) {
    this.positions.push(...a, ...b, ...c)
    const { r, g, b: blue } = this.tint.setHex(color)
    this.colors.push(r, g, blue, r, g, blue, r, g, blue)
  }

  private hull(bottom: Point[], top: Point[], color: number, cap: number) {
    for (let i = 0; i < bottom.length; i++) {
      const j = (i + 1) % bottom.length
      this.triangle(bottom[i], top[i], top[j], color)
      this.triangle(bottom[i], top[j], bottom[j], color)
      if (i > 0 && j > 0) {
        this.triangle(bottom[0], bottom[i], bottom[j], color)
        this.triangle(top[0], top[j], top[i], cap)
      }
    }
  }

  // A chamfered armour plate. Pitch lifts its forward (+x) end.
  box(
    x: number,
    y: number,
    z: number,
    width: number,
    height: number,
    depth: number,
    color: number,
    chamfer = 0,
    yaw = 0,
    pitch = 0,
  ) {
    const w = width / 2,
      d = depth / 2,
      k = Math.min(chamfer, w * 0.8, d * 0.8)
    const corners =
      k > 0
        ? [
            [-w + k, -d],
            [w - k, -d],
            [w, -d + k],
            [w, d - k],
            [w - k, d],
            [-w + k, d],
            [-w, d - k],
            [-w, -d + k],
          ]
        : [
            [-w, -d],
            [w, -d],
            [w, d],
            [-w, d],
          ]
    const ring = (h: number): Point[] =>
      corners.map(([u, v]) => {
        const a = u * Math.cos(pitch) - h * Math.sin(pitch)
        return [
          x + a * Math.cos(yaw) + v * Math.sin(yaw),
          y + h * Math.cos(pitch) + u * Math.sin(pitch),
          z - a * Math.sin(yaw) + v * Math.cos(yaw),
        ]
      })
    this.hull(ring(-height / 2), ring(height / 2), color, color)
  }

  tube(
    start: Point,
    end: Point,
    radius: number,
    color: number,
    tipRadius = radius,
    cap = color,
    facets = 8,
  ) {
    const axis = new THREE.Vector3()
      .subVectors(new THREE.Vector3(...end), new THREE.Vector3(...start))
      .normalize()
    const u = new THREE.Vector3(1, 0, 0)
    if (Math.abs(axis.x) > 0.9) u.set(0, 1, 0)
    const v = new THREE.Vector3().crossVectors(u, axis).normalize()
    u.crossVectors(axis, v)
    const ring = (center: Point, r: number): Point[] =>
      Array.from({ length: facets }, (_, i) => {
        const a = (Math.PI * 2 * (i + 0.5)) / facets
        return new THREE.Vector3(...center)
          .addScaledVector(u, r * Math.cos(a))
          .addScaledVector(v, r * Math.sin(a))
          .toArray()
      })
    this.hull(ring(start, radius), ring(end, tipRadius), color, cap)
  }

  drum(
    x: number,
    y: number,
    z: number,
    radius: number,
    height: number,
    color: number,
    top = radius,
    cap = color,
    facets = 10,
  ) {
    this.tube([x, y, z], [x, y + height, z], radius, color, top, cap, facets)
  }

  // Bowl, rim, feed horn and supporting struts all pivot as one radar.
  dish(radius: number, paint: number, accent: number) {
    const scale = (u: number, v: number, w: number): Point => [
      radius * (0.8 * u + 0.6 * v),
      radius * (0.6 * u - 0.8 * v),
      radius * w,
    ]
    this.tube(scale(-0.4, 0, 0), scale(0, 0, 0), radius * 0.31, metal, radius, paint, 14)
    this.tube(scale(0, 0, 0), scale(0.065, 0, 0), radius, accent, radius, paint, 14)
    this.tube(scale(0.061, 0, 0), scale(0.09, 0, 0), radius * 0.34, steel)
    for (const sign of sides) {
      this.tube(scale(0, 0.12, sign * 0.87), scale(0.8, 0, 0), radius * 0.043, ink)
    }
    this.tube(scale(0.67, 0, 0), scale(0.93, 0, 0), radius * 0.16, accent, radius * 0.13, white)
  }
}
