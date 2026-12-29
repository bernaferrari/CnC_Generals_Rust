import type { Camera } from "./camera"
import type { World } from "./engine"

import { colors, sprites } from "./units"
export type Point = { x: number; y: number }

function landscape(w: World) {
  const map = document.createElement("canvas")
  map.width = w.width * 2
  map.height = w.height * 2
  const c = map.getContext("2d")!
  c.scale(2, 2)
  const surface = c.createLinearGradient(0, 0, w.width, w.height)
  surface.addColorStop(0, "#243440")
  surface.addColorStop(1, "#18232d")
  c.fillStyle = surface
  c.fillRect(0, 0, w.width, w.height)
  const side = w.cell
  c.fillStyle = "#b0d9ff18"
  for (let i = 0; i < w.cols; i += 4) c.fillRect(i * side, 0, 1, w.height)
  for (let j = 0; j < w.rows; j += 4) c.fillRect(0, j * side, w.width, 1)
  c.fillStyle = "#b7d5ed4d"
  for (let i = 0; i < w.cols; i += 8)
    for (let j = 0; j < w.rows; j += 8) {
      c.fillRect(i * side - 2, j * side, 5, 1)
      c.fillRect(i * side, j * side - 2, 1, 5)
    }
  // Paint the terrain once, outlining only exposed edges of solid tiles.
  for (let j = 0; j < w.rows; j++)
    for (let i = 0; i < w.cols; i++) {
      const n = j * w.cols + i
      if (!w.walls[n]) continue
      const x = i * side,
        y = j * side
      c.fillStyle = "#0f151c"
      c.fillRect(x, y, side, side)
      c.strokeStyle = "#1d2833"
      c.lineWidth = 0.8
      c.beginPath()
      c.moveTo(x, y + side)
      c.lineTo(x + side, y)
      c.stroke()
      c.fillStyle = "#758697"
      if (!w.walls[n - w.cols]) c.fillRect(x, y, side, 2)
      if (!w.walls[n + w.cols]) c.fillRect(x, y + side - 2, side, 2)
      if (!i || !w.walls[n - 1]) c.fillRect(x, y, 2, side)
      if (i === w.cols - 1 || !w.walls[n + 1]) c.fillRect(x + side - 2, y, 2, side)
    }
  return map
}

export function board(canvas: HTMLCanvasElement, w: World, camera: Camera) {
  const c = canvas.getContext("2d")!
  const map = landscape(w)
  const icons = sprites(w.units)
  const traces = w.units.map(() => new Float32Array(40))
  let head = 0,
    length = 0,
    last = -1
  function resize() {
    const ratio = Math.min(devicePixelRatio, 2)
    canvas.width = Math.round(canvas.clientWidth * ratio)
    canvas.height = Math.round(canvas.clientHeight * ratio)
  }
  resize()
  function point(clientX: number, clientY: number) {
    const { scale, left, top } = camera.transform(canvas.width, canvas.height)
    const rect = canvas.getBoundingClientRect()
    return {
      x: (((clientX - rect.left) * canvas.width) / rect.width - left) / scale,
      y: (((clientY - rect.top) * canvas.height) / rect.height - top) / scale,
    }
  }
  function draw(tick: number, group: number, cursor: Point | null, preview: Float32Array | null) {
    if (tick < last || tick - last > 12) {
      length = head = 0
      last = -1
    }
    if (last < 0 || tick - last >= 3) {
      for (let i = 0; i < traces.length; i++) {
        traces[i][head] = w.units[i].x
        traces[i][head + 1] = w.units[i].y
      }
      last = tick
      head = (head + 2) % 40
      length = Math.min(length + 2, 40)
    }
    const { scale, left, top } = camera.transform(canvas.width, canvas.height)
    c.resetTransform()
    c.clearRect(0, 0, canvas.width, canvas.height)
    c.setTransform(scale, 0, 0, scale, left, top)
    c.drawImage(map, 0, 0, w.width, w.height)
    for (let i = 0; i < w.units.length; i++) {
      const a = w.units[i],
        color = colors[a.group]
      if (a.status === 3) continue
      const selected = a.group === group
      c.strokeStyle = color
      c.lineWidth = selected ? 2 : 1.4
      c.globalAlpha = selected ? (preview?.[0] ? 0.22 : 1) : 0.7
      c.beginPath()
      c.arc(a.gx, a.gy, a.kind === "infantry" ? 2.3 : 6, 0, Math.PI * 2)
      c.stroke()
      c.fillStyle = color
      c.fillRect(a.gx - 1, a.gy - 1, 2, 2)
      c.globalAlpha = selected ? 0.46 : 0.23
      const trail = traces[i]
      c.beginPath()
      for (let j = length; j > 0; j -= 2) {
        const k = (head + 40 - j) % 40
        c.lineTo(trail[k], trail[k + 1])
      }
      c.lineTo(a.x, a.y)
      c.stroke()
    }
    c.globalAlpha = 1
    for (let i = 0; i < w.units.length; i++) {
      const a = w.units[i],
        icon = icons[i],
        l = a.halfLength
      c.save()
      c.translate(a.x, a.y)
      c.rotate(a.angle)
      const color = colors[a.group]
      if (a.status === 3) c.globalAlpha = 0.6
      if (a.status === 2) {
        c.strokeStyle = "#ff485c"
        c.lineWidth = 2.6
        c.beginPath()
        c.arc(0, 0, l + 5, 0, Math.PI * 2)
        c.stroke()
      }
      if (!icon) {
        c.fillStyle = color
        c.beginPath()
        c.arc(0, 0, l, 0, Math.PI * 2)
        c.fill()
      } else {
        c.drawImage(icon.canvas, -icon.width / 2, -icon.height / 2, icon.width, icon.height)
      }
      c.restore()
    }
    if (cursor && preview) {
      const color = colors[group]
      const valid = !!preview[0]
      c.lineWidth = 1.8
      for (let i = 1; i < preview.length; i += 3) {
        const px = preview[i],
          py = preview[i + 1],
          blocked = preview[i + 2]
        const ink = blocked ? "#ff6573" : color
        c.fillStyle = ink + "45"
        c.strokeStyle = ink
        c.beginPath()
        c.arc(px, py, 7, 0, Math.PI * 2)
        c.fill()
        c.stroke()
        if (blocked) {
          c.beginPath()
          c.moveTo(px - 4, py - 4)
          c.lineTo(px + 4, py + 4)
          c.moveTo(px - 4, py + 4)
          c.lineTo(px + 4, py - 4)
          c.stroke()
        }
      }
      const { x, y } = cursor
      c.strokeStyle = valid ? "#ffffff" : "#ff6573"
      c.lineWidth = 2
      c.beginPath()
      c.arc(x, y, 14, 0, Math.PI * 2)
      c.moveTo(x - 22, y)
      c.lineTo(x + 22, y)
      c.moveTo(x, y - 22)
      c.lineTo(x, y + 22)
      c.stroke()
    }
  }
  function pan(dx: number, dy: number) {
    const { scale } = camera.transform(canvas.clientWidth, canvas.clientHeight)
    if (scale) camera.pan(dx / scale, dy / scale)
  }
  return { resize, point, draw, pan }
}
