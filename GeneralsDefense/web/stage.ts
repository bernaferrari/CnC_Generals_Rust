// Tower-defense view of a Generals battlefield. GeneralsRenderer owns the
// camera, materials, W3D hierarchy, animations, lighting and terrain picking.
import * as T from 'three'
import { GeneralsRenderer } from '../../GeneralsThree/src/renderer/GeneralsRenderer'
import { EngineClient, FrameInterpolator } from '../../GeneralsThree/src/protocol/EngineClient'
import type { WireFrame, WireObject, WireWorld } from '../../GeneralsThree/src/protocol/types'
import type { Aim, Frame, Mission, Point } from '../../Switchback/web/types'
import type { Site } from './operation'
import { battlefield } from './stage/field'
import { defenses, Markers, towerScales } from './stage/markers'

type Actor = WireObject & {
  tdRole?: 'tower' | 'unit' | 'ranger' | 'sentry' | 'base'
  tdIndex?: number
}

const scaleByModel: Record<string, number> = {
  ...Object.fromEntries(defenses.map((name, i) => [name.toLowerCase(), towerScales[i]])),
  airngr_skn: 1.65,
  abbtcmdhq: 1.26,
  uirgrd_skn: 1.63,
  uvtechtrck: 1.28,
  uvcombike: 1.42,
  uvlitetank: 1.22,
  uvbattbus: 1.09,
  avambulance: 1.22,
  uvrockbug: 1.21,
  uvradarvan: 1.19,
  nvovrlrd: 1.32,
}

export class Stage {
  private readonly interpolation = new FrameInterpolator()
  private readonly markers: Markers
  private map!: Mission
  private origin: Point = [0, 0]
  private scale = 25
  private time = 0
  private top = 0
  private bottom = 0

  static async create(canvas: HTMLCanvasElement, overlay: HTMLCanvasElement) {
    // The mode receives frames from its own Rust instance. EngineClient provides
    // the stock BIG asset endpoints only, without attaching to an RTS session.
    const assets = new EngineClient({ onFrame() {}, onWorldChanged() {}, onConnectionChange() {} })
    return new Stage(await GeneralsRenderer.create(canvas, overlay, assets, 'webgl2'))
  }

  private constructor(private readonly renderer: GeneralsRenderer) {
    this.markers = new Markers(renderer.modelCache, (point, h) => this.locate(point, h))
    renderer.scene.add(this.markers.group)
    renderer.fow.enabled = false
    renderer.overlay.healthBarMode = 'damaged'
    renderer.entities.useRealW3DModels = true
  }

  load(world: WireWorld, map: Mission, origin: Point, scale: number, sites: Site[], landmarks: Point[]) {
    this.map = map
    this.origin = origin
    this.scale = scale
    this.interpolation.reset()
    const r = this.renderer
    // Prime the headquarters and the first column before the scenery.
    for (const key of ['ABBtCmdHQ', 'AIRngr_SKN', 'UIRGrd_SKN', 'UVTechTrck'])
      void r.modelCache.loadModelData(key)
    r.loadWorld(battlefield(world, map, origin, scale, sites, landmarks), true, [
      origin[0] + 16 * scale,
      0,
      origin[1] + 9 * scale,
    ])
    Object.assign(r.lighting, {
      fogEnabled: false,
      shadowsEnabled: true,
      sunAzimuthDeg: 213,
      sunElevationDeg: 39,
      sunIntensity: world.isSnow ? 1.15 : 1.42,
      ambientIntensity: world.isNight ? 1.06 : 0.89,
    })
    r.applyLightingSettings()
    Object.assign(r.post.settings, {
      saturation: 0.96,
      exposure: world.isNight ? 1 : 0.91,
      contrast: 1.04,
      vignette: 0.19,
    })
    this.markers.reset(map, scale)
    this.fit()
  }

  resize(top: number, bottom: number) {
    this.top = top
    this.bottom = bottom
    this.renderer.resize(innerWidth, innerHeight)
    if (this.map) this.fit()
  }

  // Fit the entire board inside the unobscured HUD rectangle. The perspective
  // projection needs more space near the player than at the distant edge.
  private fit() {
    const { camera, cameraCtrl: ctrl } = this.renderer
    const w = innerWidth,
      h = innerHeight,
      span = Math.max(165, h - this.top - this.bottom)
    const portrait = w < h * 0.93
    camera.clearViewOffset()
    ctrl.yaw = portrait ? -Math.PI / 2 : 0
    ctrl.pitch = portrait
      ? 1.14
      : T.MathUtils.clamp(Math.asin(Math.min(0.95, (1.85 * span) / w)), 0.77, 0.985)
    ctrl.setFov(portrait ? 29 : 24)
    ctrl.target.copy(this.locate([16, 9]))
    const corners: Point[] = [
      [0, 0.3],
      [32, 0.3],
      [32, 17.7],
      [0, 17.7],
    ]
    const [bx, bz] = this.map.roads[0].at(-1)!
    const limits = [
      ...corners.map((p) => this.locate(p)),
      ...this.map.pads.map((p) => this.locate(p, 1.65)),
      this.locate([bx + 5.35, bz - 3.25], 1.25),
      this.locate([bx + 5.35, bz + 3.25]),
      this.locate([bx + 2.15, bz], 3.1),
    ]
    let lo = this.scale * 14,
      hi = this.scale * 120
    let cx = 0,
      cy = 0
    for (let step = 0; step < 16; step++) {
      ctrl.distance = (lo + hi) / 2
      ctrl.syncCamera()
      const points = limits.map((p) => p.clone().project(camera))
      const xs = points.map((p) => p.x),
        ys = points.map((p) => p.y)
      const l = Math.min(...xs),
        r = Math.max(...xs),
        b = Math.min(...ys),
        t = Math.max(...ys)
      if (((r - l) * w) / 2 > w - 18 || ((t - b) * h) / 2 > span - 12) lo = ctrl.distance
      else hi = ctrl.distance
      cx = ((r + l) * w) / 4
      cy = (-(t + b) * h) / 4
    }
    camera.setViewOffset(w, h, cx, cy + (h - span) / 2 - this.top, w, h)
  }

  private locate([u, v]: Point, height = 0) {
    const x = this.origin[0] + u * this.scale,
      z = this.origin[1] + v * this.scale
    return new T.Vector3(x, this.renderer.terrain.sampleHeight(x, z) + height * this.scale, z)
  }

  project(point: Point, height = 0): Point {
    const v = this.locate(point, height).project(this.renderer.camera)
    return [((v.x + 1) * innerWidth) / 2, ((1 - v.y) * innerHeight) / 2]
  }

  ground(x: number, y: number): Point {
    const hit = this.renderer.terrain.pick(
      (2 * x) / innerWidth - 1,
      1 - (2 * y) / innerHeight,
      this.renderer.camera,
    )
    if (!hit) return [-100, -100]
    return [(hit.x - this.origin[0]) / this.scale, (hit.z - this.origin[1]) / this.scale]
  }

  pick(x: number, y: number, state: Frame) {
    let best = -1,
      nearest = Infinity
    this.map.pads.forEach((p, i) => {
      if (!state.towers[i]) return
      const [px, py] = this.project(p, 0.135)
      const [, tip] = this.project(p, 1.16)
      const [ax, ay] = this.project([p[0] + 1, p[1]], 0.135)
      const [bx, by] = this.project([p[0], p[1] + 1], 0.135)
      const dx = (x - px) / Math.max(19, Math.abs(ax - px), Math.abs(bx - px))
      const dy = (y - T.MathUtils.clamp(y, tip, py)) / Math.max(18, Math.abs(ay - py), Math.abs(by - py))
      const score = Math.hypot(dx, dy)
      if (score < 1.1 && score < nearest) {
        best = i
        nearest = score
      }
    })
    return best
  }

  private actor(actor: Actor, state: Frame): WireObject {
    const [x, , z] = actor.position
    const tower = actor.tdRole === 'tower' ? state.towers[actor.tdIndex ?? -1] : undefined
    const scale = scaleByModel[actor.modelKey.toLowerCase()] ?? actor.meshScale
    return {
      ...actor,
      selected: false,
      shadowsEnabled: true,
      presentationOpacity:
        actor.tdRole === 'unit'
          ? T.MathUtils.smoothstep((x - this.origin[0]) / this.scale, -6.45, -2.25)
          : 1,
      position: [x, this.renderer.terrain.sampleHeight(x, z) + 0.31, z],
      meshScale: ((scale * this.scale) / 25) * (tower ? 1 + 0.055 * (tower.level - 1) : 1),
      radarActive:
        actor.radarActive || actor.tdRole === 'base' || actor.modelKey.toLowerCase() === 'uvradarvan',
    }
  }

  draw(frame: WireFrame, state: Frame, aim: Aim, dt: number, speed: number) {
    this.time += dt
    this.markers.update(state, aim, this.time)
    const view: WireFrame = {
      ...frame,
      simSpeed: speed,
      fowShellBypass: true,
      objects: frame.objects.map((actor) => this.actor(actor, state)),
    }
    // Let the stock bridge interpolate 30 Hz poses between HTTP replies.
    this.interpolation.pushFrame(view)
    const snap = dt === 0 || view.simPaused
    this.renderer.renderFrame(dt, this.time, view, this.interpolation, true, snap ? 1 : undefined)
  }
}
