import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { planners } from "@/planners"
import type { Planner } from "@/model"
import { cn } from "@/lib/utils"

// Values follow the public demo exports in evaluation/demo.rs.
const courses = [
  { name: "Single gate", count: 24, path: "M19 0h3v10h-3zM19 16h3v10h-3z" },
  {
    name: "Intersection",
    count: 36,
    path: "M0 0h15v8H0zM25 0h15v8H25zM0 18h15v8H0zM25 18h15v8H25z",
  },
  { name: "Island bypass", count: 72, path: "M12 5h16v16H12z" },
  {
    name: "Evacuation",
    count: 432,
    path: "M13 0h2v6h-2zM13 9h2v10h-2zM13 22h2v4h-2zM24 0h2v4h-2zM24 7h2v9h-2zM24 19h2v7h-2z",
  },
  { name: "Open field", count: 20, path: "" },
]
const order = ["starter", "hybrid", "flow", "direct"] as const satisfies readonly Planner[]
export const policies = order.map((id) => planners[id])

function MapIcon({ course, small = false }: { course: number; small?: boolean }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 40 26"
      className={cn(
        "shrink-0 rounded bg-[#27333d] ring-1 ring-white/10",
        small ? "w-7 max-[385px]:hidden" : "w-11",
      )}
    >
      <path d={courses[course].path} fill="#8796a4" />
      <path fill="#ff915d" d="M4 10h3v2H4zM4 14h3v2H4zM8 10h3v2H8zM8 14h3v2H8z" />
      <path fill="#71bbfd" d="M29 10h3v2h-3zM29 14h3v2h-3zM33 10h3v2h-3zM33 14h3v2h-3z" />
    </svg>
  )
}

type Choice = { value: number; onChange: (value: number) => void }
export function CourseSelect({ value, onChange }: Choice) {
  return (
    <div className="grid min-w-0 gap-1.5">
      <span className="label" id="course-label">
        Course
      </span>
      <Select
        value={value}
        onValueChange={(v) => {
          if (v !== null) onChange(v)
        }}
      >
        <SelectTrigger aria-labelledby="course-label" className="max-sm:px-2.5 max-sm:text-[13px]">
          <MapIcon course={value} small />
          <SelectValue>{courses[value].name}</SelectValue>
        </SelectTrigger>
        <SelectContent className="w-66">
          {courses.map(({ name, count }, i) => (
            <SelectItem label={name} key={name} value={i}>
              <MapIcon course={i} />
              <span className="grid gap-0.5">
                {name}
                <span className="text-muted-foreground font-mono text-[11px]">{count} units</span>
              </span>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  )
}

export function PlannerSelect({ value, onChange }: Choice) {
  const { title, icon: Icon, color } = policies[value]
  return (
    <div className="grid min-w-0 gap-1.5">
      <span className="label" id="planner-label">
        Planner
      </span>
      <Select
        value={value}
        onValueChange={(v) => {
          if (v !== null) onChange(v)
        }}
      >
        <SelectTrigger aria-labelledby="planner-label" className="max-sm:px-2.5 max-sm:text-[13px]">
          <Icon className="size-4 shrink-0" style={{ color }} />
          <SelectValue>{title}</SelectValue>
        </SelectTrigger>
        <SelectContent className="w-80">
          {policies.map(({ title, icon: Graphic, color, strategy }, i) => (
            <SelectItem label={title} key={title} value={i}>
              <span
                className="grid size-8 shrink-0 place-items-center rounded-lg"
                style={{ backgroundColor: color + "18", color }}
              >
                <Graphic className="size-4" />
              </span>
              <span className="grid gap-1">
                {title}
                <span className="text-muted-foreground text-xs leading-relaxed font-normal">
                  {strategy}
                </span>
              </span>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  )
}
export function SpeedSelect({ value, onChange, disabled }: Choice & { disabled: boolean }) {
  return (
    <Select
      value={value}
      disabled={disabled}
      onValueChange={(v) => {
        if (v !== null) onChange(v)
      }}
    >
      <SelectTrigger
        aria-label="Simulation speed"
        className="h-10 w-19 shrink-0 gap-1 px-2 font-mono text-xs pointer-coarse:h-11"
      >
        <SelectValue>{value}×</SelectValue>
      </SelectTrigger>
      <SelectContent className="w-32">
        {[0.5, 1, 2, 4].map((speed) => (
          <SelectItem className="font-mono text-xs" key={speed} value={speed} label={speed + "×"}>
            {speed}×
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}
