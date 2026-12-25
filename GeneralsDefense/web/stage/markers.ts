import * as T from 'three'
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

// A painted hazard stripe, inset ring, white stencil and four mounting studs.
// Kept in a single texture so every socket shares one face material.
function plate() {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 256
  const c = canvas.getContext('2d')!
  c.translate(128, 128)
  c.fillStyle = '#ffc439'
  c.fillRect(-128, -128, 256, 256)
  c.fillStyle = '#29303a'
  for (let i = -10; i <= 10; i++) {
    c.save()
    c.rotate(-0.74)
    c.fillRect(i * 36, -196, 17, 392)
    c.restore()
  }
  const disc = (r: number, color: string) => {
    c.fillStyle = color
    c.beginPath()
    c.arc(0, 0, r, 0, 2 * Math.PI)
    c.fill()
  }
  disc(107, '#121b21')
  disc(99, '#80775c')
  disc(93, '#282f33')
  disc(82, '#1c2629')
  c.fillStyle = '#ffe896'
  c.fillRect(-15, -55, 30, 110)
  c.fillRect(-55, -15, 110, 30)
  for (let i = 0; i < 4; i++) {
    c.rotate(Math.PI / 2)
    c.save()
    c.translate(55, 55)
    disc(8, '#11181b')
    disc(5, '#b7af93')
    c.restore()
  }
  const tex = new T.CanvasTexture(canvas)
  tex.colorSpace = T.SRGBColorSpace
  tex.anisotropy = 4
  const face = new T.Mesh(
    new T.CircleGeometry(0.92, 8, Math.PI / 8).rotateX(-Math.PI / 2),
    new T.MeshBasicMaterial({ map: tex }),
  )
  // The plate supplies its own cap. A second cap a fraction of a world unit
  // below it breaks up the stencil at the portrait camera distance.
  const base = new T.Mesh(
    new T.CylinderGeometry(0.92, 0.99, 0.29, 8, 1, true).rotateY(Math.PI / 8),
    new T.MeshStandardMaterial({ color: 0x514d46, roughness: 0.82 }),
  )
  base.position.y = -0.15
  base.castShadow = base.receiveShadow = true
  const group = new T.Group()
  group.add(base, face)
  return group
}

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

export class Markers {
  readonly group = new T.Group()
  private readonly plate = plate()
  private readonly arrow = chevrons()
  private readonly pads: T.Group[] = []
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
    this.group.add(this.selected, this.swap, this.range.group, this.arrows)
  }

  reset(map: Mission, scale: number) {
    this.map = map
    this.scale = scale
    this.previewModel(-1)
    this.range.set(undefined, 0, this.locate)
    for (const pad of this.pads) pad.removeFromParent()
    this.pads.length = 0
    for (const pos of map.pads) {
      const pad = this.plate.clone()
      pad.scale.setScalar(scale)
      pad.position.copy(this.locate(pos, 0.135))
      this.pads.push(pad)
      this.group.add(pad)
    }
    this.arrows.clear()
    for (const lane of map.roads) {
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
          if (!this.arrows.children.some((o) => o.position.distanceTo(marker.position) < scale * 1.2))
            this.arrows.add(marker)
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

  update(state: Frame, aim: Aim, time: number) {
    const { pad, swap, radius } = aim
    const target = this.map.pads[pad]
    const kind = target && !state.towers[pad] ? aim.preview : -1
    this.previewModel(kind)
    this.pads.forEach((obj, i) => {
      obj.visible = !state.towers[i] && !(i === pad && this.ghost)
    })
    if (target && this.ghost) this.ghost.root.position.copy(this.locate(target, 0.07))
    this.range.set(target, radius, this.locate)
    this.selected.visible = !!target
    this.swap.visible = swap >= 0
    if (this.swap.visible) this.swap.position.copy(this.locate(this.map.pads[swap], 0.18))
    if (target) this.selected.position.copy(this.locate(target, 0.17))
    const pulse = 1 + 0.03 * Math.sin(time * 6)
    this.selected.scale.setScalar(this.scale * pulse)
    this.swap.scale.setScalar(this.scale)
    this.arrow.material.opacity = state.phase === 'Active' ? 0.18 : 0.64 + 0.16 * Math.sin(time * 3)
  }
}
