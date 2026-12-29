import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Tooltip } from "@/components/ui/tooltip"
import { ShareButton } from "@/components/ShareButton"
import { Columns2, Maximize, Minimize } from "lucide-react"
import { useEffect, useState } from "react"
import { CourseSelect, PlannerSelect, order } from "./Selectors"
import { courses, mixedArmor } from "./courses"
import type { Preferences } from "./Playback"
import { cn } from "@/lib/utils"
import { Match } from "./Match"
import { useExpanded } from "./useExpanded"

export function Playground() {
  const [preferences, update] = useState<Preferences>({ speed: 1, playing: null })
  const [course, choose] = useState(mixedArmor)
  const [planner, change] = useState(0)
  const [rival, compare] = useState<number | null>(null)
  const [round, reset] = useState(0)
  const { expanded, toggle } = useExpanded()
  useEffect(() => {
    const params = new URLSearchParams(location.search)
    if (params.has("replay")) return
    const race = courses.findIndex((c) => c.id === params.get("course"))
    const a = order.findIndex((id) => id === params.get("planner"))
    const b = order.findIndex((id) => id === params.get("vs"))
    if (race >= 0) choose(race)
    const first = Math.max(0, a)
    change(first)
    if (b >= 0 && b !== first) compare(b)
  }, [])
  const paired = rival !== null
  const label = expanded ? "Exit full screen" : "Full screen"
  return (
    <section
      id="playground"
      aria-labelledby="demo-title"
      className={cn(
        "pt-8 pb-12 lg:pb-16",
        expanded &&
          "bg-background fixed inset-0 z-40 overflow-auto overscroll-contain p-3 lg:p-4 lg:pb-4",
      )}
    >
      <div
        className={cn(
          "mb-4 grid gap-3",
          !paired && "lg:grid-cols-[1fr_370px] lg:items-end",
          paired && "xl:grid-cols-[1fr_535px] xl:items-end",
          expanded && "lg:mb-2",
        )}
      >
        <div>
          <div className="flex items-center gap-1 max-[355px]:gap-0">
            <h2 id="demo-title" className="section-title mr-auto max-[355px]:text-2xl sm:mr-2">
              Playground
            </h2>
            <Badge variant="success" className="mr-auto hidden font-mono text-[11px] sm:flex">
              <span className="size-1.5 rounded-full bg-current" />
              LIVE WASM
            </Badge>
            <Button
              variant="outline"
              className="aria-pressed:border-primary/60 aria-pressed:text-primary gap-1.5 px-2.5 text-xs max-[355px]:px-1.5 sm:px-3 sm:text-sm"
              aria-pressed={paired}
              onClick={() => compare(paired ? null : planner === 0 ? 1 : 0)}
            >
              <Columns2 className="max-[400px]:hidden" />
              Compare
            </Button>
            <ShareButton
              section="playground"
              params={{
                course: courses[course].id,
                planner: order[planner],
                ...(paired ? { vs: order[rival] } : {}),
              }}
            />
            <Tooltip content={label}>
              <Button variant="ghost" size="icon-lg" aria-label={label} onClick={toggle}>
                {expanded ? <Minimize /> : <Maximize />}
              </Button>
            </Tooltip>
          </div>
          {!expanded && (
            <p className="text-muted-foreground mt-1 text-sm">
              {courses[course].hint ?? "Switch course or planner to start a new unranked run."}
            </p>
          )}
        </div>
        <div
          className={cn(
            "grid grid-cols-[1.13fr_1fr] gap-2 sm:gap-3",
            paired && "grid-cols-2 sm:grid-cols-3 max-sm:[&>div:first-child]:col-span-2",
            expanded && "[&_.label]:sr-only",
          )}
        >
          <CourseSelect value={course} onChange={choose} />
          <PlannerSelect
            value={planner}
            onChange={(id) => {
              if (id === rival) compare(planner)
              change(id)
            }}
          />
          {paired && (
            <PlannerSelect
              label="Opponent"
              value={rival}
              onChange={(id) => {
                if (id === planner) change(rival)
                compare(id)
              }}
            />
          )}
        </div>
      </div>
      <Match
        key={[course, planner, rival, round].join("-")}
        expanded={expanded}
        course={course}
        planner={planner}
        rival={rival}
        preferences={preferences}
        update={update}
        restart={() => reset((n) => n + 1)}
        next={() => choose((course + 1) % courses.length)}
      />
    </section>
  )
}
