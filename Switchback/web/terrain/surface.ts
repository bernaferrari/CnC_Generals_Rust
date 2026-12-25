import * as THREE from 'three'
import type { Ground } from './shapes'
import type { Palette } from './palette'

const width = 68
const depth = 50
const density = 40

// Drawing the terrain markings onto a single canvas keeps the road intersections
// seamless, avoids depth fighting, and makes all ground detail one draw call.
export class Surface {
  private readonly ctx: CanvasRenderingContext2D
  private readonly p: Palette
  private readonly rnd: () => number

  constructor(palette: Palette, random: () => number) {
    this.p = palette
    this.rnd = random
    const canvas = document.createElement('canvas')
    canvas.width = width * density
    canvas.height = depth * density
    const ctx = canvas.getContext('2d', { alpha: false })
    if (!ctx) throw new Error('Could not create the battlefield texture')
    this.ctx = ctx
    ctx.scale(density, density)
    ctx.translate(18, 16)
    ctx.fillStyle = palette.ground
    ctx.fillRect(-18, -16, width, depth)
    for (let i = 0; i < 520; i++) {
      const x = random() * width - 18
      const z = random() * depth - 16
      const radius = 0.3 + random() * 4
      this.patch(x, z, radius, radius * 0.64, i % 3 ? palette.patch : '#ffe8c0', 0.17)
    }
    // Wind-swept streaks and groups of little flecks rather than white noise.
    for (let i = 0; i < 3900; i++) {
      const x = random() * 52 - 10
      const z = random() * 32 - 7
      ctx.fillStyle = i % 2 ? '#fff1cf42' : palette.patch + '46'
      for (let j = 0; j < 6; j++) {
        ctx.fillRect(
          x + random() * 0.8,
          z + random() * 0.36,
          0.03 + random() ** 4 * 0.27,
          0.02 + random() * 0.035,
        )
      }
    }
  }

  patch(x: number, z: number, rx: number, rz: number, color: string, opacity: number) {
    const ctx = this.ctx
    ctx.save()
    ctx.translate(x, z)
    ctx.scale(rx, rz)
    const g = ctx.createRadialGradient(0, 0, 0.15, 0, 0, 1)
    g.addColorStop(0, color)
    g.addColorStop(1, color + '00')
    ctx.globalAlpha = opacity
    ctx.fillStyle = g
    ctx.fillRect(-1, -1, 2, 2)
    ctx.restore()
  }

  shade(x: number, z: number, w: number, d: number) {
    this.patch(x + 0.07, z + 0.08, w, d, '#3a1720', 0.55)
  }

  // Trace every lane before switching to the next stroke width. Shared exits
  // should look like junctions and never have a seam across the driving line.
  roads(lanes: Ground[][]) {
    const { ctx, p, rnd } = this
    const paths = new Path2D()
    for (const lane of lanes) {
      paths.moveTo(...lane[0])
      for (const pt of lane.slice(1)) paths.lineTo(...pt)
    }
    ctx.save()
    ctx.lineCap = ctx.lineJoin = 'round'
    const stroke = (width: number, color: string) => {
      ctx.strokeStyle = color
      ctx.lineWidth = width
      ctx.stroke(paths)
    }
    stroke(2.07, p.patch + '44')
    stroke(1.83, p.shoulder + '88')
    stroke(1.66, p.shoulder)
    stroke(1.53, p.track)
    stroke(1.41, p.rut + '46')
    stroke(1.23, p.track)
    stroke(0.94, p.rut + 'a2')
    stroke(0.81, p.rut + '58')
    stroke(0.61, p.track)
    stroke(0.42, p.rut + '44')
    stroke(0.31, p.track)
    ctx.restore()
    for (const lane of lanes) {
      for (let i = 1; i < lane.length; ++i) {
        const [x, z] = lane[i - 1]
        const dx = lane[i][0] - x
        const dz = lane[i][1] - z
        const length = Math.hypot(dx, dz)
        ctx.save()
        ctx.translate(x, z)
        ctx.rotate(Math.atan2(dz, dx))
        for (let s = 0; s < length; s += 0.115) {
          const side = rnd() < 0.5 ? -1 : 1
          ctx.fillStyle = p.rut + '62'
          ctx.fillRect(s, -0.46, 0.04, 0.157)
          ctx.fillRect(s, 0.31, 0.04, 0.157)
          ctx.fillStyle = rnd() < 0.5 ? p.shoulder + '70' : p.track + 'bf'
          ctx.fillRect(s, side * (0.69 + rnd() * 0.3), 0.03 + rnd() * 0.15, 0.03 + rnd() * 0.07)
          if (rnd() < 0.37) {
            // Worn patches break up the tracks, particularly on long straightaways.
            const offset = rnd() - 0.5
            ctx.fillStyle = p.track + '87'
            ctx.fillRect(s, offset, 0.19 + rnd() * 0.55, 0.04 + rnd() * 0.19)
            ctx.fillStyle = p.shoulder + '65'
            ctx.fillRect(s, offset + 0.064, 0.03 + rnd() * 0.07, 0.032)
          }
        }
        ctx.restore()
      }
    }
  }

  pool(x: number, z: number, w: number, h: number) {
    const { ctx, p, rnd } = this
    const factors = Array.from({ length: 30 }, (_, i) => 0.93 + 0.05 * Math.cos(i * 0.98) + rnd() * 0.12)
    const contour = (scale: number, color: string) => {
      ctx.beginPath()
      factors.forEach((f, i) => {
        const a = (i * 2 * Math.PI) / factors.length
        ctx.lineTo(x + w * Math.cos(a) * f * scale, z + h * Math.sin(a) * f * scale)
      })
      ctx.closePath()
      ctx.fillStyle = color
      ctx.fill()
    }
    this.patch(x, z, w * 1.6, h * 1.55, p.patch, 0.7)
    contour(1.1, p.shore)
    contour(1.04, p.shoulder)
    contour(1.01, p.foam)
    contour(0.99, p.shallow)
    ctx.save()
    ctx.clip()
    contour(0.87, p.deep + '44')
    contour(0.82, p.deep + '44')
    this.patch(x, z, w * 1.1, h * 1.15, p.deep, 0.94)
    for (let i = 0; i < w * h * 11; i++) {
      const a = x + (rnd() * 2 - 1) * w
      const b = z + (rnd() * 2 - 1) * h
      const l = 0.14 + rnd() * 0.68
      ctx.fillStyle = i % 3 ? p.foam + '45' : p.deep + '55'
      ctx.fillRect(a, b, l, 0.022 + rnd() * 0.045)
      if (i % 8 === 0) {
        ctx.fillStyle = p.foam
        ctx.fillRect(a - 0.1, b + 0.12, 0.2, 0.048)
        ctx.fillRect(a - 0.02, b + 0.05, 0.04, 0.18)
      }
    }
    ctx.restore()
  }

  mesh() {
    const texture = new THREE.CanvasTexture(this.ctx.canvas)
    texture.colorSpace = THREE.SRGBColorSpace
    texture.anisotropy = 4
    const ground = new THREE.Mesh(
      new THREE.PlaneGeometry(width, depth),
      new THREE.MeshLambertMaterial({ map: texture }),
    )
    ground.rotation.x = -Math.PI / 2
    ground.position.set(16, 0, 9)
    ground.receiveShadow = true
    return ground
  }
}
