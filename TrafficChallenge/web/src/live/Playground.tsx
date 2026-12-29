import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Tooltip } from "@/components/ui/tooltip"
import { ShareButton } from "@/components/ShareButton"
import { ModeButton } from "./ModeButton"
import { Maximize, Minimize } from "lucide-react"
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
  const [edited, mark] = useState(false)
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
  function selectCourse(index: number) {
    if (index !== course) mark(false)
    choose(index)
  }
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
        <div className="grid grid-cols-[1fr_auto] items-center">
          <div className="flex items-center gap-3">
            <h2 id="demo-title" className="section-title max-[355px]:text-[22px]">
              Playground
            </h2>
            <Badge variant="success" className="mr-auto hidden font-mono text-[11px] sm:flex">
              <span className="size-1.5 rounded-full bg-current" />
              UNRANKED
            </Badge>
          </div>
          <div
            className={cn(
              "flex items-center gap-1 max-[355px]:gap-0",
              !expanded && (paired ? "xl:row-span-2 xl:self-end" : "lg:row-span-2 lg:self-end"),
            )}
          >
            <ModeButton
              edited={edited}
              paired={paired}
              toggle={() => {
                mark(false)
                compare(paired ? null : planner === 0 ? 1 : 0)
              }}
            />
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
            <p
              className={cn(
                "text-muted-foreground col-span-full mt-1 text-sm",
                paired ? "xl:col-span-1" : "lg:col-span-1",
              )}
            >
              <span className="text-emerald-300 sm:hidden">Unranked · </span>
              {courses[course].hint}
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
          <CourseSelect value={course} onChange={selectCourse} />
          <PlannerSelect
            value={planner}
            onChange={(id) => {
              if (id !== planner) mark(false)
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
        markEdited={() => mark(true)}
        preferences={preferences}
        update={update}
        restart={() => {
          mark(false)
          reset((n) => n + 1)
        }}
        next={() => selectCourse((course + 1) % courses.length)}
      />
    </section>
  )
}
