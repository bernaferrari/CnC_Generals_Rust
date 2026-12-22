import * as T from 'three/webgpu'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import { maxActors, type Frame, type Trace } from '../format/trace.ts'
import { toScene } from '../playback/sample.ts'

export async function createWorld(canvas: HTMLCanvasElement, invalidate: () => void) {
  const renderer = new T.WebGPURenderer({ canvas, antialias: true })
  await renderer.init()
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2))
  const scene = new T.Scene()
  scene.background = new T.Color('#e5e6df')
  const camera = new T.OrthographicCamera()
  const controls = new OrbitControls(camera, canvas)
  controls.maxPolarAngle = Math.PI * 0.48
  controls.addEventListener('change', invalidate)
  controls.minZoom = 0.1
  controls.maxZoom = 40
  const sun = new T.DirectionalLight(0xfff8e5, 2.25)
  sun.position.set(-8, 14, 5)
  scene.add(sun, new T.HemisphereLight(0xffffff, 0x8b97aa, 1.85))
  const grid = new T.GridHelper(200, 100, 0xaab2a9, 0xcfd3c9)
  grid.position.y = -0.015
  scene.add(grid)

  // Reuse one transform per part and one draw per batch across all markers.
  function part(size: T.Vector3Tuple, offset: T.Vector3Tuple, color?: string) {
    const box = new T.BoxGeometry(...size).translate(...offset)
    const batch = new T.InstancedMesh(
      box,
      new T.MeshStandardMaterial({ color: color ?? 'white' }),
      maxActors,
    )
    batch.count = 0
    batch.frustumCulled = false
    scene.add(batch)
    return { batch, teamColor: !color }
  }
  const parts = [
    part([2.6, 0.04, 1.65], [0.14, 0.03, -0.12], '#b0b4aa'),
    part([2.4, 0.5, 1.6], [0, 0.32, 0], '#29333b'),
    part([2.25, 0.44, 1.22], [0, 0.65, 0]),
    part([1.18, 0.46, 1.04], [-0.2, 1.08, 0]),
    part([1.5, 0.16, 0.17], [1, 1.12, 0], '#35414a'),
    part([0.21, 0.04, 0.78], [-0.44, 1.323, 0], '#fff8dc'),
  ]
  const center = new T.Vector3()
  let span = 1
  function resize() {
    const w = Math.max(canvas.clientWidth, 1),
      h = Math.max(canvas.clientHeight, 1)
    renderer.setSize(w, h, false)
    const half = span * 0.51
    camera.top = half * Math.max(1, h / w)
    camera.bottom = -camera.top
    camera.right = half * Math.max(1, w / h)
    camera.left = -camera.right
    camera.near = 0.01
    camera.far = span * 20
    camera.updateProjectionMatrix()
    invalidate()
  }
  const observer = new ResizeObserver(resize)
  observer.observe(canvas)
  const colors = new Map<string, T.Color>()
  const palette = ['#2166ba', '#d45230', '#31886b', '#9466bc', '#bf8c1c']
  function fit(trace: Trace) {
    colors.clear()
    const bounds = new T.Box3()
    for (const frame of trace.frames)
      for (const o of frame.objects) {
        bounds.expandByPoint(new T.Vector3(...toScene(o.position)))
        if (!colors.has(o.team))
          colors.set(o.team, new T.Color(palette[colors.size % palette.length]))
      }
    bounds.getCenter(center)
    span = Math.max(bounds.getSize(new T.Vector3()).length() + 5, 14)
    camera.position.set(0.46, 1.32, 1.6).multiplyScalar(span).add(center)
    camera.zoom = 1
    controls.target.copy(center)
    controls.update()
    grid.position.set(center.x, -0.015, center.z)
    grid.scale.setScalar(Math.max(1, span / 50))
    resize()
  }
  const root = new T.Object3D()
  function draw(frame: Frame) {
    for (const { batch } of parts) batch.count = frame.objects.length
    frame.objects.forEach((o, i) => {
      root.position.set(...toScene(o.position))
      root.rotation.y = o.orientation
      root.updateMatrix()
      for (const { batch, teamColor } of parts) {
        batch.setMatrixAt(i, root.matrix)
        if (teamColor) batch.setColorAt(i, colors.get(o.team)!)
      }
    })
    for (const { batch } of parts) {
      batch.instanceMatrix.needsUpdate = true
      if (batch.instanceColor) batch.instanceColor.needsUpdate = true
    }
    renderer.render(scene, camera)
  }
  return {
    fit,
    draw,
    backend: 'isWebGPUBackend' in renderer.backend ? 'WebGPU' : 'WebGL 2',
    dispose() {
      observer.disconnect()
      controls.removeEventListener('change', invalidate)
      controls.dispose()
      grid.dispose()
      for (const { batch } of parts) {
        batch.geometry.dispose()
        batch.material.dispose()
        batch.dispose()
      }
      renderer.dispose()
    },
  }
}
