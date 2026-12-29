import { Camera } from "./camera"
import { board, type Point } from "./board"
import type { World } from "./engine"

export function session(
  container: HTMLElement,
  worlds: World[],
  onUpdate: (tick: number, end: number, target?: number) => void,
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
    cursor: Point | null = null,
    preview: Float32Array | null = null,
    pointer = false
  let hoverFrame = 0,
    scrubFrame = 0,
    target = 0
  let paused = true,
    visible = false,
    frame = 0,
    previous = 0,
    accumulated = 0
  const paint = () => views.forEach((view) => view.draw(tick, solo ? group : -1, cursor, preview))
  function loop(now: number) {
    // Cap catch-up work after scheduling delays, never change the physics step.
    if (previous)
      accumulated = Math.min(
        8,
        accumulated + (Math.min(100, now - previous) * rate * world.hz) / 1000,
      )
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
  function clearAim() {
    cancelAnimationFrame(hoverFrame)
    hoverFrame = 0
    cursor = null
    preview = null
    pointer = false
  }
  function aim(p: Point, mouse: boolean) {
    pointer = mouse
    preview = world.aim(group, p.x, p.y)
    cursor = preview ? p : null
    paint()
  }
  // Coalesce drag events and limit re-simulation work on crowded courses.
  // Both maps always paint the same tick, even if the seek spans several frames.
  function scrub() {
    const deadline = performance.now() + 7
    do {
      const stop = Math.min(target, (target < tick ? 0 : tick) + 32)
      for (const runner of worlds) tick = runner.seek(stop)
    } while (tick < target && performance.now() < deadline)
    scrubFrame = tick < target ? requestAnimationFrame(scrub) : 0
    if (!scrubFrame) {
      paint()
      onUpdate(tick, end)
    }
  }
  function order(p: Point) {
    if (!solo || scrubFrame) return
    clearAim()
    const accepted = world.order(group, p.x, p.y)
    if (accepted) {
      if (tick === end) paused = true
      world.advance(0)
      end = world.end
      onUpdate(tick, end)
      resume()
      paint()
    } else aim(p, false)
    return accepted
  }
  return {
    reverse(id: number, enabled: boolean) {
      if (scrubFrame) return
      world.reverse(id, enabled)
      end = world.end
      onUpdate(tick, end)
    },
    seek(value: number) {
      paused = true
      resume()
      clearAim()
      accumulated = 0
      target = Math.round(Math.max(0, Math.min(value, end)))
      if (!scrubFrame) scrubFrame = requestAnimationFrame(scrub)
      onUpdate(tick, end, target)
    },
    select(id: number) {
      group = id
      clearAim()
      paint()
    },
    play(value: boolean) {
      if (scrubFrame) return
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
    hover(x: number, y: number) {
      if (!solo) return
      cancelAnimationFrame(hoverFrame)
      hoverFrame = requestAnimationFrame(() => {
        hoverFrame = 0
        aim(views[0].point(x, y), true)
      })
    },
    leave() {
      if (pointer || hoverFrame) {
        clearAim()
        paint()
      }
    },
    zoom(value: number) {
      clearAim()
      camera.setZoom(value)
      paint()
    },
    pan(i: number, dx: number, dy: number) {
      clearAim()
      views[i].pan(dx, dy)
      paint()
    },
    move(x: number, y: number) {
      if (!solo) return
      cancelAnimationFrame(hoverFrame)
      hoverFrame = 0
      const p = cursor ?? camera
      const target = {
        x: Math.max(0, Math.min(world.width - 1, p.x + x * world.cell)),
        y: Math.max(0, Math.min(world.height - 1, p.y + y * world.cell)),
      }
      camera.pan(camera.x - target.x, camera.y - target.y)
      aim(target, false)
    },
    confirm() {
      return order(cursor ?? camera)
    },
    close() {
      cancelAnimationFrame(scrubFrame)
      cancelAnimationFrame(hoverFrame)
      cancelAnimationFrame(frame)
      observer.disconnect()
      resize.disconnect()
      document.removeEventListener("visibilitychange", resume)
      worlds.forEach((w) => w.close())
    },
  }
}
