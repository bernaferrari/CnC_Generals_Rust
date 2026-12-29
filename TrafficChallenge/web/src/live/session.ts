import { board, type Point } from "./board"
import type { World } from "./engine"

export function session(
  canvas: HTMLCanvasElement,
  world: World,
  onUpdate: (tick: number, end: number) => void,
) {
  const view = board(canvas, world)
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
  const paint = () => view.draw(tick, group, cursor)
  function loop(now: number) {
    // Cap catch-up work after scheduling delays, never change the physics step.
    if (previous) accumulated += (Math.min(100, now - previous) * rate * world.hz) / 1000
    previous = now
    const steps = Math.min(8, end - tick, Math.floor(accumulated))
    if (steps > 0) {
      accumulated -= steps
      const last = tick
      tick = world.advance(steps)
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
  observer.observe(canvas)
  document.addEventListener("visibilitychange", resume)
  const resize = new ResizeObserver(() => {
    view.resize()
    paint()
  })
  resize.observe(canvas)
  paint()
  function order(p: Point) {
    cursor = p
    const accepted = world.order(group, p.x, p.y)
    if (accepted) {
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
      return order(view.point(x, y))
    },
    move(x: number, y: number) {
      const p = cursor ?? { x: world.width / 2, y: world.height / 2 }
      cursor = {
        x: Math.max(0, Math.min(world.width, p.x + x * world.cell)),
        y: Math.max(0, Math.min(world.height, p.y + y * world.cell)),
      }
      paint()
    },
    confirm() {
      return order(cursor ?? { x: world.width / 2, y: world.height / 2 })
    },
    close() {
      cancelAnimationFrame(frame)
      observer.disconnect()
      resize.disconnect()
      document.removeEventListener("visibilitychange", resume)
      world.close()
    },
  }
}
