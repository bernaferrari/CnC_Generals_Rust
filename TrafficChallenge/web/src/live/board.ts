import type { Camera } from "./camera"
import type { World } from "./engine"

export const colors = ["#ff834c", "#64b7ff", "#66e3bc", "#cca1ff"]
export type Point = { x: number; y: number }

function landscape(w: World) {
  const map = document.createElement("canvas")
  map.width = w.width * 2
  map.height = w.height * 2
  const c = map.getContext("2d")!
  c.scale(2, 2)
  c.fillStyle = "#202a32"
  c.fillRect(0, 0, w.width, w.height)
  const side = w.cell
  c.fillStyle = "#303e48"
  for (let i = 0; i < w.cols; i += 4) c.fillRect(i * side, 0, 1, w.height)
  for (let j = 0; j < w.rows; j += 4) c.fillRect(0, j * side, w.width, 1)
  // Paint the terrain once, outlining only exposed edges of solid tiles.
  for (let j = 0; j < w.rows; j++)
    for (let i = 0; i < w.cols; i++) {
      const n = j * w.cols + i
      if (!w.walls[n]) continue
      const x = i * side,
        y = j * side
      c.fillStyle = "#0f151c"
      c.fillRect(x, y, side, side)
      c.fillStyle = "#27333d"
      c.fillRect(x + 1, y + 1, 1, 1)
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
  function draw(tick: number, group: number, cursor: Point | null) {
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
      c.lineWidth = selected ? 1.8 : 1.1
      c.globalAlpha = selected ? 0.94 : 0.52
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
    for (const a of w.units) {
      const l = a.halfLength,
        b = a.halfWidth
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
      if (a.kind === "infantry") {
        c.fillStyle = color
        c.beginPath()
        c.arc(0, 0, l, 0, Math.PI * 2)
        c.fill()
      } else {
        c.fillStyle = "#05080c99"
        c.fillRect(-l - 1, -b + 1, l * 2 + 2, b * 2 + 2)
        c.fillStyle = color
        c.fillRect(-l, -b, 2 * l, 2 * b)
        c.fillStyle = "#111c26aa"
        if (a.kind !== "car") {
          const tread = b * 0.3
          c.fillRect(-l, -b + 1, 2 * l, tread)
          c.fillRect(-l, b - 1 - tread, 2 * l, tread)
          c.fillRect(-l * 0.5, -b * 0.54, l * 0.85, b * 1.08)
          c.fillStyle = "#ffe6c5"
          c.fillRect(0, -tread / 2, l * 1.25, tread)
        } else {
          c.fillRect(0, -b * 0.8, l * 0.46, b * 1.6)
          c.fillRect(-l * 0.7, -b * 0.8, l * 0.26, b * 1.6)
          c.fillStyle = "#fffbdd"
          c.fillRect(l - 2, -b + 1, 2, 3)
          c.fillRect(l - 2, b - 4, 2, 3)
        }
      }
      c.restore()
    }
    if (cursor) {
      const { x, y } = cursor
      c.strokeStyle = colors[group]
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
