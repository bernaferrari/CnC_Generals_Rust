import { Pause, Play, RotateCcw, CircleCheck, TriangleAlert } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Slider } from "@/components/ui/slider"
import { useState } from "react"
import { Tooltip } from "@/components/ui/tooltip"
import { SpeedSelect } from "./Selectors"
import { cn } from "@/lib/utils"

export type Stats = {
  target?: number
  reversed: number
  tick: number
  end: number
  hz: number
  settled: number
  settledAt: number
  stuck: number
  waiting: ReadonlySet<number>
  arrivals: ReadonlyMap<number, number>
}
export type Preferences = { speed: number; playing: boolean | null }

function clock(ticks: number, hz: number) {
  const whole = Math.floor(ticks / hz)
  return Math.floor(whole / 60) + ":" + String(whole % 60).padStart(2, "0")
}

export function Playback({
  stats,
  total,
  paired,
  playing,
  toggle,
  restart,
  speed,
  changeSpeed,
  seek,
}: {
  stats: Stats | null
  total: number
  paired: boolean
  playing: boolean
  toggle: () => void
  restart: () => void
  speed: number
  seek: (tick: number) => void
  changeSpeed: (rate: number) => void
}) {
  const [hover, setHover] = useState<number | null>(null)
  const tick = stats?.target ?? stats?.tick ?? 0
  const end = stats?.end ?? 1
  const time = (value: number) => clock(value, stats?.hz ?? 30)
  const finished = stats && tick === end
  const action = finished ? "Run again" : playing ? "Pause" : "Play"
  return (
    <div className="bottom-0 z-[1] bg-[#12161c] max-md:sticky">
      <div className="flex items-center gap-3 border-t px-3 font-mono text-xs sm:px-4">
        <span>{time(tick)}</span>
        <div
          className="relative min-w-0 flex-1"
          onPointerMove={(e) => {
            if (e.pointerType !== "mouse" || !stats) return
            const rect = e.currentTarget.getBoundingClientRect()
            setHover(Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width)))
          }}
          onPointerLeave={() => setHover(null)}
        >
          <Slider
            className={playing && !finished ? "timeline-playing" : undefined}
            label="Simulation time"
            format={time}
            disabled={!stats}
            min={0}
            max={end}
            value={tick}
            step={1}
            largeStep={stats?.hz ?? 30}
            onValueChange={seek}
          />
          {hover !== null && (
            <span
              aria-hidden
              className="bg-popover pointer-events-none absolute bottom-[calc(100%-3px)] -translate-x-1/2 rounded-md border px-2 py-1 shadow-md"
              style={{ left: hover * 100 + "%" }}
            >
              {time(Math.round(end * hover))}
            </span>
          )}
        </div>
        <span className="text-muted-foreground">{time(end)}</span>
      </div>
      <div className="flex flex-wrap items-center gap-x-1.5 gap-y-1.5 px-2.5 pb-2.5 sm:gap-2 sm:px-4">
        <Tooltip content={action + " · Space on map"}>
          <Button
            disabled={!stats || stats.target !== undefined}
            onClick={toggle}
            aria-label={action}
            className="h-11 min-w-24 gap-2 px-3"
          >
            {playing && !finished ? (
              <Pause fill="currentColor" />
            ) : finished ? (
              <RotateCcw />
            ) : (
              <Play className="translate-x-px" fill="currentColor" />
            )}
            <span>{action}</span>
          </Button>
        </Tooltip>
        {!finished && (
          <Tooltip content="Restart with the original orders">
            <Button variant="ghost" size="icon-lg" aria-label="Restart" onClick={restart}>
              <RotateCcw className="size-[18px]" />
            </Button>
          </Tooltip>
        )}
        <SpeedSelect value={speed} disabled={!stats} onChange={changeSpeed} />
        {!paired && (
          <div className="flex items-center gap-4 font-mono text-xs max-sm:w-full max-sm:justify-between max-sm:border-t max-sm:px-1 max-sm:pt-2 sm:ml-auto lg:gap-3 xl:text-sm">
            <span className="inline-flex items-center gap-1.5 text-emerald-300">
              <CircleCheck className="size-4" />
              {stats ? stats.settled + "/" + total : "—"}
              <span className="font-sans">settled</span>
            </span>
            <span
              className={cn(
                "inline-flex items-center gap-1.5",
                stats?.stuck ? "text-[#ff818a]" : "text-muted-foreground",
              )}
            >
              <TriangleAlert className="size-4" />
              {stats?.stuck ?? "—"}
              <span className="font-sans">stuck</span>
            </span>
          </div>
        )}
      </div>
    </div>
  )
}
