import type { World } from "./engine"

// Draw the hull once per class and team. Per frame the renderer only needs a
// translation, rotation and one cached bitmap, even at the highest zoom.
type Unit = World["units"][number]
export const colors = ["#ff834c", "#64b7ff", "#66e3bc", "#cca1ff"]

function makeSprite(unit: Unit) {
  const { halfLength: l, halfWidth: b, kind } = unit
  const color = colors[unit.group]
  const canvas = document.createElement("canvas")
  const width = l * 3,
    height = b * 3
  canvas.width = width * 6
  canvas.height = height * 6
  const c = canvas.getContext("2d")!
  c.scale(6, 6)
  c.translate(width / 2, height / 2)
  function box(x: number, y: number, w: number, h: number, r: number, paint: string) {
    c.fillStyle = paint
    c.beginPath()
    c.roundRect(x, y, w, h, r)
    c.fill()
  }
  // Keep a dark rim inside the collision box so adjacent hulls stay legible.
  box(-l, -b, 2 * l, 2 * b, 2, "#0a111b")
  c.scale((l - 0.9) / l, (b - 0.9) / b)
  box(-l, -b, 2 * l, 2 * b, 2, color)
  if (kind === "car") {
    box(-l * 0.76, -b * 0.8, l * 1.3, b * 1.6, 1.4, "#162938")
    box(-l * 0.46, -b * 0.78, l * 0.61, 1.56 * b, 0.6, color)
    for (const y of [-0.66, 0.66]) box(l - 2, b * y - 1.5, 2, 3, 0.5, "#fff1cb")
  } else {
    for (const y of [-b + 0.7, b * 0.63 - 0.7]) {
      box(-l + 0.8, y, 2 * l - 1.6, b * 0.37, 0.8, "#14212d")
      for (let x = -l + 2; x < l - 1; x += 3) box(x, y + 0.35, 1.1, b * 0.37 - 0.7, 0.2, "#617387")
    }
    box(-l * 0.91, -b * 0.51, l * 1.79, b * 1.02, 1.2, "#ffffff35")
    box(-l * 0.9, -b * 0.38, l * 0.28, b * 0.76, 0.3, "#14212d99")
    box(-l * 0.52, -b * 0.54, l * 0.98, b * 1.08, 2.8, "#152231")
    box(-l * 0.42, -b * 0.41, l * 0.74, b * 0.82, 2, color)
    box(-l * 0.25, -b * 0.22, l * 0.28, b * 0.44, 1.2, "#13212dda")
    box(0.11 * l, -b * 0.19, 0.94 * l, b * 0.38, 0.5, "#0a1320")
    box(0.14 * l, -b * 0.15, 0.87 * l, b * 0.24, 0.4, "#fff0cf")
  }
  return { canvas, width, height }
}
export function sprites(units: Unit[]) {
  const cache = new Map<string, ReturnType<typeof makeSprite>>()
  return units.map((a) => {
    if (a.kind === "infantry") return null
    const id = a.kind + a.group
    const hit = cache.get(id)
    if (hit) return hit
    const sprite = makeSprite(a)
    cache.set(id, sprite)
    return sprite
  })
}
