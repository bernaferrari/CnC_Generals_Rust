import { Badge } from "@/components/ui/badge"
import { useEffect, useRef, useState } from "react"
import { CourseSelect, PlannerSelect, policies } from "./Selectors"
import { courses, mixedArmor } from "./courses"
import { Squads } from "./Squads"
import { Playback, type Preferences, type Stats } from "./Playback"
import { cn } from "@/lib/utils"
import { session } from "./session"
import type { World } from "./engine"

const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
}
type Run = ReturnType<typeof session>

function Match({
  course,
  planner,
  restart,
  preferences,
  update,
}: {
  course: number
  planner: number
  restart: () => void
  preferences: Preferences
  update: (prefs: Preferences) => void
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const game = useRef<Run | null>(null)
  const [groups, setGroups] = useState<World["groups"]>([])
  const [group, setGroup] = useState(0)
  const initial = useRef(preferences).current
  const [playing, setPlaying] = useState(false)
  const [stats, setStats] = useState<Stats | null>(null)
  const [notice, setNotice] = useState("")
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    if (!notice) return
    const hide = window.setTimeout(() => setNotice(""), 2700)
    return () => window.clearTimeout(hide)
  }, [notice])
  const finished = stats !== null && stats.tick === stats.end
  useEffect(() => {
    let cancelled = false
    const near = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return
        near.disconnect()
        import("./engine")
          .then(({ open }) => open(course, planner))
          .then((world) => {
            if (cancelled) {
              world.close()
              return
            }
            setGroups(world.groups)
            game.current = session(canvas.current!, world, (tick, end) => {
              let settled = 0,
                stuck = 0
              const waiting = new Set<number>()
              for (const a of world.units) {
                if (a.status === 1) settled++
                if (a.status === 2) stuck++
                if (a.status === 3) waiting.add(a.group)
              }
              setStats({ tick, end, hz: world.hz, settled, stuck, waiting })
            })
            game.current.speed(initial.speed)
            const autoplay =
              initial.playing ?? !matchMedia("(prefers-reduced-motion: reduce)").matches
            game.current.play(autoplay)
            setPlaying(autoplay)
          })
          .catch(() => {
            if (!cancelled) setFailed(true)
          })
      },
      { rootMargin: "320px" },
    )
    near.observe(canvas.current!)
    return () => {
      cancelled = true
      near.disconnect()
      game.current?.close()
      game.current = null
    }
  }, [course, planner, initial])
  function toggle() {
    if (finished) {
      update({ ...preferences, playing: true })
      restart()
      return
    }
    setNotice("")
    game.current?.play(!playing)
    setPlaying(!playing)
    update({ ...preferences, playing: !playing })
  }
  function feedback(ok: boolean | undefined) {
    if (ok === undefined) return
    setNotice(
      ok
        ? "New posts assigned to squad " + (group + 1) + (playing ? "." : ". Press Play to move.")
        : "The squad needs more room. Choose open ground.",
    )
  }
  const total = groups.reduce((n, g) => n + g.count, 0)
  const policy = policies[planner]
  return (
    <div className="grid overflow-hidden rounded-2xl border bg-[#12161c] lg:grid-cols-[1fr_300px]">
      <div className="flex min-w-0 flex-col">
        <div className="relative grid flex-1 items-center bg-[#10151b] bg-[repeating-linear-gradient(135deg,transparent,transparent_6px,#ffffff05_6px,#ffffff05_7px)]">
          <canvas
            ref={canvas}
            tabIndex={0}
            aria-label="Live traffic map"
            aria-describedby="order-help"
            className={cn(
              "block max-h-[560px] w-full cursor-crosshair focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-white lg:max-h-[clamp(340px,calc(100svh-282px),560px)]",
              courses[course].id === "intersection"
                ? "aspect-square lg:aspect-[16/10]"
                : "aspect-[16/10]",
            )}
            onClick={(e) => feedback(game.current?.click(e.clientX, e.clientY))}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault()
                feedback(game.current?.confirm())
              } else if (e.key === " " && stats) {
                e.preventDefault()
                toggle()
              } else if (Object.hasOwn(arrows, e.key)) {
                e.preventDefault()
                game.current?.move(...arrows[e.key])
              }
            }}
          />
          <div
            role="status"
            className="pointer-events-none absolute inset-x-2 bottom-2 flex justify-center"
          >
            {(notice || finished) && (
              <span className="rounded-lg border border-white/15 bg-[#0a1018]/95 px-3 py-2 text-center text-xs shadow-md sm:text-sm">
                {notice || "Time’s up. Try another planner or issue a new order."}
              </span>
            )}
          </div>
          {!stats && (
            <div className="text-muted-foreground absolute inset-0 grid place-items-center p-4 text-center text-sm">
              {failed
                ? "Live simulation unavailable. Try a recorded replay below."
                : "Loading simulation…"}
            </div>
          )}
        </div>
        <Playback
          stats={stats}
          total={total}
          playing={playing}
          toggle={toggle}
          restart={restart}
          speed={preferences.speed}
          changeSpeed={(speed) => {
            game.current?.speed(speed)
            update({ ...preferences, speed })
          }}
        />
      </div>
      <div className="flex flex-col gap-4 border-t bg-[#15191f] p-4 sm:p-5 lg:border-t-0 lg:border-l">
        <Squads
          groups={groups}
          selected={group}
          waiting={stats?.waiting}
          reverse={(id, enabled) => game.current?.reverse(id, enabled)}
          finished={finished}
          choose={(id) => {
            setGroup(id)
            game.current?.select(id)
            setNotice("")
          }}
        />
        <div id="order-help" className="space-y-2 text-sm leading-relaxed text-[#bbc3ce]">
          <p>
            Choose a squad and tap the map to move it. Rings mark destinations. Red outlines flag
            stuck units.
          </p>
          <p className="text-muted-foreground hidden items-center gap-1.5 text-xs lg:flex">
            <kbd>← ↑ ↓ →</kbd> Aim <kbd className="ml-2">Enter</kbd> Move
          </p>
        </div>
        <div className="text-muted-foreground mt-auto border-t pt-3 text-sm leading-relaxed">
          <div className="text-foreground mb-1 flex items-center gap-2 font-semibold">
            <policy.icon className="size-4" style={{ color: policy.color }} />
            {policy.title}
          </div>
          {policy.strategy}
        </div>
      </div>
    </div>
  )
}

export function Playground() {
  const [preferences, update] = useState<Preferences>({ speed: 1, playing: null })
  const [course, choose] = useState(mixedArmor)
  const [planner, change] = useState(0)
  const [round, reset] = useState(0)
  return (
    <section id="playground" aria-labelledby="demo-title" className="pt-8 pb-12 lg:pb-16">
      <div className="mb-5 flex flex-wrap items-end justify-between gap-4">
        <div>
          <div className="flex items-center gap-3">
            <h2 id="demo-title" className="section-title">
              Playground
            </h2>
            <Badge variant="success" className="font-mono text-[11px]">
              <span className="size-1.5 rounded-full bg-current" />
              LIVE WASM
            </Badge>
          </div>
          <p className="text-muted-foreground mt-2 max-w-xl text-sm">
            {courses[course].hint ?? "Switch course or planner to start a new unranked run."}
          </p>
        </div>
        <div className="grid w-full grid-cols-[1.13fr_1fr] gap-2 sm:w-96 sm:gap-3">
          <CourseSelect value={course} onChange={choose} />
          <PlannerSelect value={planner} onChange={change} />
        </div>
      </div>
      <Match
        key={[course, planner, round].join("-")}
        preferences={preferences}
        update={update}
        course={course}
        planner={planner}
        restart={() => reset((n) => n + 1)}
      />
    </section>
  )
}
