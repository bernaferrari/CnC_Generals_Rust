import { Pause, Play, RotateCcw, CircleCheck, TriangleAlert } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Progress } from "@/components/ui/progress"
import { Tooltip } from "@/components/ui/tooltip"
import { SpeedSelect } from "./Selectors"
import { cn } from "@/lib/utils"

export type Stats = {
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
}: {
  stats: Stats | null
  total: number
  paired: boolean
  playing: boolean
  toggle: () => void
  restart: () => void
  speed: number
  changeSpeed: (rate: number) => void
}) {
  const finished = stats && stats.tick === stats.end
  const action = finished ? "Run again" : playing ? "Pause" : "Play"
  return (
    <div className="bottom-0 z-[1] bg-[#12161c] max-md:sticky">
      <Progress value={stats ? (stats.tick / stats.end) * 100 : 0} label="Run progress" />
      <div className="flex flex-wrap items-center gap-x-1.5 gap-y-1.5 p-2.5 sm:gap-2 sm:px-4">
        <Tooltip content={action + " · Space on map"}>
          <Button
            disabled={!stats}
            onClick={toggle}
            aria-label={action}
            className="h-11 gap-2 px-3 max-sm:size-11 sm:min-w-24"
          >
            {playing && !finished ? (
              <Pause fill="currentColor" />
            ) : finished ? (
              <RotateCcw />
            ) : (
              <Play className="translate-x-px" fill="currentColor" />
            )}
            <span className="max-sm:hidden">{action}</span>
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
        <span className="text-muted-foreground ml-auto font-mono text-xs sm:ml-2">
          <span className="text-foreground">{stats ? clock(stats.tick, stats.hz) : "0:00"}</span>
          <span className="max-[345px]:hidden">
            {" "}
            / {stats ? clock(stats.end, stats.hz) : "0:00"}
          </span>
        </span>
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
