import { useEffect, useRef, useState } from "react"
import type { World } from "./engine"
import type { Preferences, Stats } from "./Playback"
import { session } from "./session"

function snapshot(world: World, tick: number, end: number): Stats {
  let settled = 0,
    stuck = 0
  const waiting = new Set<number>()
  const arrivals = new Map<number, number>()
  for (const a of world.units) {
    if (a.status === 1) {
      settled++
      arrivals.set(a.group, (arrivals.get(a.group) ?? 0) + 1)
    }
    if (a.status === 2) stuck++
    if (a.status === 3) waiting.add(a.group)
  }
  return {
    tick,
    end,
    reversed: world.reversed,
    hz: world.hz,
    settledAt: world.settledAt,
    settled,
    stuck,
    waiting,
    arrivals,
  }
}

export function useRace(
  course: number,
  planner: number,
  rival: number | null,
  preferences: Preferences,
) {
  const maps = useRef<HTMLDivElement>(null)
  const game = useRef<ReturnType<typeof session> | null>(null)
  const [groups, setGroups] = useState<World["groups"]>([])
  const [results, setResults] = useState<Stats[]>([])
  const [playing, setPlaying] = useState(false)
  const [failed, setFailed] = useState(false)
  const initial = useRef(preferences).current
  useEffect(() => {
    let cancelled = false
    const worlds: World[] = []
    async function start() {
      try {
        const { open } = await import("./engine")
        for (const id of rival === null ? [planner] : [planner, rival]) {
          if (cancelled) return
          const world = await open(course, id)
          if (cancelled) {
            world.close()
            return
          }
          worlds.push(world)
        }
        setGroups(worlds[0].groups)
        game.current = session(maps.current!, worlds, (tick, end, target) =>
          setResults(
            target === undefined
              ? worlds.map((w) => snapshot(w, tick, end))
              : (previous) => previous.map((stats) => ({ ...stats, target })),
          ),
        )
        game.current.speed(initial.speed)
        const autoplay = initial.playing ?? !matchMedia("(prefers-reduced-motion: reduce)").matches
        game.current.play(autoplay)
        setPlaying(autoplay)
      } catch {
        if (!cancelled) setFailed(true)
      }
    }
    const near = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return
        near.disconnect()
        void start()
      },
      { rootMargin: "320px" },
    )
    near.observe(maps.current!)
    return () => {
      cancelled = true
      near.disconnect()
      if (game.current) game.current.close()
      else worlds.forEach((w) => w.close())
      game.current = null
    }
  }, [course, planner, rival, initial])
  return { maps, game, groups, results, failed, playing, setPlaying }
}
