import { useState, useEffect } from "react"
import { colors } from "./units"
import { Minus, Plus, Scan, Flag, ArrowRight, MousePointer2, Move, LockKeyhole } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Tooltip } from "@/components/ui/tooltip"
import { cn } from "@/lib/utils"
import { courses } from "./courses"
import { policies } from "./Selectors"
import { MapCanvas } from "./MapCanvas"
import { Squads } from "./Squads"
import { Playback, type Preferences } from "./Playback"
import { useRace } from "./useRace"

type Props = {
  course: number
  planner: number
  rival: number | null
  expanded: boolean
  markEdited: () => void
  restart: () => void
  next: () => void
  preferences: Preferences
  update: (prefs: Preferences) => void
}
export function Match({
  course,
  planner,
  rival,
  expanded,
  restart,
  markEdited,
  next,
  preferences,
  update,
}: Props) {
  const { maps, game, groups, results, failed, playing, setPlaying } = useRace(
    course,
    planner,
    rival,
    preferences,
  )
  const [group, setGroup] = useState(0)
  const [zoom, setZoom] = useState(1)
  const [notice, setNotice] = useState("")
  const [stats, other] = results
  const finished = !!stats && stats.tick === stats.end
  const paired = rival !== null
  const total = courses[course].count
  const policy = policies[planner]
  useEffect(() => {
    if (!notice) return
    const hide = setTimeout(() => setNotice(""), 2700)
    return () => clearTimeout(hide)
  }, [notice])
  function toggle() {
    if (!stats || stats.target !== undefined) return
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
    if (ok) markEdited()
    if (ok && finished) {
      setPlaying(false)
      update({ ...preferences, playing: false })
    }
    setNotice(
      ok
        ? "Orders sent to squad " +
            (group + 1) +
            (playing && !finished ? "." : " · Press Play to move.")
        : "The squad needs more room. Choose open ground.",
    )
  }
  function magnify(value: number) {
    if (!game.current) return
    const z = Math.min(4, Math.max(1, value))
    game.current.zoom(z)
    setZoom(z)
  }
  function result() {
    if (!paired)
      return stats.settled === total
        ? "All units settled in " + (stats.settledAt / stats.hz).toFixed(2) + " s"
        : stats.settled + " of " + total + " settled · " + stats.stuck + " stuck"
    const diff = stats.settled - other.settled
    if (stats.settledAt && other.settledAt && stats.settledAt !== other.settledAt) {
      const delta = other.settledAt - stats.settledAt
      return (
        policies[delta > 0 ? planner : rival].title +
        " settled all " +
        total +
        " units " +
        (Math.abs(delta) / stats.hz).toFixed(2) +
        " s earlier"
      )
    }
    if (!diff) return "Tie · " + stats.settled + " settled each"
    return (
      policies[diff > 0 ? planner : rival].title +
      " settled " +
      Math.abs(diff) +
      " more " +
      (Math.abs(diff) === 1 ? "unit" : "units")
    )
  }
  return (
    <div
      className={cn(
        "grid overflow-clip rounded-2xl border bg-[#12161c]",
        !paired && "lg:grid-cols-[1fr_282px]",
      )}
    >
      <div className="flex min-w-0 flex-col">
        <div className="flex items-center justify-between gap-1 border-b pr-1 pl-3">
          <span className="inline-flex items-center gap-2 text-xs text-[#c8d1dd] sm:text-sm">
            {zoom > 1 ? (
              <>
                <Move className="size-4" />
                Drag to pan
              </>
            ) : paired ? (
              <>
                <LockKeyhole className="text-muted-foreground size-4" />
                Original orders
              </>
            ) : (
              <>
                <MousePointer2 className="size-4" style={{ color: colors[group] }} />
                <span>
                  <span className="max-[390px]:hidden">Choose a target for </span>
                  <span className="min-[391px]:hidden">Move </span>squad {group + 1}
                </span>
              </>
            )}
          </span>
          <div className="text-muted-foreground flex items-center">
            <Tooltip content="Zoom out">
              <Button
                disabled={!stats || zoom === 1}
                size="icon-lg"
                variant="ghost"
                aria-label="Zoom out"
                onClick={() => magnify(zoom / 2)}
              >
                <Minus />
              </Button>
            </Tooltip>
            <Tooltip content="Fit map">
              <Button
                disabled={!stats}
                className="px-2 font-mono text-xs text-[#c4cdda]"
                variant="ghost"
                aria-label="Fit map"
                onClick={() => magnify(1)}
              >
                <Scan />
                {zoom}×
              </Button>
            </Tooltip>
            <Tooltip content="Zoom in">
              <Button
                disabled={!stats || zoom === 4}
                size="icon-lg"
                variant="ghost"
                aria-label="Zoom in"
                onClick={() => magnify(zoom * 2)}
              >
                <Plus />
              </Button>
            </Tooltip>
          </div>
        </div>
        <div
          ref={maps}
          aria-busy={stats?.target !== undefined}
          className={cn(
            "relative grid flex-1 bg-[#10151b] bg-[repeating-linear-gradient(135deg,transparent,transparent_6px,#ffffff05_6px,#ffffff05_7px)]",
            paired && "divide-y md:grid-cols-2 md:divide-x md:divide-y-0",
          )}
        >
          {(paired ? [planner, rival] : [planner]).map((id, i) => {
            const { title, color, icon: Icon } = policies[id]
            const info = results[i]
            return (
              <div key={id} className="grid min-w-0 content-center">
                {paired && (
                  <div className="flex items-center gap-3 border-b bg-[#191e25] px-3 py-2 text-xs sm:text-sm">
                    <span className="mr-auto flex items-center gap-2 font-semibold">
                      <Icon className="size-4" style={{ color }} />
                      {title}
                    </span>
                    <span className="text-emerald-300">
                      {info?.settled ?? 0}/{total} settled
                    </span>
                    <span className={info?.stuck ? "text-[#ff818a]" : "text-muted-foreground"}>
                      {info?.settledAt
                        ? (info.settledAt / info.hz).toFixed(2) + " s"
                        : (info?.stuck ?? 0) + " stuck"}
                    </span>
                  </div>
                )}
                <MapCanvas
                  name={title}
                  paired={paired}
                  expanded={expanded}
                  square={courses[course].id === "intersection"}
                  zoom={zoom}
                  setZoom={magnify}
                  toggle={toggle}
                  hover={(x, y) => game.current?.hover(x, y)}
                  leave={() => game.current?.leave()}
                  order={(x, y) => feedback(game.current?.click(x, y))}
                  confirm={() => feedback(game.current?.confirm())}
                  move={(x, y) => game.current?.move(x, y)}
                  pan={(x, y) => game.current?.pan(i, x, y)}
                />
              </div>
            )
          })}
          <div
            role="status"
            className="pointer-events-none absolute inset-x-2 bottom-2 flex justify-center"
          >
            {notice && (
              <span className="rounded-lg border border-white/15 bg-[#0a1018]/95 px-3 py-2 text-center text-xs shadow-md sm:text-sm">
                {notice}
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
          stats={stats ?? null}
          paired={paired}
          total={total}
          seek={(tick) => {
            if (!game.current) return
            setNotice("")
            setPlaying(false)
            if (preferences.playing !== false) update({ ...preferences, playing: false })
            game.current.seek(tick)
          }}
          playing={playing}
          toggle={toggle}
          restart={restart}
          speed={preferences.speed}
          changeSpeed={(speed) => {
            game.current?.speed(speed)
            update({ ...preferences, speed })
          }}
        />
        {finished && (
          <div
            role="status"
            className="flex flex-wrap items-center justify-between gap-x-2 border-t border-emerald-300/20 bg-emerald-300/5 pl-3 text-sm"
          >
            <span className="flex items-center gap-2 py-2 font-medium">
              <Flag className="size-4 text-emerald-300" />
              {result()}
            </span>
            <Button variant="ghost" className="text-primary text-xs" onClick={next}>
              Next course <ArrowRight />
            </Button>
          </div>
        )}
      </div>
      {paired ? (
        <p id="order-help" className="text-muted-foreground border-t px-4 py-3 text-sm">
          Both planners follow the original orders on the same clock. Choose Solo to command squads.
        </p>
      ) : (
        <div className="flex flex-col gap-3 border-t bg-[#15191f] p-3 sm:p-4 lg:border-t-0 lg:border-l">
          <Squads
            groups={groups}
            selected={group}
            waiting={stats?.waiting}
            arrivals={stats?.arrivals}
            reversed={stats?.reversed ?? 0}
            reverse={(id, enabled) => {
              markEdited()
              game.current?.reverse(id, enabled)
            }}
            finished={finished || stats?.target !== undefined}
            choose={(id) => {
              setGroup(id)
              game.current?.select(id)
              setNotice("")
            }}
          />
          <div id="order-help" className="space-y-2 text-[13px] leading-relaxed text-[#bbc3ce]">
            <p>
              Rings mark destinations. A red × means the squad won’t fit. Red circles flag stuck
              units.
            </p>
            <p className="text-muted-foreground hidden items-center gap-1.5 text-xs lg:flex">
              <kbd>← ↑ ↓ →</kbd> Aim <kbd className="ml-2">Enter</kbd> Move
            </p>
          </div>
          <div className="text-muted-foreground mt-auto border-t pt-3 text-[13px] leading-relaxed">
            <div className="text-foreground mb-1 flex items-center gap-2 font-semibold">
              <policy.icon className="size-4" style={{ color: policy.color }} />
              {policy.title}
            </div>
            {policy.strategy}
          </div>
        </div>
      )}
    </div>
  )
}
