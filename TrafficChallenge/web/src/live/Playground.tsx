import { useEffect, useRef, useState } from "react"
import { Pause, Play, RotateCcw, Crosshair } from "lucide-react"
import { Button } from "../components/ui/button"
import { cn } from "@/lib/utils"
import { colors } from "./board"
import { session } from "./session"
import type { World } from "./engine"

const courses = ["Single gate", "Intersection", "Island bypass", "Evacuation", "Open field"]
const planners = ["Starter", "Hybrid", "Flow", "Direct"]
const hints = [
  "Reserves lanes and steers around nearby units.",
  "Chooses a strategy from the starting layout and traffic.",
  "Follows a shared route toward each squad’s destination.",
  "Heads straight for each post, even when a wall blocks the way.",
]
const kinds = ["tanks", "cars", "infantry"]
const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
}
const choice = "min-h-10 cursor-pointer rounded-lg border bg-[#181d24] px-3 text-sm font-medium"
type Stats = { tick: number; end: number; hz: number; settled: number; stuck: number }
type Run = ReturnType<typeof session>

function Match({
  course,
  planner,
  restart,
}: {
  course: number
  planner: number
  restart: () => void
}) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const game = useRef<Run | null>(null)
  const [groups, setGroups] = useState<World["groups"]>([])
  const [group, setGroup] = useState(0)
  const [speed, setSpeed] = useState(1)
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
              for (const a of world.units) {
                if (a.status === 1) settled++
                if (a.status === 2) stuck++
              }
              setStats({ tick, end, hz: world.hz, settled, stuck })
            })
            const autoplay = !matchMedia("(prefers-reduced-motion: reduce)").matches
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
  }, [course, planner])
  function toggle() {
    if (finished) {
      restart()
      return
    }
    setNotice("")
    game.current?.play(!playing)
    setPlaying(!playing)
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
  const action = finished ? "Run again" : playing ? "Pause" : "Play"
  return (
    <div className="grid overflow-hidden rounded-2xl border bg-[#12161c] lg:grid-cols-[1fr_300px]">
      <div className="min-w-0">
        <div className="relative bg-[#10151b] bg-[repeating-linear-gradient(135deg,transparent,transparent_6px,#ffffff05_6px,#ffffff05_7px)]">
          <canvas
            ref={canvas}
            tabIndex={0}
            aria-label="Live traffic map"
            aria-describedby="order-help"
            className={cn(
              "block max-h-[560px] w-full cursor-crosshair focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-white lg:max-h-[clamp(340px,calc(100svh-282px),560px)]",
              course === 1 ? "aspect-square lg:aspect-[16/10]" : "aspect-[16/10]",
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
        <div className="flex min-h-16 flex-wrap items-center gap-1 border-t px-2 py-2 sm:gap-3 sm:px-4">
          <Button
            disabled={!stats}
            onClick={toggle}
            aria-label={action}
            className="h-10 gap-2 px-3"
          >
            {playing && !finished ? <Pause fill="currentColor" /> : <Play fill="currentColor" />}
            <span className="max-[480px]:hidden">{action}</span>
          </Button>
          <Button
            variant="ghost"
            className="size-10"
            title="Restart"
            aria-label="Restart"
            onClick={restart}
          >
            <RotateCcw />
          </Button>
          <select
            disabled={!stats}
            aria-label="Simulation speed"
            className={cn(choice, "px-1.5 font-mono text-xs")}
            value={speed}
            onChange={(e) => {
              const rate = Number(e.target.value)
              setSpeed(rate)
              game.current?.speed(rate)
            }}
          >
            {[0.5, 1, 2, 4].map((s) => (
              <option key={s} value={s}>
                {s}×
              </option>
            ))}
          </select>
          <div className="ml-auto flex items-center gap-3 pr-1 font-mono text-xs sm:gap-6 sm:text-sm">
            <span className="text-muted-foreground max-sm:hidden">
              {stats
                ? (stats.tick / stats.hz).toFixed(1) +
                  " / " +
                  (stats.end / stats.hz).toFixed(1) +
                  " s"
                : "—"}
            </span>
            <span className="text-[#79dfb2]">
              {stats ? stats.settled + "/" + total : "—"} <span className="font-sans">settled</span>
            </span>
            <span className={stats?.stuck ? "text-[#ff7580]" : "text-muted-foreground"}>
              {stats?.stuck ?? "—"} <span className="font-sans">stuck</span>
            </span>
          </div>
        </div>
      </div>
      <div className="flex flex-col gap-3 border-t bg-[#15191f] p-4 sm:p-5 lg:border-t-0 lg:border-l">
        <div>
          <div className="label mb-2">Command squad</div>
          <div className="grid grid-cols-2 gap-1.5 lg:grid-cols-1">
            {groups.map((g) => (
              <button
                key={g.id}
                aria-label={`Squad ${g.id + 1}, ${g.count} ${kinds[g.kind]}`}
                aria-pressed={group === g.id}
                onClick={() => {
                  setGroup(g.id)
                  game.current?.select(g.id)
                  setNotice("")
                }}
                className="flex min-h-11 items-center gap-2 rounded-lg border bg-[#101419] px-2.5 text-left text-sm aria-pressed:bg-white/5 max-[400px]:text-xs"
                style={{ borderColor: g.id === group ? colors[g.id] : undefined }}
              >
                <span
                  className="grid size-5 shrink-0 place-items-center rounded font-mono text-xs font-bold text-black"
                  style={{ backgroundColor: colors[g.id] }}
                >
                  {g.id + 1}
                </span>
                <span>
                  {g.count} {kinds[g.kind]}
                </span>
                {g.id === group && (
                  <Crosshair
                    className="ml-auto size-4 max-[400px]:hidden"
                    style={{ color: colors[g.id] }}
                  />
                )}
              </button>
            ))}
          </div>
        </div>
        <div id="order-help" className="space-y-2 text-sm leading-relaxed text-[#bbc3ce]">
          <p>
            Pick a squad, then tap the map to move it. Rings mark its posts. Red outlines flag stuck
            units.
          </p>
          <p className="text-muted-foreground hidden text-xs lg:block">
            On the map, use arrows to aim and Enter to send.
          </p>
        </div>

        <div className="text-muted-foreground mt-auto border-t pt-3 text-sm leading-relaxed">
          <strong className="text-foreground">{planners[planner]}</strong> · {hints[planner]}
        </div>
      </div>
    </div>
  )
}

export function Playground() {
  const [course, choose] = useState(0)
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
            <span className="flex items-center gap-1.5 rounded border border-emerald-400/20 bg-emerald-400/5 px-2 py-1 font-mono text-[11px] text-emerald-300">
              <span className="size-1.5 rounded-full bg-current" />
              LIVE WASM
            </span>
          </div>
          <p className="text-muted-foreground mt-2 text-sm">
            Unranked simulation. Switch courses or planners to start a fresh run.
          </p>
        </div>
        <div className="grid grid-cols-2 gap-3 max-sm:w-full">
          <label className="grid gap-1.5">
            <span className="label">Course</span>
            <select
              className={cn(choice, "min-w-0")}
              value={course}
              onChange={(e) => choose(Number(e.target.value))}
            >
              {courses.map((v, i) => (
                <option key={v} value={i}>
                  {v}
                </option>
              ))}
            </select>
          </label>
          <label className="grid gap-1.5">
            <span className="label">Planner</span>
            <select
              className={cn(choice, "min-w-0")}
              value={planner}
              onChange={(e) => change(Number(e.target.value))}
            >
              {planners.map((v, i) => (
                <option key={v} value={i}>
                  {v}
                </option>
              ))}
            </select>
          </label>
        </div>
      </div>
      <Match
        key={[course, planner, round].join("-")}
        course={course}
        planner={planner}
        restart={() => reset((n) => n + 1)}
      />
    </section>
  )
}
