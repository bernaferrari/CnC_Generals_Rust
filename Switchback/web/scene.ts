import * as T from 'three'
import { terrain } from './terrain'
import { tower, entrance, headquarters, enemy } from './models'
import type { Aim, Frame, Mission, Point } from './types'
import { Overlay } from './overlay'

function light(scene: T.Scene) {
  const sun = new T.DirectionalLight(0xfff3db, 2.2)
  scene.add(new T.HemisphereLight(0xfffaff, 0xffd5b4, 1.65), sun, sun.target)
  sun.position.set(-16, 28, -13)
  return sun
}

// Render icons from the same models and lighting as the battlefield.
function portraits(renderer: T.WebGLRenderer) {
  renderer.setSize(192, 164, false)
  const scene = new T.Scene()
  const camera = new T.OrthographicCamera(-1.45, 1.45, 1.24, -1.24, 0.1, 40)
  light(scene)
  camera.position.set(3, 3.6, 6)
  camera.lookAt(0, 0.8, 0)
  return Array.from({ length: 14 }, (_, i) => {
    const obj = i < 6 ? tower(i, 1, 0) : enemy(i - 6)
    if (i >= 6) {
      obj.scale.setScalar(i === 13 ? 1 : 1.5)
      obj.position.y = i === 11 ? -0.65 : 0.26
    }
    scene.add(obj)
    renderer.render(scene, camera)
    const url = renderer.domElement.toDataURL()
    scene.remove(obj)
    return url
  })
}

function pad() {
  const group = new T.Group()
  function layer(r: number, y: number, color: number) {
    const shape = new T.CylinderGeometry(r, r + 0.035, 0.075, 8)
    const mesh = new T.Mesh(shape, new T.MeshStandardMaterial({ color }))
    mesh.position.y = y
    mesh.rotation.y = Math.PI / 8
    mesh.castShadow = mesh.receiveShadow = true
    group.add(mesh)
  }
  layer(0.89, 0.055, 0x504741)
  layer(0.86, 0.12, 0xcac8ae)
  layer(0.74, 0.15, 0x596268)
  layer(0.62, 0.165, 0x31464b)
  const plus = new T.Group()
  for (let i = 0; i < 2; i++) {
    const arm = new T.Mesh(
      new T.BoxGeometry(0.61, 0.045, 0.137),
      new T.MeshBasicMaterial({ color: 0xfff7e4 }),
    )
    arm.position.y = 0.235
    arm.rotation.y = (i * Math.PI) / 2
    plus.add(arm)
  }
  plus.name = 'plus'
  group.add(plus)
  return group
}

const tilt = 32 / Math.hypot(32, 22),
  rise = 22 / Math.hypot(32, 22)
export class Stage {
  private renderer: T.WebGLRenderer
  private still = new T.Group()
  private backdrop = document.createElement('canvas')
  private slowFrames = 0
  private cached = false
  private shadow = new T.Mesh(
    new T.CircleGeometry(0.67, 12),
    new T.MeshBasicMaterial({ color: 0x291b1c, transparent: true, opacity: 0.29, depthWrite: false }),
  )
  private scene = new T.Scene()
  private camera = new T.OrthographicCamera()
  private landscape?: T.Group
  private objects = new T.Group()
  private socket = pad()
  private pads: T.Group[] = []
  private army = new Map<string, T.Group>()
  private overlay: Overlay
  private map!: Mission
  private base!: T.Group
  private vertical = false
  private scale = 1
  private center = 0
  private clock = 0
  private reduce = matchMedia('(prefers-reduced-motion: reduce)')
  private placement = new Map<number, { at: number; from?: Point; upgrade?: boolean }>()
  private fired: number[] = []
  readonly portraits: string[]
  constructor(canvas: HTMLCanvasElement, overlay: HTMLCanvasElement) {
    this.renderer = new T.WebGLRenderer({
      canvas,
      antialias: true,
      alpha: true,
      powerPreference: 'high-performance',
    })
    this.portraits = portraits(this.renderer)
    this.renderer.shadowMap.enabled = true
    this.renderer.shadowMap.type = T.PCFSoftShadowMap
    this.scene.background = new T.Color(0xcd945c)
    this.scene.add(this.objects, this.still)
    this.shadow.rotation.x = -Math.PI / 2
    this.backdrop.hidden = true
    canvas.before(this.backdrop)
    const sun = light(this.scene)
    sun.position.add(new T.Vector3(16, 0, 9))
    sun.target.position.set(16, 0, 9)
    sun.castShadow = true
    sun.shadow.mapSize.set(2048, 2048)
    Object.assign(sun.shadow.camera, { left: -23, right: 23, top: 22, bottom: -22, near: 0.5, far: 75 })
    sun.shadow.camera.updateProjectionMatrix()
    sun.shadow.bias = -0.00025
    sun.shadow.normalBias = 0.027
    this.overlay = new Overlay(overlay, this.project.bind(this), this.reduce)
  }
  resize(top: number, bottom: number) {
    const w = innerWidth,
      h = innerHeight
    const ratio = Math.min(devicePixelRatio, 1.8)
    this.renderer.setPixelRatio(ratio)
    this.renderer.setSize(w, h, false)
    this.overlay.resize(w, h, ratio)
    this.vertical = w < h * 0.93
    const span = Math.max(170, h - top - bottom)
    this.center = top + span / 2
    this.scale = Math.min(w / (this.vertical ? 18.8 : 32.7), span / ((this.vertical ? 33 : 17.8) * tilt))
    const s = this.scale
    const c = this.camera
    Object.assign(c, {
      left: -w / (2 * s),
      right: w / (2 * s),
      top: this.center / s,
      bottom: -(h - this.center) / s,
      near: 0.1,
      far: 90,
    })
    c.position.set(this.vertical ? -6 : 16, 32, this.vertical ? 9 : 31)
    c.lookAt(16, 0, 9)
    c.updateProjectionMatrix()
    if (this.cached) this.cacheLandscape()
  }
  // Software WebGL and low-power devices can spend most of a frame drawing
  // unchanged cliffs and shadows. Keep their full resolution in a separate
  // canvas, leaving the moving models and their aiming pivots in 3D.
  private cacheLandscape() {
    const r = this.renderer
    this.objects.visible = false
    this.still.visible = true
    this.scene.background = new T.Color(0xcd945c)
    r.shadowMap.enabled = true
    r.render(this.scene, this.camera)
    this.backdrop.width = r.domElement.width
    this.backdrop.height = r.domElement.height
    this.backdrop.getContext('2d')!.drawImage(r.domElement, 0, 0)
    this.backdrop.hidden = false
    this.still.visible = false
    this.objects.visible = true
    this.scene.background = null
    r.shadowMap.enabled = false
    this.cached = true
    for (const [key, mesh] of this.army) this.addShadow(key, mesh)
    if (!this.base.getObjectByName('contact')) {
      const contact = this.shadow.clone()
      contact.name = 'contact'
      contact.position.set(0.24, 0.032, 0.22)
      contact.scale.set(3, 2.65, 1)
      this.base.add(contact)
    }
  }
  private addShadow(key: string, model: T.Group) {
    if (!this.cached || model.getObjectByName('contact')) return
    const shadow = this.shadow.clone()
    shadow.name = 'contact'
    const boss = key.endsWith('/7')
    shadow.position.set(0.08, 0.004, 0.08)
    if (key.startsWith('e')) shadow.scale.set(boss ? 1.6 : 0.95, boss ? 1.1 : 0.61, 1)
    model.add(shadow)
  }
  load(map: Mission) {
    if (this.landscape) {
      this.still.clear()
      this.landscape.traverse((o) => {
        if (o instanceof T.Mesh) {
          o.geometry.dispose()
          o.material.map?.dispose()
          o.material.dispose()
        }
      })
    }
    this.army.clear()
    this.objects.clear()
    this.placement.clear()
    this.fired = map.pads.map(() => -Infinity)
    this.overlay.reset(map)
    this.map = map
    this.landscape = terrain(map)
    this.still.add(this.landscape)
    this.base = headquarters()
    const [x, z] = map.roads[0].at(-1)!
    this.base.position.set(x, 0, z)
    this.objects.add(this.base)
    const placed = new Set<string>()
    for (const [a, b] of map.roads) {
      if (placed.has(a.join())) continue
      const gate = entrance()
      gate.position.set(a[0], 0, a[1])
      gate.rotation.y = -Math.atan2(b[1] - a[1], b[0] - a[0])
      this.still.add(gate)
      placed.add(a.join())
    }
    this.pads = map.pads.map(([x, z]) => {
      const p = this.socket.clone()
      p.position.set(x, 0, z)
      const plus = p.getObjectByName('plus')!
      this.still.add(p)
      const live = new T.Group()
      live.position.copy(p.position)
      live.add(plus)
      this.objects.add(live)
      return live
    })
  }
  project([x, z]: Point, y = 0): Point {
    return [
      innerWidth / 2 + (this.vertical ? z - 9 : x - 16) * this.scale,
      this.center + ((this.vertical ? 16 - x : z - 9) * tilt - y * rise) * this.scale,
    ]
  }
  ground(x: number, y: number): Point {
    const a = (x - innerWidth / 2) / this.scale,
      b = (y - this.center) / (this.scale * tilt)
    return this.vertical ? [16 - b, 9 + a] : [a + 16, b + 9]
  }
  pick(x: number, y: number, state: Frame) {
    let best = -1,
      d = Math.max(19, this.scale * 1.05)
    this.map.pads.forEach((p, i) => {
      const [sx, sy] = this.project(p, 0.18)
      const offset = state.towers[i] ? 0.32 * this.scale : 0
      const delta = Math.hypot(x - sx, Math.max(0, Math.abs(y - sy + offset) - offset) / tilt)
      if (delta < d) {
        d = delta
        best = i
      }
    })
    return best
  }
  deploy(index: number, upgrade: boolean) {
    if (!this.reduce.matches) {
      this.placement.set(index, { at: this.clock, upgrade })
      this.overlay.landing(this.map.pads[index], upgrade ? 0 : 0.1)
    }
  }
  events(state: Frame) {
    this.overlay.add(state.events)
    if (this.reduce.matches) return
    const index = ([x, z]: Point) => this.map.pads.findIndex(([a, b]) => x === a && z === b)
    for (const [k, a, b] of state.events) {
      if (k < 6) {
        const pad = index(a)
        if (pad >= 0) this.fired[pad] = this.clock
      } else if (k === 9) {
        for (const [src, dest] of [
          [a, b],
          [b, a],
        ]) {
          const pad = index(dest)
          this.fired[pad] = -Infinity
          if (state.towers[pad]) {
            this.placement.set(pad, { at: this.clock, from: src })
            this.overlay.landing(dest, 0.23)
          } else this.placement.delete(pad)
        }
      }
    }
  }

  // Interpolate the model only. The simulation and hit testing always use the
  // destination, including shots fired as soon as a combat swap lands.
  private position(mesh: T.Group, i: number, ghost: boolean) {
    const [x, z] = this.map.pads[i]
    const action = this.placement.get(i)
    const bob = this.reduce.matches ? 0 : Math.sin(this.clock * 4) * 0.06
    mesh.position.set(x, ghost ? 0.41 + bob : 0.21, z)
    mesh.scale.setScalar(1)
    if (!action || ghost || this.reduce.matches) return
    const t = (this.clock - action.at) / 0.32
    if (t >= 1) {
      this.placement.delete(i)
      return
    }
    if (action.from) {
      const [a, b] = action.from
      const arc = 4 * t * (1 - t)
      const travel = t * t * (3 - 2 * t)
      const side = (arc * 0.8) / Math.max(0.01, Math.hypot(z - b, x - a))
      mesh.position.set(
        a + (x - a) * travel + (z - b) * side,
        0.21 + arc * 2,
        b + (z - b) * travel - (x - a) * side,
      )
    } else {
      const fall = Math.max(0, 1 - t * 2)
      const press = Math.sin(t * Math.PI * 2) * (1 - t)
      if (!action.upgrade) mesh.position.y += 0.61 * fall
      mesh.scale.set(1 + 0.08 * press, 1 - 0.21 * press, 1 + 0.08 * press)
    }
  }
  draw(state: Frame, aim: Aim, dt: number) {
    if (!this.cached && dt > 0) {
      this.slowFrames = Math.max(0, this.slowFrames + (dt > 0.07 ? 1 : -1))
      if (this.slowFrames >= 5) this.cacheLandscape()
    }
    this.clock += dt
    const time = this.reduce.matches ? 0 : this.clock
    this.base.getObjectByName('radar')!.rotation.y = time * 0.55
    this.base.getObjectByName('flag')!.rotation.y = Math.sin(time * 5) * 0.13
    const used = new Set<string>()
    const instance = (key: string, make: () => T.Group) => {
      used.add(key)
      let mesh = this.army.get(key)
      if (!mesh) {
        mesh = make()
        this.army.set(key, mesh)
        this.addShadow(key, mesh)
        this.objects.add(mesh)
      }
      return mesh
    }
    state.towers.forEach((t, i) => {
      const ghost = !t && i === aim.pad && aim.preview >= 0
      this.pads[i].getObjectByName('plus')!.visible = !t && !ghost
      if (!t && !ghost) return
      const { kind, level, branch, facing } = t ?? {
        kind: aim.preview,
        level: 1,
        branch: 0,
        facing: Math.PI,
      }
      const mesh = instance(`t${i}/${kind}/${level}/${branch}`, () => tower(kind, level, branch))
      this.position(mesh, i, ghost)
      const gun = mesh.getObjectByName('turret')!
      const delta = -facing - gun.rotation.y
      const age = this.clock - this.fired[i]
      if (this.reduce.matches || age < 0.06 || ghost) gun.rotation.y = -facing
      else gun.rotation.y += Math.atan2(Math.sin(delta), Math.cos(delta)) * Math.min(1, dt * 24)
      const kick = this.reduce.matches || ghost ? 0 : Math.max(0, 1 - age / 0.2) ** 2
      const push = kick * [0.15, 0.13, 0, 0.26, 0, 0.12][kind]
      gun.position.set(
        -Math.cos(gun.rotation.y) * push,
        -kick * (kind === 1 ? 0.13 : 0.045),
        Math.sin(gun.rotation.y) * push,
      )
    })
    for (const u of state.units) {
      const mesh = instance(`e${u.id}/${u.kind}`, () => enemy(u.kind))
      mesh.position.set(
        u.pos[0],
        0.035 + (u.kind === 5 ? 0.07 * Math.sin(time * 7 + u.id) : 0),
        u.pos[1],
      )
      mesh.rotation.y = -u.facing
      for (const n of ['radar', 'rotor']) {
        const part = mesh.getObjectByName(n)
        if (part) part.rotation.y = time * (n === 'radar' ? 2 : 22)
      }
    }
    for (const [k, m] of this.army)
      if (!used.has(k)) {
        this.objects.remove(m)
        this.army.delete(k)
      }
    this.renderer.render(this.scene, this.camera)
    this.overlay.draw(state, aim, this.scale, dt)
  }
}
