import { Camera } from "./camera"
import { board, type Point } from "./board"
import type { World } from "./engine"

export function session(
  container: HTMLElement,
  worlds: World[],
  onUpdate: (tick: number, end: number) => void,
) {
  const [world] = worlds
  const camera = new Camera(world.width, world.height)
  const canvases = container.querySelectorAll("canvas")
  const views = worlds.map((w, i) => board(canvases[i], w, camera))
  const solo = views.length === 1
  let tick = 0,
    end = world.duration,
    group = 0,
    rate = 1,
    cursor: Point | null = null
  let paused = true,
    visible = false,
    frame = 0,
    previous = 0,
    accumulated = 0
  const paint = () => views.forEach((view) => view.draw(tick, solo ? group : -1, cursor))
  function loop(now: number) {
    // Cap catch-up work after scheduling delays, never change the physics step.
    if (previous) accumulated += (Math.min(100, now - previous) * rate * world.hz) / 1000
    previous = now
    const steps = Math.min(8, end - tick, Math.floor(accumulated))
    if (steps > 0) {
      accumulated -= steps
      const last = tick
      for (const runner of worlds) tick = runner.advance(steps)
      paint()
      if (tick === end || Math.floor(last / 6) !== Math.floor(tick / 6)) onUpdate(tick, end)
    }
    frame = tick < end ? requestAnimationFrame(loop) : 0
  }
  function resume() {
    cancelAnimationFrame(frame)
    previous = 0
    if (!paused && visible && !document.hidden && tick < end) frame = requestAnimationFrame(loop)
  }
  const observer = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting
    resume()
  })
  observer.observe(container)
  document.addEventListener("visibilitychange", resume)
  const resize = new ResizeObserver(() => {
    views.forEach((view) => view.resize())
    paint()
  })
  canvases.forEach((canvas) => resize.observe(canvas))
  paint()
  function order(p: Point) {
    if (!solo) return
    cursor = p
    const accepted = world.order(group, p.x, p.y)
    if (accepted) {
      if (tick === end) paused = true
      world.advance(0)
      end = tick + world.duration
      onUpdate(tick, end)
      resume()
    }
    paint()
    return accepted
  }
  return {
    reverse: world.reverse,
    select(id: number) {
      group = id
      cursor = null
      paint()
    },
    play(value: boolean) {
      paused = !value
      resume()
      onUpdate(tick, end)
    },
    speed(value: number) {
      rate = value
    },
    click(x: number, y: number) {
      return order(views[0].point(x, y))
    },
    zoom(value: number) {
      camera.setZoom(value)
      paint()
    },
    pan(i: number, dx: number, dy: number) {
      views[i].pan(dx, dy)
      paint()
    },
    move(x: number, y: number) {
      if (!solo) return
      const p = cursor ?? camera
      cursor = {
        x: Math.max(0, Math.min(world.width, p.x + x * world.cell)),
        y: Math.max(0, Math.min(world.height, p.y + y * world.cell)),
      }
      camera.pan(camera.x - cursor.x, camera.y - cursor.y)
      paint()
    },
    confirm() {
      return order(cursor ?? camera)
    },
    close() {
      cancelAnimationFrame(frame)
      observer.disconnect()
      resize.disconnect()
      document.removeEventListener("visibilitychange", resume)
      worlds.forEach((w) => w.close())
    },
  }
}
