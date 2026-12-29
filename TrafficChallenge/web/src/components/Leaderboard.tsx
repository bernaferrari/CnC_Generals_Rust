import { useState } from "react"
import {
  ArrowUpRight,
  CircleCheck,
  CircleAlert,
  Route,
  Layers,
  Waves,
  MoveUpRight,
  FileJson,
  ChevronDown,
} from "lucide-react"
import { Tabs, TabsList, TabsTrigger, TabsContent } from "./ui/tabs"
import { PlannerDetails } from "./PlannerDetails"
import { cn } from "@/lib/utils"
import type { Release, Workload, Ranking, Planner } from "@/model"

const suites = {
  reference: {
    title: "Standard",
    description: "Move entire formations through bottlenecks, traffic and changing terrain.",
  },
  orders: {
    title: "Tactics",
    description: "Follow moving posts, split a platoon and regroup after a scatter order.",
  },
  control: {
    title: "Control",
    description: "Handle rapid commands, yield to allies and recover formation after a squeeze.",
  },
  groups: {
    title: "Groups",
    description: "Choose where each unit stops when the whole army gets one rally point.",
  },
  dynamics: {
    title: "Dynamics",
    description: "React to spreading fire, wrecks, new factory units and changing grip.",
  },
  logistics: {
    title: "Logistics",
    description: "Share supply docks, board transports and move through limited-capacity tunnels.",
  },
  scale: {
    title: "Load",
    description:
      "Measure sudden orders, local road closures and the cost of keeping 99,900 units idle.",
  },
  endurance: {
    title: "Endurance",
    description:
      "Keep shuttles moving for 10 and 30 simulated minutes. Check the full report for jobs per minute.",
  },
  scaling: {
    title: "Scaling",
    description: "Compare p95 tick time as the population grows. Lower times are better.",
  },
} satisfies Record<Workload, { title: string; description: string }>
const suiteKeys = Object.keys(suites) as Workload[]

const planners = {
  hybrid: {
    title: "Hybrid",
    icon: Layers,
    color: "#ff844e",
    strategy: "Combines reservations, flow fields, traffic phases, and parking maneuvers.",
  },
  starter: {
    title: "Starter",
    icon: Route,
    color: "#65b5ff",
    strategy: "Reserves lanes, schedules convoys, and steers around nearby traffic.",
  },
  flow: {
    title: "Flow",
    icon: Waves,
    color: "#ae95ff",
    strategy: "Builds a reverse breadth-first field for each formation.",
  },
  direct: {
    title: "Direct",
    icon: MoveUpRight,
    color: "#a5afbd",
    strategy: "Aims straight at the assigned post and brakes on approach.",
  },
}

function PlannerRow({ row, scaling }: { row: Ranking; scaling: boolean }) {
  const { title, icon: Icon, color, strategy } = planners[row.planner]
  const [open, setOpen] = useState(false)
  const unitCount = row.scaling.at(-1)?.units
  const Result = row.within_budget ? CircleCheck : CircleAlert
  const metric = scaling ? row.worst_p95_ms : row.score
  const bar = scaling ? Math.min(metric / (1000 / 30), 1) * 100 : metric
  const arrivals = row.ordered ? ((100 * row.settled) / row.ordered).toFixed(1) + "%" : "—"
  const stuck = row.control?.stuck_units.toLocaleString("en-US")
  return (
    <tbody className="border-t text-sm">
      <tr className="h-[69px] bg-[#12151a] transition-colors hover:bg-[#191d23]">
        {!scaling && (
          <td className="text-muted-foreground w-14 text-center font-mono text-[13px] sm:w-20">
            {row.rank ?? "—"}
          </td>
        )}
        <th scope="row" className={cn("relative pr-2 text-left", scaling && "pl-4 sm:pl-8")}>
          <button
            className="flex min-h-11 items-center gap-2.5 font-semibold sm:text-[15px]"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            <span
              style={{ backgroundColor: color + "18", color }}
              className="grid size-8 place-items-center rounded-lg max-[440px]:hidden"
            >
              <Icon className="size-[18px]" />
            </span>
            <span className="text-left">
              {title}
              {stuck !== undefined && !scaling && (
                <span className="text-muted-foreground mt-0.5 block font-mono text-[10px] font-normal md:hidden">
                  {stuck} stuck
                </span>
              )}
            </span>
            <ChevronDown
              className={cn(
                "text-muted-foreground size-4 transition-transform",
                open && "rotate-180",
              )}
            />
          </button>
        </th>
        <td className="pr-4">
          <div className="flex items-center gap-4">
            <span className="text-foreground inline-block min-w-12 font-mono text-sm whitespace-nowrap">
              {metric.toFixed(2)}
              {scaling && " ms"}
            </span>
            <div className="h-1.5 w-[10vw] max-w-36 overflow-hidden rounded-full bg-white/10 max-lg:hidden">
              <div
                style={{ width: bar + "%", backgroundColor: color }}
                className="h-full rounded-full"
              />
            </div>
          </div>
        </td>
        <td className="text-right font-mono text-[#d3d7df] max-sm:hidden">
          {scaling ? unitCount?.toLocaleString("en-US") : arrivals}
        </td>
        {!scaling && (
          <td className="text-right font-mono text-[#d3d7df] max-lg:hidden">
            {row.control?.score.toFixed(2) ?? "—"}
          </td>
        )}
        <td className="text-right font-mono text-[#d3d7df] max-md:hidden">
          {scaling ? row.worst_p99_ms.toFixed(2) + " ms" : (stuck ?? "—")}
        </td>
        <td className="text-right font-mono text-[#d3d7df] max-md:hidden">
          {(scaling ? row.worst_peak_ms : row.worst_p95_ms).toFixed(2)} ms
        </td>
        <td className="pr-3 text-right sm:pr-7">
          <span
            className={cn(
              "inline-flex items-center gap-1.5 text-[13px] font-medium",
              row.within_budget ? "text-[#68d6a0]" : "text-[#ffae69]",
            )}
          >
            <Result className="size-4" />
            {row.within_budget ? "Pass" : "Over"}
          </span>
        </td>
      </tr>
      {open && (
        <tr className="bg-[#181b21]">
          <td colSpan={scaling ? 6 : 8}>
            <PlannerDetails row={row} strategy={strategy} />
          </td>
        </tr>
      )}
    </tbody>
  )
}

export function Leaderboard({ suites: results }: { suites: Release["suites"] }) {
  return (
    <section id="leaderboard" className="py-12 lg:py-16" aria-labelledby="ranking-title">
      <Tabs defaultValue="reference" className="gap-0">
        <div className="mb-4 flex flex-wrap items-center justify-between gap-5">
          <h2 id="ranking-title" className="section-title">
            Leaderboard
          </h2>
          <TabsList
            aria-label="Benchmark suite"
            className="grid w-full grid-cols-3 rounded-[9px] border bg-[#15181d] p-1 group-data-[orientation=horizontal]/tabs:h-auto md:grid-cols-9 xl:w-auto"
          >
            {suiteKeys.map((key) => (
              <TabsTrigger
                key={key}
                value={key}
                className="h-10 min-w-0 px-1 text-xs font-medium text-[#a6afbc] data-[state=active]:border-white/10 data-[state=active]:bg-[#2d333b] data-[state=active]:text-white max-[360px]:text-[11px] sm:text-[13px] md:h-9 md:text-xs lg:text-[13px] xl:px-3"
              >
                {suites[key].title}
              </TabsTrigger>
            ))}
          </TabsList>
        </div>
        {suiteKeys.map((key) => {
          const suite = results[key]
          const scaling = key === "scaling"
          return (
            <TabsContent value={key} className="mt-0" key={key}>
              <p className="text-muted-foreground mb-5 text-sm leading-relaxed">
                {suites[key].description}
              </p>
              <div className="overflow-hidden rounded-xl border">
                <table className="w-full">
                  <caption className="sr-only">
                    {suites[key].title} reference results. Select a planner for details.
                  </caption>
                  <thead className="text-muted-foreground bg-[#191c22] text-left font-mono text-[11px] tracking-[.08em] uppercase [&_th]:h-11 [&_th]:font-medium">
                    <tr>
                      {!scaling && <th className="text-center">Rank</th>}
                      <th className={scaling ? "pl-4 sm:pl-8" : undefined}>Planner</th>
                      <th>{scaling ? "Tick p95" : "Score"}</th>
                      <th className="text-right max-sm:hidden">
                        {scaling ? "Max units" : "Arrivals"}
                      </th>
                      {!scaling && <th className="text-right max-lg:hidden">Control</th>}
                      <th className="text-right max-md:hidden">{scaling ? "Tick p99" : "Stuck"}</th>
                      <th className="text-right max-md:hidden">
                        {scaling ? "Peak tick" : "Tick p95"}
                      </th>
                      <th className="pr-3 text-right sm:pr-7">Budget</th>
                    </tr>
                  </thead>
                  {(scaling
                    ? [...suite.rows].sort((a, b) => a.worst_p95_ms - b.worst_p95_ms)
                    : suite.rows
                  ).map((row) => (
                    <PlannerRow key={row.planner} row={row} scaling={scaling} />
                  ))}
                </table>
                {(Object.keys(suite.failures) as Planner[]).map((name) => (
                  <p
                    key={name}
                    className="border-t bg-[#191c22] px-4 py-4 text-sm text-[#ffae69] sm:px-8"
                  >
                    <strong>{planners[name].title} disqualified</strong> · {suite.failures[name]}
                  </p>
                ))}
              </div>
              <div className="text-muted-foreground mt-4 flex flex-wrap items-center justify-between gap-4 text-[13px]">
                <p>
                  {suite.courses} courses · {suite.cases} cases per planner · Select a planner for{" "}
                  {scaling ? "timing details" : "stall and timing details"}
                </p>
                <div className="flex gap-6">
                  <a
                    className="inline-flex items-center gap-2 hover:text-white"
                    href={key + ".json"}
                    download
                  >
                    <FileJson className="size-4" />
                    Raw JSON
                  </a>
                  <a
                    className="text-primary inline-flex items-center gap-1 font-semibold hover:underline"
                    href={key + ".html"}
                  >
                    Full report
                    <ArrowUpRight className="size-4" />
                  </a>
                </div>
              </div>
            </TabsContent>
          )
        })}
      </Tabs>
    </section>
  )
}
