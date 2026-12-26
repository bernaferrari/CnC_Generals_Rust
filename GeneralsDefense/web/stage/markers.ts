import * as T from 'three'
import { traffic } from '../operation'
import type { InstancedW3DHandle, W3DModelCache } from '../../../GeneralsThree/src/assets/W3DModelCache'
import type { Aim, Frame, Mission, Point } from '../../../Switchback/web/types'

export const defenses = [
  'NBGattling',
  'ABFIREBASE',
  'ABPatriotSW',
  'ABLaserTrt',
  'UBStingerS',
  'ABPatriot',
]
// The GLA emplacements have a wide fence around them, while the USA and
// Chinese weapons are modeled just up to the turret housing.
export const towerScales = [1.86, 0.81, 1.69, 1.72, 0.71, 1.91]
type Locate = (point: Point, height?: number) => T.Vector3

function ring(inner: number, outer: number, color: number) {
  return new T.Mesh(
    new T.RingGeometry(inner, outer, 48).rotateX(-Math.PI / 2),
    new T.MeshBasicMaterial({ color, depthWrite: false, transparent: true }),
  )
}

// Re-sample the ground only on target changes. The extra radial subdivisions
// keep the tinted disk close to the terrain even on sloped approaches.
function coverageRing() {
  const g = new T.RingGeometry(0.962, 1, 128)
  const fill = new T.Mesh(
    new T.RingGeometry(0, 1, 128, 16),
    new T.MeshBasicMaterial({ color: 0x44e9e4, transparent: true, opacity: 0.115, depthWrite: false }),
  )
  const arc = new T.Mesh(
    g,
    new T.MeshBasicMaterial({ color: 0xa9ffed, transparent: true, opacity: 0.9, depthWrite: false }),
  )
  const group = new T.Group()
  group.add(fill, arc)
  group.visible = false
  let key = ''
  function set(point: Point | undefined, radius: number, locate: Locate) {
    group.visible = !!point && radius > 0
    if (!point || !group.visible) {
      key = ''
      return
    }
    if (key === `${point}/${radius}`) return
    key = `${point}/${radius}`
    for (const obj of [arc, fill]) {
      const pos = obj.geometry.getAttribute('position')
      for (let i = 0; i < pos.count; i++) {
        const angle = ((i % 129) * Math.PI) / 64
        const r = obj === fill ? (Math.floor(i / 129) * radius) / 16 : i < 129 ? radius - 0.064 : radius
        const v = locate([point[0] + Math.cos(angle) * r, point[1] - Math.sin(angle) * r], 0.065)
        pos.setXYZ(i, v.x, v.y, v.z)
      }
      pos.needsUpdate = true
      obj.geometry.computeBoundingSphere()
    }
  }
  return { group, set }
}

function chevrons() {
  const geometry = new T.BufferGeometry()
  geometry.setAttribute(
    'position',
    new T.Float32BufferAttribute(
      [
        -0.3, 0, -0.32, -0.03, 0, 0, 0.18, 0, 0, -0.3, 0, -0.32, 0.18, 0, 0, -0.09, 0, -0.32, -0.3, 0,
        0.32, 0.18, 0, 0, -0.03, 0, 0, -0.3, 0, 0.32, -0.09, 0, 0.32, 0.18, 0, 0,
      ],
      3,
    ),
  )
  return new T.Mesh(
    geometry,
    new T.MeshBasicMaterial({
      color: 0xffeca0,
      depthWrite: false,
      transparent: true,
      side: T.DoubleSide,
    }),
  )
}

// A blue pennant at each end of the defended gate. Its pole stays rooted on
// the height field, even when the last section of the road is on a slope.
function standard() {
  const root = new T.Group()
  const pole = new T.Mesh(
    new T.CylinderGeometry(0.026, 0.043, 2.24, 8),
    new T.MeshStandardMaterial({ color: 0x738392, metalness: 0.42 }),
  )
  pole.position.y = 1.12
  pole.castShadow = true
  const flag = new T.PlaneGeometry(1.02, 0.64, 10, 4)
  const c = document.createElement('canvas')
  c.width = 128
  c.height = 80
  const ctx = c.getContext('2d')!
  ctx.fillStyle = '#0879e4'
  ctx.fillRect(0, 0, 128, 80)
  ctx.fillStyle = '#f9df91'
  ctx.fillRect(0, 70, 128, 6)
  ctx.fillStyle = '#ffffff'
  for (const h of [18, 36]) {
    ctx.beginPath()
    ctx.moveTo(29, h + 12)
    ctx.lineTo(54, h)
    ctx.lineTo(79, h + 12)
    ctx.lineTo(79, h + 21)
    ctx.lineTo(54, h + 9)
    ctx.lineTo(29, h + 21)
    ctx.fill()
  }
  const tex = new T.CanvasTexture(c)
  tex.colorSpace = T.SRGBColorSpace
  const cloth = new T.Mesh(flag, new T.MeshBasicMaterial({ map: tex, side: T.DoubleSide }))
  cloth.position.y = 1.85
  cloth.rotation.x = -0.46
  root.add(pole, cloth)
  const pos = flag.getAttribute('position')
  const animate = (time: number) => {
    for (let i = 0; i < pos.count; i++) {
      const u = (i % 11) / 10
      const flutter = Math.sin(u * 8 - time * 4.3)
      pos.setXYZ(
        i,
        u * (1 + 0.025 * flutter),
        0.32 - 0.16 * Math.floor(i / 11) - 0.095 * u + 0.035 * u * flutter,
        0.14 * u * flutter,
      )
    }
    pos.needsUpdate = true
  }
  return { root, animate }
}

export class Markers {
  private readonly flags = [standard(), standard()]
  readonly group = new T.Group()
  private readonly arrow = chevrons()
  private readonly arrows = new T.Group()
  private readonly selected = ring(0.94, 1.04, 0xffcd4b)
  private readonly swap = ring(1.07, 1.16, 0x56ffdd)
  private readonly range = coverageRing()
  private ghost?: InstancedW3DHandle
  private preview = -1
  private request = 0
  private map!: Mission
  private scale = 25
  constructor(
    private readonly cache: W3DModelCache,
    private readonly locate: Locate,
  ) {
    this.group.add(
      ...this.flags.map((f) => f.root),
      this.selected,
      this.swap,
      this.range.group,
      this.arrows,
    )
  }

  reset(map: Mission, scale: number) {
    this.map = map
    this.scale = scale
    this.previewModel(-1)
    this.range.set(undefined, 0, this.locate)
    const [bx, bz] = map.roads[0].at(-1)!
    this.flags.forEach(({ root }, i) => {
      root.position.copy(this.locate([bx - 0.99, bz + (i ? 2.56 : -2.56)]))
      root.scale.setScalar(scale)
    })
    this.arrows.clear()
    for (const [route, lane] of map.roads.entries()) {
      let next = 2.08
      for (let i = 1; i < lane.length; i++) {
        const [x, z] = lane[i - 1],
          dx = lane[i][0] - x,
          dz = lane[i][1] - z
        const len = Math.hypot(dx, dz)
        for (; next < len; next += 4.35) {
          const marker = this.arrow.clone()
          marker.scale.setScalar(scale)
          marker.position.copy(this.locate([x + (dx * next) / len, z + (dz * next) / len], 0.075))
          marker.renderOrder = 4
          marker.rotation.y = -Math.atan2(dz, dx)
          const shared = this.arrows.children.find(
            (o) => o.position.distanceTo(marker.position) < scale * 1.2,
          )
          if (shared) shared.userData.routes.push(route)
          else {
            marker.userData.routes = [route]
            this.arrows.add(marker)
          }
        }
        next -= len
      }
    }
  }

  private previewModel(kind: number) {
    if (kind === this.preview) return
    this.preview = kind
    const token = ++this.request
    this.ghost?.root.removeFromParent()
    this.ghost?.dispose()
    this.ghost = undefined
    if (kind < 0) return
    void this.cache.instantiate(defenses[kind], [0.15, 1, 0.53, 1], false).then((handle) => {
      if (!handle) return
      if (token !== this.request) {
        handle.dispose()
        return
      }
      handle.root.rotation.y = Math.PI
      handle.root.scale.setScalar((towerScales[kind] * this.scale) / 25)
      for (const mat of handle.materials) {
        mat.emissive.setHex(0x077452)
        mat.transparent = true
        mat.opacity = 0.76
        mat.depthWrite = false
      }
      this.group.add(handle.root)
      this.ghost = handle
    })
  }

  update(state: Frame, aim: Aim & { site?: Point }, time: number) {
    this.flags.forEach(({ animate }, i) => animate(time + i))
    const { pad, swap, radius } = aim
    const target = aim.site ?? this.map.pads[pad]
    const kind = target && (aim.site || !state.towers[pad]) ? aim.preview : -1
    this.previewModel(kind)
    if (target && this.ghost) this.ghost.root.position.copy(this.locate(target, 0.07))
    this.range.set(target, radius, this.locate)
    this.selected.visible = !!target
    this.swap.visible = swap >= 0
    if (this.swap.visible) this.swap.position.copy(this.locate(this.map.pads[swap], 0.18))
    if (target) this.selected.position.copy(this.locate(target, 0.17))
    const pulse = 1 + 0.03 * Math.sin(time * 6)
    this.selected.scale.setScalar(this.scale * pulse)
    this.swap.scale.setScalar(this.scale)
    const counts = traffic(this.map, state.wave)
    for (const marker of this.arrows.children) {
      marker.visible = marker.userData.routes.some((lane: number) => counts[lane] > 0)
    }
    this.arrow.material.opacity = state.phase === 'Active' ? 0.18 : 0.64 + 0.16 * Math.sin(time * 3)
  }
}
